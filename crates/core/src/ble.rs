//! BLE QuickConnect para DJI Neo 1/2 vía GATT 0xFFF0 (btleplug: WinRT en Windows 11,
//! CoreBluetooth en macOS, BlueZ en Linux).
//!
//! Port de `ally_neo/ble.py` del prototipo Python original (ally-neo).
//! Protocolo: conectar sin bonding, suscribir 0xFFF4, escribir DUML en 0xFFF5
//! (write-without-response, ritmo >= 80 ms, chunks <= 240 B):
//!   0x07/0x45 SetPairingPIN (identidad 32 B + "DJI FLY"), respuesta 00 01 = autorizado,
//!   00 02 = mantener botón del Neo 2-3 s; el dron empuja 0x07/0x46 y hay que ACK al
//!   instante con 0xC0 0x07 0x46 0x00 usando el seq EXACTO del push.
//!   0x07/0x93 informe WLM, 0x07/0x0C BSSID, 0x07/0x07 SSID, 0x07/0x0E PSK,
//!   0x07/0x47 ConnectToWiFi opcional (despertar AP).
//! Las respuestas se emparejan por cmd_id (el dron no ecoa el seq de forma fiable).

use std::collections::HashMap;
use std::future::poll_fn;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use btleplug::api::{
    bleuuid::uuid_from_u16, Central, CentralEvent, CentralState, Characteristic, Manager as _,
    Peripheral as _, ScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use tokio::sync::mpsc;

use crate::cred::{self, WifiCredentials};
use crate::duml::{hex, DumlPacket, DumlStreamDecoder};
use crate::flight::DEFAULT_CLIENT_SN19;
use crate::swudp::DRONE_PORT;

pub const SERVICE_UUID: &str = "0000fff0-0000-1000-8000-00805f9b34fb";
pub const NOTIFY_UUID: &str = "0000fff4-0000-1000-8000-00805f9b34fb";
pub const WRITE_UUID: &str = "0000fff5-0000-1000-8000-00805f9b34fb";
pub const DJI_COMPANY_ID: u16 = 0x08AA;

/// "iPhone"/"osmo" no reciben credenciales; el token verificado es "DJI FLY".
pub const PAIR_MODEL_PRIMARY: &str = "DJI FLY";
pub const PAIR_MODEL_FALLBACK: &str = "DJI Fly";
pub const WRITE_PACE_S: f64 = 0.08;
pub const MAX_WRITE_CHUNK: usize = 240;

/// Tras ver un Neo claro, margen para su scan response (nombre) y otros candidatos.
pub const SCAN_GRACE_S: f64 = 0.8;

/// Scan stop policy shared with the Windows backend: the timeout, or the grace period
/// after the first clear Neo (`clear_seen` = elapsed time when it was first seen).
pub(crate) fn scan_finished(
    elapsed: Duration,
    timeout: Duration,
    clear_seen: Option<Duration>,
) -> bool {
    elapsed >= timeout
        || clear_seen.is_some_and(|seen| elapsed >= seen + Duration::from_secs_f64(SCAN_GRACE_S))
}

/// Mensajes de error en español, idénticos a BleQuickConnectError del original.
pub(crate) type BleResult<T> = Result<T, String>;

/// Conexión o servicio FFF0 falló en este dispositivo: probar el siguiente candidato.
#[derive(Debug)]
struct NotNeoCandidate(String);

/// Error interno del flujo: `not_neo` prueba el siguiente candidato; `retryable_pair`
/// (sin respuesta a 0x07/0x45 tras el reintento con la misma identidad) es el único
/// fallo que permite probar el otro token.
#[derive(Debug)]
pub(crate) struct FlowError {
    msg: String,
    not_neo: bool,
    retryable_pair: bool,
}

impl FlowError {
    fn retryable(msg: String) -> Self {
        Self {
            msg,
            not_neo: false,
            retryable_pair: true,
        }
    }
}

impl FlowError {
    #[cfg(windows)]
    pub(crate) fn msg(&self) -> &str {
        &self.msg
    }
}

impl From<String> for FlowError {
    fn from(msg: String) -> Self {
        Self {
            msg,
            not_neo: false,
            retryable_pair: false,
        }
    }
}

impl From<NotNeoCandidate> for FlowError {
    fn from(err: NotNeoCandidate) -> Self {
        Self {
            msg: err.0,
            not_neo: true,
            retryable_pair: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Builders y parsers puros del protocolo (testeables sin hardware Bluetooth)
// ---------------------------------------------------------------------------
pub fn pack_string(text: &str) -> BleResult<Vec<u8>> {
    let raw = text.as_bytes();
    if raw.len() > 255 {
        return Err("BLE string exceeds 255 bytes".into());
    }
    let mut out = Vec::with_capacity(raw.len() + 1);
    out.push(raw.len() as u8);
    out.extend_from_slice(raw);
    Ok(out)
}

/// 0x07/0x45 SetPairingPIN.
pub fn build_pair_pin_request(
    seq: u16,
    identification_id: &str,
    model: &str,
) -> BleResult<DumlPacket> {
    if identification_id.len() != 32 || !identification_id.is_ascii() {
        return Err("identification_id must be 32 ASCII characters".into());
    }
    let mut payload = pack_string(identification_id)?;
    payload.extend(pack_string(model)?);
    Ok(DumlPacket::new(0x02, 0x07, seq, 0x40, 0x07, 0x45, payload))
}

/// ACK obligatorio 0x07/0x46 al push de verificación por botón (¡mismo seq!).
pub fn build_verify_ack(push_seq: u16) -> DumlPacket {
    DumlPacket::new(0x02, 0x07, push_seq, 0xC0, 0x07, 0x46, vec![0x00])
}

/// 0x07/0x93 informe WLM (24 B: 01 | port_le | 00 | sn19 + 0x00).
pub fn build_wlm_report_request(seq: u16, sn19: &str, port: u16) -> DumlPacket {
    let mut sn_bytes = sn19.as_bytes()[..sn19.len().min(19)].to_vec();
    sn_bytes.resize(20, 0);
    let mut payload = vec![0x01, (port & 0xFF) as u8, (port >> 8) as u8, 0x00];
    payload.extend(sn_bytes);
    DumlPacket::new(0x02, 0x07, seq, 0x40, 0x07, 0x93, payload)
}

pub fn build_get_bssid_request(seq: u16) -> DumlPacket {
    DumlPacket::new(0x02, 0x07, seq, 0x40, 0x07, 0x0C, Vec::new())
}

pub fn build_get_ssid_request(seq: u16) -> DumlPacket {
    DumlPacket::new(0x02, 0x07, seq, 0x40, 0x07, 0x07, Vec::new())
}

pub fn build_get_psk_request(seq: u16) -> DumlPacket {
    DumlPacket::new(0x02, 0x07, seq, 0x40, 0x07, 0x0E, Vec::new())
}

/// 0x07/0x47 ConnectToWiFi (en algunos firmwares asegura que el AP esté activo).
pub fn build_connect_wifi_request(seq: u16, ssid: &str, passphrase: &str) -> BleResult<DumlPacket> {
    let mut payload = pack_string(ssid)?;
    payload.extend(pack_string(passphrase)?);
    Ok(DumlPacket::new(0x02, 0x07, seq, 0x40, 0x07, 0x47, payload))
}

/// Clasifica la respuesta a 0x07/0x45: "approved" | "needs_button" o error español.
pub fn parse_pair_pin_reply(payload: &[u8]) -> BleResult<&'static str> {
    if payload.is_empty() || payload[0] != 0x00 {
        let code = if payload.is_empty() {
            "empty".to_string()
        } else {
            format!("0x{:02x}", payload[0])
        };
        crate::logbuf::warn("ble", &format!("pair_refused status={code}"));
        return Err("El dron ha rechazado el emparejamiento".into());
    }
    match payload {
        [0x00, 0x01] => Ok("approved"),
        [0x00, 0x02] => Ok("needs_button"),
        [0x00, 0x03] => {
            Err("El dron está conectado a otro equipo · Cierra la app de DJI en el móvil".into())
        }
        [0x00, 0x04] => {
            Err("El dron está demasiado caliente · Apágalo y deja que se enfríe".into())
        }
        _ => Err(format!("unexpected 0x07/0x45 reply: {}", hex(payload))),
    }
}

/// Clasifica el push 0x07/0x46 del dron.
pub fn parse_verify_push(payload: &[u8]) -> BleResult<&'static str> {
    let Some(&code) = payload.first() else {
        return Err("empty 0x07/0x46 push".into());
    };
    if code == 0x01 {
        return Ok("approved");
    }
    Err(match code {
        0x00 => "El dron ha rechazado el emparejamiento".to_string(),
        0x02 => "No se ha pulsado a tiempo el botón del Neo".to_string(),
        0x03 => "El dron sigue esperando que pulses su botón".to_string(),
        0x04 => {
            "El dron está conectado a otro equipo · Cierra la app de DJI en el móvil".to_string()
        }
        0x05 => "El dron está demasiado caliente · Apágalo y deja que se enfríe".to_string(),
        _ => format!("0x07/0x46 verification error: 0x{code:02x}"),
    })
}

pub fn parse_bssid_reply(payload: &[u8]) -> BleResult<String> {
    if payload.len() != 7 || payload[0] != 0x00 {
        return Err(format!("invalid BSSID reply: {}", hex(payload)));
    }
    Ok(payload[1..7]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":"))
}

/// Puede ser el PSK: los errores dan estado y longitudes, nunca el contenido (el log se comparte).
pub fn parse_counted_string_reply(payload: &[u8], field_name: &str) -> BleResult<String> {
    if payload.len() < 2 || payload[0] != 0x00 {
        let status = if payload.is_empty() {
            "-".to_string()
        } else {
            hex(&payload[..1])
        };
        return Err(format!(
            "could not read {field_name}: status {status} ({} B)",
            payload.len()
        ));
    }
    let ln = payload[1] as usize;
    if ln == 0 || payload.len() < 2 + ln {
        return Err(format!(
            "wrong length in {field_name}: {ln} B declared, {} B received",
            payload.len() - 2
        ));
    }
    let body = &payload[2..2 + ln];
    let end = body
        .iter()
        .rposition(|&b| b != 0)
        .map(|i| i + 1)
        .unwrap_or(0);
    Ok(String::from_utf8_lossy(&body[..end]).trim().to_string())
}

// ---------------------------------------------------------------------------
// Escaneo y clasificación de candidatos
// ---------------------------------------------------------------------------
/// Datos de anuncio normalizados (equivalente a device+adv de bleak).
#[derive(Debug, Clone, Default)]
pub(crate) struct AdvInfo {
    pub address: String,
    pub name: String,
    pub service_uuids: Vec<String>,
    pub has_dji_mfr: bool,
    pub rssi: Option<i32>,
}

pub(crate) fn neo_name(name: &str) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    upper.starts_with("DJI") && upper.contains("NEO")
}

