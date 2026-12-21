//! Backend BLE de Windows con WinRT directo (`windows` crate).
//!
//! Por qué existe: btleplug hardcodea MTU=20 en Windows y trocea los frames de
//! 54 B del pairing en 3 writes que el Neo 1 descarta en silencio (CRC de trama
//! incompleta). bleak (WinRT) negocia MTU 510 y el mismo frame responde al
//! instante (verificado 8-dic-2026 con bleak_probe.py: respuesta `00 02`
//! inmediata en fff4 — `00 02` = verificación con botón físico).
//!
//! Estructura:
//! - `WinRtLink`: conexión GATT + suscripción fff4 (ValueChanged → canal sistema).
//! - `WinRtWriter`: implementación de `BleWriter` con MTU real (hasta 510).
//! - `pair_and_get_wifi`: flujo completo reutilizando el exchange de `ble.rs`.
//!
//! macOS y Linux siguen con btleplug.

use crate::ble::{
    pair_with_token_fallback, BleExchange, BleOptions, BleWriter, FlowError, StatusFn,
};
use crate::cred::{self, WifiCredentials};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::GUID;
use windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementWatcher;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue,
    GattCommunicationStatus, GattSession, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter};

const UUID_FFF4: GUID = GUID::from_u128(0x0000fff4_0000_1000_8000_00805f9b34fb);
const UUID_FFF5: GUID = GUID::from_u128(0x0000fff5_0000_1000_8000_00805f9b34fb);

fn err(e: &windows::core::Error) -> String {
    let hres = e.code().0 as u32;
    format!("{e} (0x{hres:08x})")
}