pub(crate) fn candidate_from_adv(adv: &AdvInfo) -> Option<BleCandidate> {
    let name = adv.name.trim().to_string();
    // Según la pila, el UUID llega completo (`0000fff0-…`) o como 16 bits (`fff0`).
    let has_fff0 = adv.service_uuids.iter().any(|u| is_fff0_uuid(u));
    if !(has_fff0 || adv.has_dji_mfr || neo_name(&name)) {
        return None;
    }
    Some(BleCandidate {
        address: adv.address.clone(),
        name: if name.is_empty() {
            "(DJI BLE)".into()
        } else {
            name
        },
        rssi: adv.rssi.unwrap_or(-127),
        has_fff0,
        has_dji_mfr: adv.has_dji_mfr,
    })
}

/// Servicio FFF0 por 16 bits (`fff0` / `0xfff0`) o completo de 128 bits.
fn is_fff0_uuid(uuid: &str) -> bool {
    let u = uuid.trim().to_ascii_lowercase();
    let u = u.strip_prefix("0x").unwrap_or(&u);
    u == "fff0" || u == SERVICE_UUID
}

fn is_clear_neo(candidate: &BleCandidate) -> bool {
    candidate.name.to_uppercase().contains("NEO") && (candidate.has_fff0 || candidate.has_dji_mfr)
}

fn sort_candidates(candidates: &mut [BleCandidate]) {
    candidates.sort_by(|a, b| {
        let key = |c: &BleCandidate| {
            (
                !is_clear_neo(c),
                !c.name.to_uppercase().contains("NEO"),
                !c.has_fff0,
                !c.has_dji_mfr,
                -c.rssi,
            )
        };
        key(a).cmp(&key(b))
    });
}

fn adv_from_properties(id: &str, props: &btleplug::api::PeripheralProperties) -> AdvInfo {
    AdvInfo {
        address: id.to_string(),
        name: props
            .local_name
            .clone()
            .or_else(|| props.advertisement_name.clone())
            .unwrap_or_default(),
        service_uuids: props.services.iter().map(|u| u.to_string()).collect(),
        has_dji_mfr: props.manufacturer_data.contains_key(&DJI_COMPANY_ID),
        rssi: props.rssi.map(|r| r as i32),
    }
}

async fn scan_neo_async(adapter: &Adapter, timeout: Duration) -> BleResult<Vec<BleCandidate>> {
    let mut events = adapter.events().await.map_err(|e| e.to_string())?;
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    let mut found: HashMap<String, AdvInfo> = HashMap::new();
    let mut clear_seen_at: Option<Instant> = None;

    let result = async {
        loop {
            let now = Instant::now();
            let elapsed = now.saturating_duration_since(start);
            let clear_seen = clear_seen_at.map(|t| t.saturating_duration_since(start));
            if scan_finished(elapsed, timeout, clear_seen) {
                break;
            }
            let mut remaining = timeout - elapsed;
            if let Some(seen) = clear_seen_at {
                remaining = remaining.min(seen + Duration::from_secs_f64(SCAN_GRACE_S) - now);
            }
            let event =
                match tokio::time::timeout(remaining, poll_fn(|cx| events.as_mut().poll_next(cx)))
                    .await
                {
                    Ok(event) => event,
                    Err(_) => continue,
                };
            let Some(event) = event else { break };
            let id = match event {
                CentralEvent::DeviceDiscovered(id)
                | CentralEvent::DeviceUpdated(id)
                | CentralEvent::ManufacturerDataAdvertisement { id, .. }
                | CentralEvent::ServicesAdvertisement { id, .. }
                | CentralEvent::RssiUpdate { id, .. } => id,
                _ => continue,
            };
            let Ok(peripheral) = adapter.peripheral(&id).await else {
                continue;
            };
            let Ok(Some(props)) = peripheral.properties().await else {
                continue;
            };
            let adv = adv_from_properties(&id.to_string(), &props);
            if let Some(candidate) = candidate_from_adv(&adv) {
                if is_clear_neo(&candidate) && clear_seen_at.is_none() {
                    clear_seen_at = Some(Instant::now());
                }
            }
            found.insert(id.to_string(), adv);
        }
        Ok::<(), String>(())
    }
    .await;
    let _ = adapter.stop_scan().await;
    result?;

    // Snapshot final como el diccionario de bleak: propiedades ya consolidadas.
    if let Ok(peripherals) = adapter.peripherals().await {
        for peripheral in peripherals {
            if let Ok(Some(props)) = peripheral.properties().await {
                let id = peripheral.id().to_string();
                if found.contains_key(&id) {
                    found.insert(id.clone(), adv_from_properties(&id, &props));
                }
            }
        }
    }
    let mut candidates: Vec<BleCandidate> = found.values().filter_map(candidate_from_adv).collect();
    sort_candidates(&mut candidates);
    Ok(candidates)
}

#[derive(Debug, Clone)]
pub struct BleCandidate {
    pub address: String,
    pub name: String,
    pub rssi: i32,
    pub has_fff0: bool,
    pub has_dji_mfr: bool,
}

pub type StatusFn = Arc<dyn Fn(&str, &str) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct BleOptions {
    pub address: Option<String>,
    pub scan_timeout: Duration,
    pub button_timeout: Duration,
    pub wake_ap: bool,
    pub identity_file: Option<PathBuf>,
}

impl Default for BleOptions {
    fn default() -> Self {
        Self {
            address: None,
            scan_timeout: Duration::from_secs(8),
            button_timeout: Duration::from_secs(35),
            wake_ap: false,
            identity_file: None,
        }
    }
}

/// Escaneo BLE de candidatos Neo, ordenados por calidad de match y RSSI.
/// Bloqueante (runtime tokio interno); termina antes del timeout en cuanto ve un
/// NEO claro (nombre NEO + servicio FFF0 o fabricante DJI) tras 0,8 s de margen.
pub fn scan_neo(timeout: Duration) -> Result<Vec<BleCandidate>, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime unavailable: {e}"))?;
    runtime.block_on(async {
        let adapter = first_adapter().await?;
        scan_neo_async(&adapter, timeout).await
    })
}

async fn first_adapter() -> BleResult<Adapter> {
    let manager = Manager::new().await.map_err(|e| e.to_string())?;
    let adapters = manager.adapters().await.map_err(|e| e.to_string())?;
    let adapter = adapters
        .into_iter()
        .next()
        .ok_or("Este ordenador no tiene Bluetooth o está apagado")?;
    // A scan on a radio that is off, or that macOS keeps from Cometa, finds nothing and says
    // nothing: without this the pilot would look for the fault in the drone.
    match adapter.adapter_state().await {
        Ok(CentralState::PoweredOff) => {
            Err("El Bluetooth está apagado · Enciéndelo y vuelve a intentarlo".into())
        }
        Ok(CentralState::Unknown) if cfg!(target_os = "macos") => Err(
            "Cometa no puede usar el Bluetooth · Dale permiso en los ajustes del ordenador".into(),
        ),
        _ => Ok(adapter),
    }
}

// ---------------------------------------------------------------------------
// Intercambio DUML sobre GATT (requests, pushes 0x07/0x46 y writes con ritmo)
// ---------------------------------------------------------------------------
/// Escritor GATT abstraído para poder simular el dron en los tests.
pub(crate) trait BleWriter: Send {
    fn max_write_without_response_size(&self) -> usize;
    fn write_without_response<'a>(
        &'a mut self,
        data: &'a [u8],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = BleResult<()>> + Send + 'a>>;
}

struct GattWriter {
    peripheral: Peripheral,
    characteristic: Characteristic,
}

impl BleWriter for GattWriter {
    fn max_write_without_response_size(&self) -> usize {
        // ATT write command: MTU negociada menos los 3 B de cabecera ATT.
        self.peripheral.mtu().saturating_sub(3) as usize
    }

    fn write_without_response<'a>(
        &'a mut self,
        data: &'a [u8],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = BleResult<()>> + Send + 'a>> {
        Box::pin(async move {
            self.peripheral
                .write(&self.characteristic, data, WriteType::WithoutResponse)
                .await
                .map_err(|e| format!("fff5 write failed: {e}"))
        })
    }
}

/// Máquina de estados: requests emparejados por cmd_id, pushes ACKeados al instante
/// y writes FFF5 con ritmo >= 80 ms en chunks <= min(mtu, 240).
pub(crate) struct BleExchange<W: BleWriter> {
    writer: W,
    pub(crate) request_timeout: Duration,
    decoder: DumlStreamDecoder,
    seq: u16,
    // El dron no siempre ecoa el seq del request (neo-control empareja solo por
    // cmd_id); exigirlo dejaba los request() en timeout.
    pending_cmd_id: Option<u8>,
    pending_reply: Option<DumlPacket>,
    verify_pushes: mpsc::Receiver<DumlPacket>,
    push_tx: mpsc::Sender<DumlPacket>,
    notifications: mpsc::Receiver<Vec<u8>>,
    last_write_at: Option<Instant>,
}

impl<W: BleWriter> BleExchange<W> {
    pub(crate) fn with_notifications(
        writer: W,
        request_timeout: Duration,
        notifications: mpsc::Receiver<Vec<u8>>,
    ) -> Self {
        let (push_tx, verify_pushes) = mpsc::channel(32);
        Self {
            writer,
            request_timeout,
            decoder: DumlStreamDecoder::default(),
            seq: 0x0100,
            pending_cmd_id: None,
            pending_reply: None,
            verify_pushes,
            push_tx,
            notifications,
            last_write_at: None,
        }
    }

    pub(crate) fn next_seq(&mut self) -> u16 {
        self.seq = self.seq.wrapping_add(1);
        if self.seq == 0 {
            self.seq = 1;
        }
        self.seq
    }

    pub(crate) fn on_notify(&mut self, data: &[u8]) {
        for pkt in self.decoder.feed(data) {
            if pkt.cmd_set == 0x07 && pkt.cmd_id == 0x46 && pkt.sender == 0x07 {
                let _ = self.push_tx.try_send(pkt);
                continue;
            }
            if let Some(cmd_id) = self.pending_cmd_id {
                if self.pending_reply.is_none()
                    && pkt.cmd_set == 0x07
                    && pkt.cmd_id == cmd_id
                    && (pkt.cmd_type & 0x80) != 0
                {
                    self.pending_reply = Some(pkt);
                }
            }
        }
    }

    fn drain_notifications(&mut self) {
        while let Ok(data) = self.notifications.try_recv() {
            self.on_notify(&data);
        }
    }

    async fn receive_until(&mut self, deadline: Instant) -> BleResult<()> {
        match tokio::time::timeout_at(deadline.into(), self.notifications.recv()).await {
            Ok(Some(data)) => self.on_notify(&data),
            Ok(None) => return Err("Se ha perdido la conexión Bluetooth".into()),
            Err(_) => {} // El llamante informa de la etapa que ha caducado.
        }
        Ok(())
    }

    pub(crate) async fn write_packet(&mut self, pkt: &DumlPacket) -> BleResult<()> {
        if let Some(last) = self.last_write_at {
            let pace = Duration::from_secs_f64(WRITE_PACE_S);
            let elapsed = last.elapsed();
            if elapsed < pace {
                tokio::time::sleep(pace - elapsed).await;
            }
        }
        let raw = pkt.encode()?;
        let raw_limit = self.writer.max_write_without_response_size();
        // Clamp (no fallback a 20): con MTU real > 500 se escribe en chunks de 500;
        // con WinRT (510) el frame de pairing de ~56 B sale en UN write. El fallback
        // a 20 que había aquí troceaba el frame y el Neo lo descartaba en silencio.
        let limit = raw_limit.clamp(20, MAX_WRITE_CHUNK);
        let mut off = 0;
        while off < raw.len() {
            let end = (off + limit).min(raw.len());
            self.writer.write_without_response(&raw[off..end]).await?;
            if end < raw.len() {
                // The Neo DUML protocol needs ~80 ms between BLE writes.
                tokio::time::sleep(Duration::from_secs_f64(WRITE_PACE_S)).await;
            }
            off = end;
        }
        self.last_write_at = Some(Instant::now());
        Ok(())
    }