/// (nombre, dirección mac u64) de cada DJI Neo visible. Scan ACTIVO con
/// BluetoothLEAdvertisementWatcher (la enumeración en caché no descubre Neos
/// recién encendidos) durante ~el timeout pedido.
pub async fn scan_neos(
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<(String, u64)>, String> {
    let watcher =
        BluetoothLEAdvertisementWatcher::new().map_err(|e| format!("BLE: watcher: {}", err(&e)))?;
    // Modo activo: pide scan response (el nombre completo del Neo vive ahí).
    let _ = watcher.SetScanningMode(
        windows::Devices::Bluetooth::Advertisement::BluetoothLEScanningMode::Active,
    );
    let found: Arc<std::sync::Mutex<BTreeMap<u64, String>>> =
        Arc::new(std::sync::Mutex::new(BTreeMap::new()));
    let found2 = found.clone();
    // Instant a clear Neo name was first seen: lets the wait end shortly after.
    let clear_at: Arc<Mutex<Option<std::time::Instant>>> = Arc::new(Mutex::new(None));
    let clear_at2 = clear_at.clone();
    let token = watcher
        .Received(&TypedEventHandler::<
            BluetoothLEAdvertisementWatcher,
            windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementReceivedEventArgs,
        >::new(move |_w, args| {
            let Ok(args) = args.ok() else { return Ok(()) };
            let Ok(addr) = args.BluetoothAddress() else {
                return Ok(());
            };
            let Ok(ad) = args.Advertisement() else {
                return Ok(());
            };
            let name = ad.LocalName().map(|n| n.to_string()).unwrap_or_default();
            let service = ad.ServiceUuids().is_ok_and(|ids| {
                (0..ids.Size().unwrap_or(0)).any(|i| {
                    ids.GetAt(i).ok()
                        == Some(GUID::from_u128(0x0000fff0_0000_1000_8000_00805f9b34fb))
                })
            });
            let dji = ad.ManufacturerData().is_ok_and(|data| {
                (0..data.Size().unwrap_or(0)).any(|i| {
                    data.GetAt(i).and_then(|v| v.CompanyId()).ok()
                        == Some(crate::ble::DJI_COMPANY_ID)
                })
            });
            if crate::ble::neo_name(&name)
                || service
                || (dji && name.to_ascii_uppercase().contains("NEO"))
            {
                if crate::ble::neo_name(&name) {
                    if let Ok(mut c) = clear_at2.lock() {
                        c.get_or_insert_with(std::time::Instant::now);
                    }
                }
                if let Ok(mut m) = found2.lock() {
                    let e = m.entry(addr).or_default();
                    if e.is_empty() || crate::ble::neo_name(&name) {
                        *e = name;
                    }
                }
            }
            Ok(())
        }))
        .map_err(|e| format!("BLE: watcher.received: {}", err(&e)))?;
    watcher
        .Start()
        .map_err(|e| format!("BLE: watcher.start: {}", err(&e)))?;
    let timeout = timeout.max(Duration::from_secs(4));
    let start = std::time::Instant::now();
    let mut cancelled = false;
    loop {
        let clear_seen = clear_at
            .lock()
            .ok()
            .and_then(|c| *c)
            .map(|t| t.saturating_duration_since(start));
        if crate::ble::scan_finished(start.elapsed(), timeout, clear_seen) {
            break;
        }
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = watcher.Stop();
    let _ = watcher.RemoveReceived(token);
    if cancelled {
        return Err("Emparejamiento BLE cancelado".into());
    }
    let mut out = Vec::new();
    if let Ok(m) = found.lock() {
        for (addr, name) in m.iter() {
            out.push((name.clone(), *addr));
        }
    }
    crate::logbuf::info(
        "ble",
        &format!(
            "winrt_scan_done candidates={} timeout_s={:.1}",
            out.len(),
            timeout.as_secs_f64()
        ),
    );
    Ok(out)
}

pub struct WinRtLink {
    pub writer: GattCharacteristic,
    pub notifier: GattCharacteristic,
    /// MTU negociada menos los 3 B de cabecera ATT (mínimo 20).
    pub max_write: usize,
    tokens: Vec<i64>,
    /// El objeto WinRT de la conexión. El `Drop` quiere cerrar accesorios → sesión
    /// → device, pero el orden de guardado es el inverso, así que `device` va
    /// delante. Sin cierre, WinRT mantiene el enlace vivo al acabar el pairing.
    device: BluetoothLEDevice,
    session: GattSession,
}

fn channel_bytes_from_value(
    v: &windows::Storage::Streams::IBuffer,
    tx: &Arc<std::sync::mpsc::SyncSender<Vec<u8>>>,
) {
    let len = match v.Length() {
        Ok(l) => l as usize,
        Err(_) => return,
    };
    let Ok(reader) = DataReader::FromBuffer(v) else {
        return;
    };
    let mut out = vec![0u8; len];
    if reader.ReadBytes(&mut out).is_ok() {
        let _ = tx.try_send(out);
    }
}

impl WinRtLink {
    /// Conecta, suscribe fff4 (ValueChanged → receptor de sistema) y da MTU real.
    pub async fn connect_and_subscribe(
        addr: u64,
    ) -> Result<(Self, std::sync::mpsc::Receiver<Vec<u8>>), String> {
        let device = BluetoothLEDevice::FromBluetoothAddressAsync(addr)
            .map_err(|e| format!("BLE: apertura: {}", err(&e)))?
            .await
            .map_err(|e| format!("BLE: apertura.await: {}", err(&e)))?;
        let session =
            GattSession::FromDeviceIdAsync(&device.BluetoothDeviceId().map_err(|e| err(&e))?)
                .map_err(|e| format!("BLE: sesión: {}", err(&e)))?
                .await
                .map_err(|e| format!("BLE: sesión.await: {}", err(&e)))?;
        let _ = session.SetMaintainConnection(true);
        let t0 = tokio::time::Instant::now();
        loop {
            if device.ConnectionStatus().map_err(|e| err(&e))?
                == BluetoothConnectionStatus::Connected
            {
                break;
            }
            if t0.elapsed() > Duration::from_secs(12) {
                return Err("BLE: conexión WinRT timeout".into());
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        let mut writer = None;
        let mut notifier = None;
        let services = device
            .GetGattServicesAsync()
            .map_err(|e| format!("BLE: servicios: {}", err(&e)))?
            .await
            .map_err(|e| format!("BLE: servicios.await: {}", err(&e)))?;
        if services.Status().map_err(|e| err(&e))? != GattCommunicationStatus::Success {
            return Err(format!(
                "BLE: servicios no accesibles ({:?}) — ¿el dron sigue despierto?",
                services.Status().map_err(|e| err(&e))
            ));
        }
        let svc_list = services
            .Services()
            .map_err(|e| format!("BLE: servicios.list: {}", err(&e)))?;
        let n = svc_list.Size().map_err(|e| err(&e))?;
        for i in 0..n {
            let svc = svc_list.GetAt(i).map_err(|e| err(&e))?;
            let chars = match svc.GetCharacteristicsAsync().map_err(|e| err(&e)) {
                Ok(op) => match op.await {
                    Ok(c) => c,
                    Err(_) => continue,
                },
                Err(_) => continue,
            };
            let view = chars.Characteristics().map_err(|e| err(&e))?;
            let cn = view.Size().map_err(|e| err(&e))?;
            for j in 0..cn {
                let c = view.GetAt(j).map_err(|e| err(&e))?;
                let u = c.Uuid().map_err(|e| err(&e))?;
                if u == UUID_FFF5 {
                    writer = Some(c);
                } else if u == UUID_FFF4 {
                    notifier = Some(c);
                }
            }
        }
        let writer = writer.ok_or_else(|| "BLE: el dron no expone fff5".to_string())?;
        let notifier = notifier.ok_or_else(|| "BLE: el dron no expone fff4".to_string())?;

        // Suscripción: ValueChanged → canal sistema (bounded, try_send en el callback COM).
        let (sys_tx, sys_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(512);
        let sys_tx = Arc::new(sys_tx);
        let tx2 = sys_tx.clone();
        let token = notifier
            .ValueChanged(&TypedEventHandler::<
                GattCharacteristic,
                GattValueChangedEventArgs,
            >::new(move |_c, args| {
                let Ok(args) = args.ok() else { return Ok(()) };
                let v = args.CharacteristicValue()?;
                channel_bytes_from_value(&v, &tx2);
                Ok(())
            }))
            .map_err(|e| format!("BLE: subscribe: {}", err(&e)))?;
        let status = notifier
            .WriteClientCharacteristicConfigurationDescriptorAsync(
                GattClientCharacteristicConfigurationDescriptorValue::Notify,
            )
            .map_err(|e| format!("BLE: CCCD notify: {}", err(&e)))?
            .await
            .map_err(|e| format!("BLE: CCCD.await: {}", err(&e)))?;
        if status != GattCommunicationStatus::Success {
            return Err(format!("BLE: CCCD status {status:?}"));
        }
        let mtu = session
            .MaxPduSize()
            .map_err(|e| format!("BLE: MTU: {}", err(&e)))? as usize;
        let _ = session.SetMaintainConnection(true);
        std::thread::sleep(Duration::from_millis(300));
        Ok((
            Self {
                writer,
                notifier,
                max_write: mtu.saturating_sub(3).max(20),
                tokens: vec![token],
                device,
                session,
            },
            sys_rx,
        ))
    }

    fn stop(&self) {
        let _ = self.session.SetMaintainConnection(false);
        // Cerrar la sesión GATT suelta el enlace ya; el device se libera al caer
        // el último Arc (WinRtWriter aún lo tiene prestado durante el pairing).
        let _ = self.session.Close();
    }
}

impl Drop for WinRtLink {
    fn drop(&mut self) {
        for t in self.tokens.drain(..) {
            let _ = self.notifier.RemoveValueChanged(t);
        }
        // Mantener la conexión hasta aquí ataba el aviso «BLE conectado» al Neo.
        let _ = self.session.SetMaintainConnection(false);
        let _ = self.session.Close();
        let _ = self.device.Close();
    }
}

/// El shared entre writer y el flujo: link con mutex.
pub struct WinRtShared {
    pub link: Arc<Mutex<WinRtLink>>,
}

/// Escritor WinRT: el frame COMPLETO por write-without-response (1 write).
pub struct WinRtWriter {
    pub shared: Arc<WinRtShared>,
}

impl BleWriter for WinRtWriter {
    fn max_write_without_response_size(&self) -> usize {
        self.shared.link.lock().map(|l| l.max_write).unwrap_or(20)
    }

    fn write_without_response<'a>(
        &'a mut self,
        data: &'a [u8],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        let shared = self.shared.clone();
        let data = data.to_vec();
        // El guard del mutex NO cruza el await (WinRT objects no Send): se clona la
        // característica síncronamente y se suelta antes del await.
        let writer = match shared.link.lock() {
            Ok(l) => l.writer.clone(),
            Err(_) => return Box::pin(std::future::ready(Err("BLE: lock envenenado".into()))),
        };
        Box::pin(async move {
            // join() es síncrono: el write dura < 20 ms, tolerable, y evita cruzar
            // un await con IBuffer/MutexGuard que no son Send.
            std::thread::spawn(move || {
                let dw = DataWriter::new().map_err(|e| format!("BLE: writer: {}", err(&e)))?;
                dw.WriteBytes(&data)
                    .map_err(|e| format!("BLE: writer.write: {}", err(&e)))?;
                let buf = dw
                    .DetachBuffer()
                    .map_err(|e| format!("BLE: writer.buffer: {}", err(&e)))?;
                let status = writer
                    .WriteValueWithOptionAsync(&buf, GattWriteOption::WriteWithoutResponse)
                    .map_err(|e| format!("BLE: write fff5: {}", err(&e)))?
                    .join()
                    .map_err(|e| format!("BLE: write fff5.join: {}", err(&e)))?;
                if status != GattCommunicationStatus::Success {
                    return Err(format!("BLE: write fff5 status {status:?}"));
                }
                Ok(())
            })
            .join()
            .unwrap_or_else(|_| Err("BLE: hilo de escritura murió".into()))
        })
    }
}

/// Convierte el receptor de sistema (bloqueante) en uno tokio con hilo puente.
fn bridge_to_tokio(
    sys_rx: std::sync::mpsc::Receiver<Vec<u8>>,
) -> tokio::sync::mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(256);
    std::thread::spawn(move || {
        while let Ok(data) = sys_rx.recv() {
            if tx.blocking_send(data).is_err() {
                break;
            }
        }
    });
    rx
}

/// Flujo completo de pairing en Windows por WinRT (misma forma que ble.rs).
pub fn pair_and_get_wifi(
    opts: &BleOptions,
    on_status: Option<StatusFn>,
    cancel: &AtomicBool,
) -> Result<WifiCredentials, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("Emparejamiento BLE cancelado".into());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("BLE: runtime tokio no disponible: {e}"))?;
    let ident = cred::load_or_create_ble_identity(opts.identity_file.as_deref());

    runtime.block_on(async move {
        // Cola de candidatos: dirección fija o los del scan, NEO primero y hasta 3
        // (btleplug hacía lo mismo en ble.rs; un "DJI Mic" cacheado no debe bloquear).
        let candidates: Vec<u64> = match &opts.address {
            Some(addr_str) => {
                let hex = addr_str.replace(':', "");
                u64::from_str_radix(&hex, 16).into_iter().collect()
            }
            None => {
                emit(&on_status, "ble_scan", "BLE: buscando DJI Neo...");
                let mut list = scan_neos(opts.scan_timeout, cancel).await?;
                list.sort_by_key(|(name, _)| (!crate::ble::neo_name(name), name.clone()));
                list.into_iter().map(|(_, a)| a).take(3).collect()
            }
        };
        if candidates.is_empty() {
            crate::logbuf::warn("ble", "winrt_scan_empty hint=power_on_or_closer");
            return Err(
                "No se encontró ningún DJI Neo por Bluetooth. Enciéndelo y acerca el equipo."
                    .to_string(),
            );
        }
        crate::logbuf::info(
            "ble",
            &format!("winrt_candidates count={}", candidates.len()),
        );

        let mut out: Result<WifiCredentials, String> = Err("BLE: sin intento de conexión".into());
        let mut link_holder: Option<Arc<Mutex<WinRtLink>>> = None;
        for (idx, addr) in candidates.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Err("Emparejamiento BLE cancelado".into());
            }
            emit(&on_status, "ble_connect", "BLE: conectando a DJI Neo...");
            let (link, sys_rx) = match WinRtLink::connect_and_subscribe(*addr).await {
                Ok(x) => x,
                Err(e) => {
                    crate::logbuf::warn("ble", &format!("winrt_connect_failed err=\"{e}\""));
                    out = Err(e);
                    continue;
                }
            };
            let link = Arc::new(Mutex::new(link));
            let rx = bridge_to_tokio(sys_rx);
            let shared = Arc::new(WinRtShared { link: link.clone() });
            let writer = WinRtWriter { shared };
            let mut ex = BleExchange::with_notifications(writer, Duration::from_secs(4), rx);
            let attempt = async {
                // Same dual token fallback as macOS/Linux: "DJI FLY" and "DJI Fly".
                pair_with_token_fallback(&mut ex, &ident, opts, &on_status).await
            };
            // Sondeo de cancelación mientras corre el flujo (el botón puede esperar 35 s).
            let result = tokio::select! {
                r = attempt => r,
                _ = wait_cancel(cancel) => {
                    Err(FlowError::from("Emparejamiento BLE cancelado".to_string()))
                }
            };
            link_holder = Some(link);
            match result {
                Ok(creds) => {
                    if cred::save_credentials(&creds, None).is_err() {
                        emit(
                            &on_status,
                            "ble_done",
                            "No se pudieron guardar las credenciales.",
                        );
                    }
                    emit(&on_status, "ble_done", "BLE: credenciales recibidas.");
                    out = Ok(creds);
                    break;
                }
                Err(e) => {
                    out = Err(e.msg().to_string());
                    // Se cierra ESTA sesión ya, no cuando la sustituya la siguiente:
                    // si no, el Neo queda con un GATT abierto durante el reintento.
                    if let Some(link) = link_holder.take() {
                        if let Ok(l) = link.lock() {
                            l.stop();
                        }
                    }
                    if idx + 1 < candidates.len() {
                        emit(&on_status, "ble_retry", "BLE: probando otro candidato...");
                    }
                }
            }
        }
        if let Some(l) = &link_holder {
            if let Ok(l) = l.lock() {
                l.stop();
            }
        }
        out
    })
}

async fn wait_cancel(cancel: &AtomicBool) {
    loop {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn emit(on_status: &Option<StatusFn>, stage: &str, msg: &str) {
    if let Some(f) = on_status {
        f(stage, msg);
    }
}