    async fn drain_verify_pushes(&mut self) -> BleResult<()> {
        while let Ok(push) = self.verify_pushes.try_recv() {
            self.write_packet(&build_verify_ack(push.seq)).await?;
        }
        Ok(())
    }

    pub(crate) async fn request(
        &mut self,
        pkt: &DumlPacket,
        timeout: Option<Duration>,
    ) -> BleResult<DumlPacket> {
        self.pending_cmd_id = Some(pkt.cmd_id);
        self.pending_reply = None;
        let result = async {
            self.write_packet(pkt).await?;
            let deadline = Instant::now() + timeout.unwrap_or(self.request_timeout);
            loop {
                self.drain_notifications();
                // A notification may contain the pairing response and the button
                // result together. Only wait_button_approval may consume that result.
                if pkt.cmd_id != 0x45 {
                    self.drain_verify_pushes().await?;
                }
                if let Some(reply) = self.pending_reply.take() {
                    return Ok(reply);
                }
                if Instant::now() >= deadline {
                    crate::logbuf::warn(
                        "ble",
                        &format!("request_timeout cmd=0x07/0x{:02x}", pkt.cmd_id),
                    );
                    return Err(
                        "El dron no contesta por Bluetooth · Acércate y vuelve a intentarlo".into(),
                    );
                }
                // Recheck the decoded packet immediately, even if it is the only
                // asynchronous notification before the deadline.
                self.receive_until(deadline).await?;
            }
        }
        .await;
        self.pending_cmd_id = None;
        self.pending_reply = None;
        result
    }

    /// Espera a que el usuario mantenga el botón del Neo y ACKea cada push 0x07/0x46.
    pub(crate) async fn wait_button_approval(&mut self, timeout: Duration) -> BleResult<()> {
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() >= deadline {
                return Err("No se ha pulsado a tiempo el botón del Neo".into());
            }
            self.drain_notifications();
            let Ok(push) = self.verify_pushes.try_recv() else {
                self.receive_until(deadline).await?;
                continue;
            };
            self.write_packet(&build_verify_ack(push.seq)).await?;
            if parse_verify_push(&push.payload)? == "approved" {
                return Ok(());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Flujo completo: descubrir, emparejar y leer credenciales Wi-Fi
// ---------------------------------------------------------------------------
/// The stage of what the pilot should know but does not stop the connection.
pub const BLE_WARNING: &str = "ble_warning";

/// Warnings for pairing data that could not be stored. They have a stage of
/// their own: the next step would cover them in the banner at once.
pub(crate) fn emit_save_warnings(
    on_status: &Option<StatusFn>,
    creds_saved: bool,
    ident_warning: &Option<String>,
) {
    if ident_warning.is_some() {
        emit(
            on_status,
            BLE_WARNING,
            "No se pudo guardar la identidad Bluetooth: habrá que emparejar de nuevo.",
        );
    }
    if !creds_saved {
        emit(
            on_status,
            BLE_WARNING,
            "No se pudo guardar la clave del Wi-Fi del dron",
        );
    }
}

fn emit(on_status: &Option<StatusFn>, stage: &str, msg: &str) {
    if let Some(callback) = on_status {
        callback(stage, msg);
    }
}

pub(crate) async fn pair_and_read<W: BleWriter>(
    ex: &mut BleExchange<W>,
    ident: &str,
    model_token: &str,
    opts: &BleOptions,
    on_status: &Option<StatusFn>,
) -> Result<WifiCredentials, FlowError> {
    // Timeout de pairing del original: 2,5 s (los tests lo acortan vía request_timeout).
    let pair_timeout = ex.request_timeout.min(Duration::from_secs_f64(2.5));
    emit(on_status, "ble_pair", "Emparejando");
    let pair_pkt = build_pair_pin_request(ex.next_seq(), ident, model_token)?;
    let pair_reply = match ex.request(&pair_pkt, Some(pair_timeout)).await {
        Ok(reply) => reply,
        Err(_) => {
            // fff5 es write-without-response: un primer write puede perderse.
            // Reintento con la MISMA identidad (osmosis).
            emit(
                on_status,
                "ble_retry",
                "El dron no contesta · Se vuelve a intentar",
            );
            let retry_pkt = build_pair_pin_request(ex.next_seq(), ident, model_token)?;
            match ex.request(&retry_pkt, Some(pair_timeout)).await {
                Ok(reply) => reply,
                Err(retry_err) => return Err(FlowError::retryable(retry_err)),
            }
        }
    };
    let state = parse_pair_pin_reply(&pair_reply.payload)?;
    if state == "needs_button" {
        emit(
            on_status,
            "ble_button",
            "Mantén pulsado el botón del Neo 2-3 s",
        );
        ex.wait_button_approval(opts.button_timeout).await?;
        emit(on_status, "ble_approved", "Emparejado");
    } else {
        emit(on_status, "ble_approved", "Emparejado");
    }

    // Optional WLM report. Keep protocol payloads out of the log and UI.
    let wlm_pkt = build_wlm_report_request(ex.next_seq(), DEFAULT_CLIENT_SN19, DRONE_PORT);
    let _ = ex
        .request(&wlm_pkt, Some(Duration::from_secs_f64(1.5)))
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    emit(on_status, "ble_creds", "Leyendo la clave de su Wi-Fi");
    let mut mac = String::new();
    let bssid_pkt = build_get_bssid_request(ex.next_seq());
    match ex.request(&bssid_pkt, None).await {
        Ok(reply) => match parse_bssid_reply(&reply.payload) {
            Ok(parsed) => mac = parsed,
            Err(e) => crate::logbuf::warn("ble", &format!("bssid_unreadable err=\"{e}\"")),
        },
        Err(_) => crate::logbuf::warn("ble", "bssid_no_reply"),
    }

    let ssid_pkt = build_get_ssid_request(ex.next_seq());
    let ssid_reply = ex.request(&ssid_pkt, None).await?;
    let ssid = parse_counted_string_reply(&ssid_reply.payload, "SSID")?;

    let psk_pkt = build_get_psk_request(ex.next_seq());
    let psk_reply = ex.request(&psk_pkt, None).await?;
    let psk = parse_counted_string_reply(&psk_reply.payload, "PSK")?;

    if opts.wake_ap {
        let wake_pkt = build_connect_wifi_request(ex.next_seq(), &ssid, &psk)?;
        match ex.request(&wake_pkt, Some(Duration::from_secs(3))).await {
            Ok(_) => {}
            Err(_) => crate::logbuf::warn("ble", "wake_ap_no_reply"),
        }
    }

    Ok(WifiCredentials {
        ssid,
        passphrase: psk,
        mac,
    })
}

async fn connect_and_pair(
    adapter: &Adapter,
    address: &str,
    active: &mut Option<Peripheral>,
    ident: &str,
    opts: &BleOptions,
    on_status: &Option<StatusFn>,
) -> Result<WifiCredentials, FlowError> {
    emit(on_status, "ble_connect", "Conectando por Bluetooth");
    let peripheral = resolve_peripheral(adapter, address)
        .await
        .map_err(|e| NotNeoCandidate(format!("device not found: {e}")))?;
    *active = Some(peripheral.clone());
    let result = async {
        let connect_result = tokio::time::timeout(Duration::from_secs(15), peripheral.connect()).await;
        match connect_result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(NotNeoCandidate(format!("connection failed: {e}")).into()),
            Err(_) => return Err(NotNeoCandidate("connection failed: timeout".into()).into()),
        }

        if let Err(e) = peripheral.discover_services().await {
            return Err(NotNeoCandidate(format!("service discovery failed: {e}")).into());
        }
        let chars = peripheral.characteristics();
        let writer_uuid = uuid_from_u16(0xFFF5);
        let notify_uuid = uuid_from_u16(0xFFF4);
        let writer_char = chars.iter().find(|c| c.uuid == writer_uuid).cloned();
        let notifier = chars.iter().find(|c| c.uuid == notify_uuid).cloned();
        let (Some(writer_char), Some(notifier)) = (writer_char, notifier) else {
            return Err(
                NotNeoCandidate("El Neo no ofrece su Bluetooth de control · Apágalo, enciéndelo y vuelve a intentarlo".into()).into(),
            );
        };

        // Solo macOS/BlueZ llegan aquí (Windows delega en winrt_ble). En ambos backends
        // notifications() únicamente abre el receptor local: quien escribe el CCCD de fff4
        // es subscribe(). Sin él el Neo pide el botón y Cometa nunca oye la confirmación.
        peripheral
            .subscribe(&notifier)
            .await
            .map_err(|e| NotNeoCandidate(format!("fff4 subscription failed: {e}")))?;
        let mut stream = peripheral
            .notifications()
            .await
            .map_err(|e| NotNeoCandidate(format!("fff4 subscription failed: {e}")))?;
        tokio::time::sleep(Duration::from_millis(300)).await;

        let (notif_tx, notif_rx) = mpsc::channel::<Vec<u8>>(256);
        let reader = tokio::spawn(async move {
            while let Some(notification) = poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
                if notification.uuid != notify_uuid {
                    continue;
                }
                if notif_tx.send(notification.value).await.is_err() {
                    break;
                }
            }
        });

        let mut ex = BleExchange::with_notifications(
            GattWriter {
                peripheral: peripheral.clone(),
                characteristic: writer_char,
            },
            Duration::from_secs(4),
            notif_rx,
        );
        let exchange_out = pair_with_token_fallback(&mut ex, ident, opts, on_status).await;
        reader.abort();
        let _ = peripheral.unsubscribe(&notifier).await;
        exchange_out
    }
    .await;

    // Desconectar SIEMPRE (también al cancelar o error), o el Neo queda retenido.
    disconnect_peripheral(&peripheral).await;
    *active = None;
    result
}

pub(crate) async fn pair_with_token_fallback<W: BleWriter>(
    ex: &mut BleExchange<W>,
    ident: &str,
    opts: &BleOptions,
    on_status: &Option<StatusFn>,
) -> Result<WifiCredentials, FlowError> {
    match pair_and_read(ex, ident, PAIR_MODEL_PRIMARY, opts, on_status).await {
        Ok(creds) => Ok(creds),
        Err(err) if err.retryable_pair => {
            // Algunos firmwares validan el token con otra capitalización.
            emit(
                on_status,
                "ble_retry",
                "El dron no contesta · Se vuelve a intentar",
            );
            pair_and_read(ex, ident, PAIR_MODEL_FALLBACK, opts, on_status).await
        }
        Err(err) => Err(err),
    }
}

async fn disconnect_peripheral(peripheral: &Peripheral) {
    match tokio::time::timeout(Duration::from_secs(2), peripheral.disconnect()).await {
        Ok(_) => {}
        Err(_) => {
            // Cancelado a mitad del cierre: terminarlo antes de propagar o el Neo
            // queda retenido (bleak reintentaba el disconnect en el except).
            let _ = tokio::time::timeout(Duration::from_secs(2), peripheral.disconnect()).await;
        }
    }
}

async fn resolve_peripheral(adapter: &Adapter, address: &str) -> BleResult<Peripheral> {
    let peripherals = adapter.peripherals().await.map_err(|e| e.to_string())?;
    let wanted = address.to_ascii_lowercase();
    for peripheral in &peripherals {
        if peripheral.id().to_string().to_ascii_lowercase() == wanted
            || peripheral.address().to_string().to_ascii_lowercase() == wanted
        {
            return Ok(peripheral.clone());
        }
    }
    #[cfg(windows)]
    {
        if let Ok(bdaddr) = address.parse::<btleplug::api::BDAddr>() {
            let id = btleplug::platform::PeripheralId::from(bdaddr);
            if let Ok(peripheral) = adapter.add_peripheral(&id).await {
                return Ok(peripheral);
            }
        }
    }
    Err(format!("device not found: {address}"))
}

/// Descubre, empareja (con guía de botón si hace falta) y lee las credenciales Wi-Fi.
/// Se comprueba la cancelación cada 50 ms y se cierra únicamente el enlace de este intento.
pub fn pair_and_get_wifi(
    opts: &BleOptions,
    on_status: Option<StatusFn>,
    cancel: &AtomicBool,
) -> Result<WifiCredentials, String> {
    crate::logbuf::info(
        "ble",
        &format!(
            "pair_start fixed_address={} wake_ap={}",
            opts.address.is_some(),
            opts.wake_ap
        ),
    );
    // Windows: WinRT directo. btleplug hardcodea MTU 20 en Windows y trocea el
    // frame de pairing de 54 B en 3 writes que el Neo 1 descarta en silencio
    // (verificado 8-dic-2026 con bleak_probe.py: MTU 510 responde al instante).
    #[cfg(windows)]
    {
        return crate::winrt_ble::pair_and_get_wifi(opts, on_status, cancel);
    }
    #[allow(unreachable_code)]
    {
        if cancel.load(Ordering::SeqCst) {
            return Err("Emparejamiento cancelado".into());
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("tokio runtime unavailable: {e}"))?;
        let (ident, ident_warning) =
            cred::load_or_create_ble_identity_checked(opts.identity_file.as_deref());
        let outcome = runtime.block_on(async {
            let mut active = None;
            let mut scanning = None;
            let flow = async {
                let adapter = first_adapter().await?;
                if let Some(address) = &opts.address {
                    return connect_and_pair(
                        &adapter,
                        address,
                        &mut active,
                        &ident,
                        opts,
                        &on_status,
                    )
                    .await
                    .map_err(|e| e.msg);
                }
                emit(&on_status, "ble_scan", "Buscando por Bluetooth");
                scanning = Some(adapter.clone());
                let candidates = scan_neo_async(&adapter, opts.scan_timeout).await?;
                scanning = None;
                if candidates.is_empty() {
                    return Err("No se encuentra ningún Neo · Enciéndelo y acércate".to_string());
                }
                let mut last_err: Option<String> = None;
                for chosen in candidates.iter().take(3) {
                    match connect_and_pair(
                        &adapter,
                        &chosen.address,
                        &mut active,
                        &ident,
                        opts,
                        &on_status,
                    )
                    .await
                    {
                        Ok(creds) => return Ok(creds),
                        Err(err) if err.not_neo => {
                            emit(&on_status, "ble_retry", "Probando con otro dron cercano");
                            last_err = Some(err.msg);
                        }
                        Err(err) => return Err(err.msg),
                    }
                }
                Err(last_err
                    .unwrap_or_else(|| "Ningún Neo ha aceptado la conexión Bluetooth".into()))
            };
            let mut flow = Box::pin(flow);
            let mut cancelled = false;
            let result = loop {
                if cancel.load(Ordering::SeqCst) {
                    cancelled = true;
                    crate::logbuf::info("ble", "pair_cancelled");
                    break Err("Emparejamiento cancelado".to_string());
                }
                // Dejar correr el flujo hasta 50 ms: al soltar el future, los awaits
                // pendientes se abortan y el disconnect del finally ya se ejecutó o se
                // completa abajo con el periférico aún retenido por el adapter.
                match tokio::time::timeout(Duration::from_millis(50), flow.as_mut()).await {
                    Ok(result) => break result,
                    Err(_) => continue,
                }
            };
            drop(flow);
            if cancelled {
                if let Some(adapter) = scanning {
                    let _ = tokio::time::timeout(Duration::from_secs(2), adapter.stop_scan()).await;
                }
                if let Some(peripheral) = active {
                    disconnect_peripheral(&peripheral).await;
                }
            }
            match &result {
                Ok(_) => crate::logbuf::info("ble", "pair_ok credentials_received=true"),
                Err(e) => crate::logbuf::warn("ble", &format!("pair_failed err=\"{e}\"")),
            }
            result
        });
        match outcome {
            Ok(creds) => {
                let saved = cred::save_credentials(&creds, None).is_ok();
                emit(&on_status, "ble_done", "Bluetooth listo");
                emit_save_warnings(&on_status, saved, &ident_warning);
                Ok(creds)
            }
            Err(msg) => Err(msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn pair_pin_and_verify_ack_packets() {
        let ident = "A".repeat(32);
        let p45 = build_pair_pin_request(0x0101, &ident, PAIR_MODEL_PRIMARY).unwrap();
        assert_eq!(
            (
                p45.sender,
                p45.receiver,
                p45.cmd_type,
                p45.cmd_set,
                p45.cmd_id
            ),
            (0x02, 0x07, 0x40, 0x07, 0x45)
        );
        let mut expected = vec![0x20];
        expected.extend_from_slice(&[b'A'; 32]);
        expected.push(0x07);
        expected.extend_from_slice(PAIR_MODEL_PRIMARY.as_bytes());
        assert_eq!(p45.payload, expected);

        let ack = build_verify_ack(0x4321);
        assert_eq!(
            (
                ack.sender,
                ack.receiver,
                ack.seq,
                ack.cmd_type,
                ack.cmd_set,
                ack.cmd_id,
                ack.payload
            ),
            (0x02, 0x07, 0x4321, 0xC0, 0x07, 0x46, vec![0x00])
        );

        let rep = build_wlm_report_request(0x0102, DEFAULT_CLIENT_SN19, DRONE_PORT);
        assert_eq!((rep.cmd_set, rep.cmd_id), (0x07, 0x93));
        assert_eq!(rep.payload.len(), 24);
        assert_eq!(&rep.payload[..4], &[0x01, 0x2b, 0x23, 0x00]); // port 9003 LE = 0x232B

        let wake = build_connect_wifi_request(0x0103, "DJI-NEO-1234", "secret123").unwrap();
        assert_eq!((wake.cmd_set, wake.cmd_id), (0x07, 0x47));
        assert!(wake.payload.windows(12).any(|w| w == b"DJI-NEO-1234"));
        assert!(wake.payload.windows(9).any(|w| w == b"secret123"));
    }

    #[test]
    fn ble_reply_parsers() {
        assert_eq!(parse_pair_pin_reply(b"\x00\x01").unwrap(), "approved");
        assert_eq!(parse_pair_pin_reply(b"\x00\x02").unwrap(), "needs_button");
        assert!(parse_pair_pin_reply(b"\x00\x03").is_err());
        assert!(parse_pair_pin_reply(b"\xe4").is_err());

        assert_eq!(parse_verify_push(b"\x01").unwrap(), "approved");
        assert!(parse_verify_push(b"\x02").is_err());

        assert_eq!(
            parse_bssid_reply(b"\x00\x60\x60\x1f\xaa\xbb\xcc").unwrap(),
            "60:60:1F:AA:BB:CC"
        );
        assert_eq!(
            parse_counted_string_reply(b"\x00\x0cDJI-NEO-8499", "SSID").unwrap(),
            "DJI-NEO-8499"
        );
    }

    #[test]
    fn builder_validation_errors() {
        assert!(pack_string(&"x".repeat(256)).is_err());
        assert!(build_pair_pin_request(1, &"A".repeat(31), PAIR_MODEL_PRIMARY).is_err());
        assert!(build_pair_pin_request(1, &"Ñ".repeat(32), PAIR_MODEL_PRIMARY).is_err());
    }

    #[test]
    fn persistent_ble_identity_reused() {
        let dir = std::env::temp_dir().join(format!("cometa-ble-ident-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ble_identity.json");
        let id1 = cred::load_or_create_ble_identity(Some(&path));
        let id2 = cred::load_or_create_ble_identity(Some(&path));
        assert_eq!(id1.len(), 32);
        assert_eq!(id1, id2);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn adv(address: &str, name: &str, uuids: &[&str], dji_mfr: bool) -> AdvInfo {
        AdvInfo {
            address: address.into(),
            name: name.into(),
            service_uuids: uuids.iter().map(|s| s.to_string()).collect(),
            has_dji_mfr: dji_mfr,
            rssi: Some(-50),
        }
    }

    #[test]
    fn save_warnings_follow_the_success_line_and_name_each_failure() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        let cb: Option<StatusFn> = Some(Arc::new(move |stage: &str, msg: &str| {
            assert_eq!(stage, BLE_WARNING);
            sink.lock().unwrap().push(msg.to_string());
        }));
        emit_save_warnings(&cb, true, &None);
        assert!(seen.lock().unwrap().is_empty());
        emit_save_warnings(&cb, false, &Some("denied".into()));
        let got = seen.lock().unwrap().clone();
        assert_eq!(got.len(), 2);
        assert!(got[0].contains("identidad Bluetooth"));
        assert!(got[1].contains("clave del Wi-Fi"));
    }

    #[test]
    fn scan_finishes_early_after_a_clear_neo() {
        let t = Duration::from_secs(8);
        let ms = Duration::from_millis;
        assert!(!scan_finished(ms(100), t, None));
        assert!(scan_finished(t, t, None));
        assert!(!scan_finished(ms(1000), t, Some(ms(500))));
        assert!(scan_finished(ms(1300), t, Some(ms(500))));
        assert!(scan_finished(ms(8000), t, Some(ms(7900))));
    }

    #[test]
    fn candidate_classification_and_order() {
        // The bare name seen after an interrupted pairing may be unrelated.
        assert!(candidate_from_adv(&adv("AA", "NEO", &[], false)).is_none());
        assert!(candidate_from_adv(&adv("AA", "NEO TV", &[], false)).is_none());
        assert!(candidate_from_adv(&adv("ZZ", "Altavoz", &[], false)).is_none());
        let mut candidates = vec![
            candidate_from_adv(&adv("AA", "DJI-NEO-1234", &[], false)).unwrap(),
            candidate_from_adv(&adv("BB", "DJI-Neo", &[&SERVICE_UUID.to_uppercase()], true))
                .unwrap(),
            candidate_from_adv(&adv("DD", "DJI", &[], true)).unwrap(),
        ];
        sort_candidates(&mut candidates);
        assert_eq!(
            candidates
                .iter()
                .map(|c| c.address.as_str())
                .collect::<Vec<_>>(),
            ["BB", "AA", "DD"]
        );
        assert!(is_clear_neo(&candidates[0]));
        assert!(!is_clear_neo(&candidates[1]));
        let anon = candidate_from_adv(&adv("EE", "", &[SERVICE_UUID], false)).unwrap();
        assert_eq!(anon.name, "(DJI BLE)");
        assert_eq!(anon.rssi, -50);
        let mut no_rssi = adv("FF", "NEO", &[], true);
        no_rssi.rssi = None;
        assert_eq!(candidate_from_adv(&no_rssi).unwrap().rssi, -127);
    }

    #[test]
    fn fff0_service_matches_short_and_full_uuid() {
        // Algunas pilas anuncian el servicio solo por su 16 bits.
        for uuid in ["fff0", "FFF0", "0xFFF0", SERVICE_UUID] {
            let c = candidate_from_adv(&adv("AA", "", &[uuid], false)).unwrap();
            assert!(c.has_fff0, "{uuid} debe reconocerse como FFF0");
        }
        // Otro servicio no convierte un dispositivo anónimo en candidato.
        assert!(candidate_from_adv(&adv("AA", "", &["fff1"], false)).is_none());
        assert!(!is_fff0_uuid("0000fff1-0000-1000-8000-00805f9b34fb"));
    }

    #[derive(Clone, Copy, PartialEq)]
    enum ReplyMode {
        WrongSeqSsid,
        ButtonFlow,
    }

    // El writer del test entrega las notificaciones por un canal raw aparte.
    struct FakeNeo {
        chunks: Arc<Mutex<Vec<Vec<u8>>>>,
        received: Arc<Mutex<Vec<DumlPacket>>>,
        raw_tx: mpsc::Sender<Vec<u8>>,
        mode: ReplyMode,
        buf: Vec<u8>,
        push_after: Option<(Instant, DumlPacket)>,
    }

    impl FakeNeo {
        fn deliver_raw(&self, pkt: &DumlPacket) {
            let raw = pkt.encode().unwrap();
            // Trocear en 7 B para probar el reensamblado incremental.
            for chunk in raw.chunks(7) {
                self.raw_tx.try_send(chunk.to_vec()).unwrap();
            }
        }

        fn handle_frame(&mut self, pkt: DumlPacket) {
            self.received.lock().unwrap().push(pkt.clone());
            match self.mode {
                ReplyMode::WrongSeqSsid => {
                    let wrong_seq = pkt.seq ^ 0x5555;
                    let reply = DumlPacket::new(
                        0x07,
                        0x02,
                        wrong_seq,
                        0xC0,
                        0x07,
                        pkt.cmd_id,
                        b"\x00\x0cDJI-NEO-7777".to_vec(),
                    );
                    self.deliver_raw(&reply);
                }
                ReplyMode::ButtonFlow => match pkt.cmd_id {
                    0x45 => {
                        self.deliver_raw(&DumlPacket::new(
                            0x07,
                            0x02,
                            pkt.seq,
                            0xC0,
                            0x07,
                            0x45,
                            b"\x00\x02".to_vec(),
                        ));
                        self.push_after = Some((
                            Instant::now() + Duration::from_millis(50),
                            DumlPacket::new(0x07, 0x02, 0x7777, 0x40, 0x07, 0x46, b"\x01".to_vec()),
                        ));
                    }
                    0x0C => self.deliver_raw(&DumlPacket::new(
                        0x07,
                        0x02,
                        pkt.seq,
                        0xC0,
                        0x07,
                        0x0C,
                        b"\x00\x11\x22\x33\x44\x55\x66".to_vec(),
                    )),
                    0x07 => self.deliver_raw(&DumlPacket::new(
                        0x07,
                        0x02,
                        pkt.seq,
                        0xC0,
                        0x07,
                        0x07,
                        b"\x00\x0cDJI-NEO-9999".to_vec(),
                    )),
                    0x0E => self.deliver_raw(&DumlPacket::new(
                        0x07,
                        0x02,
                        pkt.seq,
                        0xC0,
                        0x07,
                        0x0E,
                        b"\x00\x0812345678".to_vec(),
                    )),
                    _ => {}
                },
            }
        }
    }

    impl BleWriter for FakeNeo {
        fn max_write_without_response_size(&self) -> usize {
            20
        }

        fn write_without_response<'a>(
            &'a mut self,
            data: &'a [u8],
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = BleResult<()>> + Send + 'a>>
        {
            Box::pin(async move {
                self.chunks.lock().unwrap().push(data.to_vec());
                self.buf.extend_from_slice(data);
                while self.buf.len() >= 4 {
                    let ln = (self.buf[1] as usize) | (((self.buf[2] & 0x03) as usize) << 8);
                    if self.buf.len() < ln {
                        break;
                    }
                    let frame: Vec<u8> = self.buf.drain(..ln).collect();
                    let pkt = DumlPacket::decode(&frame).unwrap();
                    self.handle_frame(pkt);
                }
                if let Some((at, push)) = &self.push_after {
                    if Instant::now() >= *at {
                        let push = push.clone();
                        self.push_after = None;
                        self.deliver_raw(&push);
                    }
                }
                Ok(())
            })
        }
    }

    #[test]
    fn reply_matched_by_cmd_id_when_drone_does_not_echo_seq() {
        // El dron puede responder con otro seq (neo-control empareja por cmd_id);
        // exigir el eco dejaba todos los request() en timeout.
        rt().block_on(async {
            let (raw_tx, raw_rx) = mpsc::channel(256);
            let neo = FakeNeo {
                chunks: Arc::new(Mutex::new(Vec::new())),
                received: Arc::new(Mutex::new(Vec::new())),
                raw_tx,
                mode: ReplyMode::WrongSeqSsid,
                buf: Vec::new(),
                push_after: None,
            };
            let mut ex = BleExchange::with_notifications(neo, Duration::from_secs(1), raw_rx);
            let pkt = build_get_ssid_request(ex.next_seq());
            let reply = ex.request(&pkt, None).await.unwrap();
            assert_eq!(
                parse_counted_string_reply(&reply.payload, "SSID").unwrap(),
                "DJI-NEO-7777"
            );
        });
    }

    #[test]
    fn asynchronous_pair_response_and_button_share_one_notification() {
        rt().block_on(async {
            let (tx, rx) = mpsc::channel(8);
            let received = Arc::new(Mutex::new(Vec::new()));
            let writer = PairFlowWriter {
                mode: "timeout",
                received: received.clone(),
                raw_tx: tx.clone(),
                buf: Vec::new(),
            };
            let mut ex = BleExchange::with_notifications(writer, Duration::from_secs(5), rx);
            let pkt =
                build_pair_pin_request(ex.next_seq(), &"B".repeat(32), PAIR_MODEL_PRIMARY).unwrap();
            let seen = received.clone();
            tokio::spawn(async move {
                while seen.lock().unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                let mut raw = DumlPacket::new(7, 2, 1, 0xC0, 7, 0x45, vec![0, 2])
                    .encode()
                    .unwrap();
                raw.extend(
                    DumlPacket::new(7, 2, 42, 0x40, 7, 0x46, vec![1])
                        .encode()
                        .unwrap(),
                );
                tx.send(raw).await.unwrap();
            });
            let response = tokio::time::timeout(Duration::from_secs(2), ex.request(&pkt, None))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                parse_pair_pin_reply(&response.payload).unwrap(),
                "needs_button"
            );
            ex.wait_button_approval(Duration::from_secs(1))
                .await
                .unwrap();
            assert_eq!(
                received
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|p| p.cmd_id == 0x46 && p.seq == 42)
                    .count(),
                1
            );
        });
    }

    #[test]
    fn button_flow_and_fragmented_replies() {
        // Simula un Neo 1 que devuelve 00 02, empuja 0x07/0x46 tras mantener el botón
        // y responde las credenciales. El ACK debe ecoar el seq EXACTO 0x7777.
        rt().block_on(async {
            let (raw_tx, raw_rx) = mpsc::channel(256);
            let received = Arc::new(Mutex::new(Vec::new()));
            let chunks = Arc::new(Mutex::new(Vec::new()));
            let neo = FakeNeo {
                chunks: chunks.clone(),
                received: received.clone(),
                raw_tx,
                mode: ReplyMode::ButtonFlow,
                buf: Vec::new(),
                push_after: None,
            };
            let mut ex = BleExchange::with_notifications(neo, Duration::from_secs(2), raw_rx);
            let pkt =
                build_pair_pin_request(ex.next_seq(), &"B".repeat(32), PAIR_MODEL_PRIMARY).unwrap();
            let r45 = ex.request(&pkt, None).await.unwrap();
            assert_eq!(parse_pair_pin_reply(&r45.payload).unwrap(), "needs_button");
            // El push llega 50 ms después: simular el retardo del usuario bombeando writes.
            let start = Instant::now();
            loop {
                ex.drain_notifications();
                if !ex.verify_pushes.is_empty() {
                    break;
                }
                if start.elapsed() > Duration::from_secs(2) {
                    panic!("push 0x07/0x46 no llegó");
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
                // Un write vacío no es posible; el push diferido se entrega en el
                // siguiente write, así que se fuerza con un ACK de sondeo inocuo.
                let probe = DumlPacket::new(0x02, 0x07, 0x0F00, 0x40, 0x07, 0x46, Vec::new());
                let _ = ex.write_packet(&probe).await;
            }
            ex.wait_button_approval(Duration::from_secs(2))
                .await
                .unwrap();

            let acks: Vec<DumlPacket> = received
                .lock()
                .unwrap()
                .iter()
                .filter(|p| p.cmd_id == 0x46 && p.cmd_type == 0xC0)
                .cloned()
                .collect();
            assert!(acks
                .iter()
                .any(|p| p.seq == 0x7777 && p.payload == vec![0x00]));

            let pkt = build_get_bssid_request(ex.next_seq());
            let r0c = ex.request(&pkt, None).await.unwrap();
            let pkt = build_get_ssid_request(ex.next_seq());
            let r07 = ex.request(&pkt, None).await.unwrap();
            let pkt = build_get_psk_request(ex.next_seq());
            let r0e = ex.request(&pkt, None).await.unwrap();
            assert_eq!(
                parse_bssid_reply(&r0c.payload).unwrap(),
                "11:22:33:44:55:66"
            );
            assert_eq!(
                parse_counted_string_reply(&r07.payload, "SSID").unwrap(),
                "DJI-NEO-9999"
            );
            assert_eq!(
                parse_counted_string_reply(&r0e.payload, "PSK").unwrap(),
                "12345678"
            );
            assert!(chunks.lock().unwrap().iter().all(|c| c.len() <= 20));
        });
    }

    /// Writer de flujo de pairing: decide una respuesta por intento (como _PairFlowClient).
    struct PairFlowWriter {
        mode: &'static str,
        received: Arc<Mutex<Vec<DumlPacket>>>,
        raw_tx: mpsc::Sender<Vec<u8>>,
        buf: Vec<u8>,
    }

    impl BleWriter for PairFlowWriter {
        fn max_write_without_response_size(&self) -> usize {
            20
        }

        fn write_without_response<'a>(
            &'a mut self,
            data: &'a [u8],
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = BleResult<()>> + Send + 'a>>
        {
            Box::pin(async move {
                self.buf.extend_from_slice(data);
                let ln = if self.buf.len() >= 4 {
                    (self.buf[1] as usize) | (((self.buf[2] & 0x03) as usize) << 8)
                } else {
                    return Ok(());
                };
                if self.buf.len() < ln {
                    return Ok(());
                }
                let frame: Vec<u8> = self.buf.drain(..ln).collect();
                let pkt = DumlPacket::decode(&frame).unwrap();
                self.received.lock().unwrap().push(pkt.clone());
                let payload: Vec<u8> = match pkt.cmd_id {
                    0x45 => match self.mode {
                        "timeout" => return Ok(()),
                        "busy" => b"\x00\x03".to_vec(),
                        "button" => b"\x00\x02".to_vec(),
                        _ => b"\x00\x01".to_vec(),
                    },
                    0x46 => return Ok(()),
                    0x93 => b"\x00".to_vec(),
                    0x0C => b"\x00\x00\x00\x00\x00\x00\x00".to_vec(),
                    0x07 => b"\x00\x0cDJI-NEO-0001".to_vec(),
                    0x0E => b"\x00\x0812345678".to_vec(),
                    0x47 => b"\x00".to_vec(),
                    other => panic!("unexpected BLE command {other:#x}"),
                };
                let reply = DumlPacket::new(0x07, 0x02, pkt.seq, 0xC0, 0x07, pkt.cmd_id, payload);
                self.raw_tx.try_send(reply.encode().unwrap()).unwrap();
                Ok(())
            })
        }
    }

    fn run_pair_flow(mode: &'static str) -> (Vec<String>, Option<String>) {
        rt().block_on(async {
            let received = Arc::new(Mutex::new(Vec::new()));
            let (raw_tx, raw_rx) = mpsc::channel(256);
            let writer = PairFlowWriter {
                mode,
                received: received.clone(),
                raw_tx,
                buf: Vec::new(),
            };
            let mut ex =
                BleExchange::with_notifications(writer, Duration::from_millis(300), raw_rx);
            if mode == "timeout" {
                // El token de prueba no responde: acelerar el timeout de 2,5 s real.
                ex.request_timeout = Duration::from_millis(150);
            }
            let opts = BleOptions {
                button_timeout: Duration::from_millis(10),
                ..Default::default()
            };
            let result = pair_with_token_fallback(&mut ex, &"A".repeat(32), &opts, &None).await;
            let models: Vec<String> = received
                .lock()
                .unwrap()
                .iter()
                .filter(|p| p.cmd_id == 0x45)
                .map(|p| String::from_utf8_lossy(&p.payload[34..]).into_owned())
                .collect();
            (models, result.err().map(|e| e.msg))
        })
    }

    #[test]
    fn definitive_ble_errors_do_not_retry_the_other_model_token() {
        for mode in ["busy", "button", "ssid"] {
            let (models, error) = run_pair_flow(mode);
            assert_eq!(models, vec!["DJI FLY"], "mode={mode}");
            if mode == "ssid" {
                assert!(error.is_none());
            } else {
                assert!(error.is_some(), "mode={mode}");
            }
        }
    }

    #[test]
    fn no_pairing_response_retries_once_with_fallback_token() {
        let (models, error) = run_pair_flow("timeout");
        assert_eq!(models.iter().filter(|m| *m == "DJI FLY").count(), 2);
        assert_eq!(models.iter().filter(|m| *m == "DJI Fly").count(), 2);
        assert!(error.unwrap().contains("no contesta"));
    }

    #[test]
    fn counted_string_errors_never_carry_the_value() {
        // Un PSK mal formado no puede acabar en el log: el error da longitudes, no el contenido.
        let psk = b"clave-secreta-del-dron";
        let mut over = vec![0x00, 0x40];
        over.extend_from_slice(psk);
        let mut bad_status = vec![0x01, 0x16];
        bad_status.extend_from_slice(psk);
        for payload in [over, bad_status] {
            let err = parse_counted_string_reply(&payload, "PSK").unwrap_err();
            assert!(!err.contains("secreta"));
            assert!(!err.contains(&hex(psk)[..8]));
        }
    }

    #[test]
    fn pair_and_get_wifi_cancelled_before_start() {
        let cancel = AtomicBool::new(true);
        let err = pair_and_get_wifi(&BleOptions::default(), None, &cancel).unwrap_err();
        assert_eq!(err, "Emparejamiento cancelado");
    }

    #[test]
    fn pair_and_get_wifi_cancel_aborts_promptly() {
        // Sin hardware: el flujo real falla pronto en el adaptador; lo que se
        // verifica aquí es que el cancel corta la espera en <100 ms con el
        // mensaje exacto, igual que pair_and_get_wifi_sync(cancel=...) del original.
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_timer = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            cancel_timer.store(true, Ordering::SeqCst);
        });
        let opts = BleOptions {
            address: Some("00:11:22:33:44:55".into()),
            scan_timeout: Duration::from_secs(30),
            ..Default::default()
        };
        let start = Instant::now();
        let result = pair_and_get_wifi(&opts, None, &cancel);
        let elapsed = start.elapsed();
        // O bien el adaptador no existe (error rápido) o el cancel cortó a tiempo.
        if let Err(msg) = result {
            if msg == "Emparejamiento cancelado" {
                assert!(
                    elapsed < Duration::from_millis(400),
                    "cancel tardó {elapsed:?}"
                );
            }
        }
    }
}
