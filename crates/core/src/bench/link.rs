//! Enlace MSP de solo lectura con la FC por USB.
//!
//! Tres garantías, todas comprobadas por tests:
//! 1. Solo salen peticiones cuyo código está en [`ALLOWED`] (lecturas). Todo lo
//!    demás se rechaza antes de tocar el puerto.
//! 2. Las peticiones nunca llevan payload: no hay forma de colar datos.
//! 3. Este fichero es el único del banco que abre un puerto serie, y solo lo
//!    hace cuando el usuario pulsa «Conectar» ([`open`]); listar puertos
//!    ([`list_ports`]) no abre ninguno.

use super::proto::cmd;
use crate::drivers::betaflight::msp::{encode_v1, encode_v2, MspPacketDirection, MspParser};
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, Instant};

/// Comandos que el banco puede enviar: solo peticiones de lectura
/// («out message» en `msp_protocol.h` 4.5.3). Ningún `MSP_SET_*`, ni
/// `MSP_REBOOT` (68), `MSP_DATAFLASH_ERASE` (72), `MSP_SET_ARMING_DISABLED`
/// (99), `MSP_SET_RAW_RC` (200), `MSP_ACC_CALIBRATION` (205),
/// `MSP_SET_MOTOR` (214) o `MSP_EEPROM_WRITE` (250).
pub const ALLOWED: &[u16] = &[
    cmd::API_VERSION,
    cmd::FC_VARIANT,
    cmd::FC_VERSION,
    cmd::BOARD_INFO,
    cmd::BUILD_INFO,
    cmd::NAME,
    cmd::BATTERY_CONFIG,
    cmd::MODE_RANGES,
    cmd::FEATURE_CONFIG,
    cmd::RX_CONFIG,
    cmd::CF_SERIAL_CONFIG,
    cmd::ARMING_CONFIG,
    cmd::DATAFLASH_SUMMARY,
    cmd::FAILSAFE_CONFIG,
    cmd::SENSOR_CONFIG,
    cmd::STATUS,
    cmd::RAW_IMU,
    cmd::MOTOR,
    cmd::RC,
    cmd::ATTITUDE,
    cmd::ALTITUDE,
    cmd::ANALOG,
    cmd::BOXNAMES,
    cmd::BOXIDS,
    cmd::SENSOR_ALIGNMENT,
    cmd::BATTERY_STATE,
    cmd::MOTOR_TELEMETRY,
    cmd::STATUS_EX,
    cmd::UID,
    cmd::MSP2_COMMON_SERIAL_CONFIG,
];

pub fn is_allowed(code: u16) -> bool {
    ALLOWED.contains(&code)
}

/// Lo que sabe leer y escribir el enlace: un puerto serie o, en los tests, el mock.
pub trait Transport: Read + Write + Send {}
impl<T: Read + Write + Send> Transport for T {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// El código no está en la lista blanca: no se ha enviado nada.
    Refused(u16),
    /// El FC no contestó a tiempo.
    Timeout(u16),
    /// El FC contestó con error (`$X!`): comando no soportado.
    Unsupported(u16),
    /// El puerto ha desaparecido (desenchufado o reinicio del FC).
    Gone(String),
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(c) => write!(f, "MSP {c} rechazado: no es una lectura"),
            Self::Timeout(c) => write!(f, "MSP {c} sin respuesta"),
            Self::Unsupported(c) => write!(f, "MSP {c} no soportado por el FC"),
            Self::Gone(e) => write!(f, "puerto perdido: {e}"),
        }
    }
}

/// Plazo de respuesta por petición (el VCP contesta en ~1 ms).
pub const REPLY_TIMEOUT: Duration = Duration::from_millis(250);

/// Enlace con parser persistente: una respuesta partida entre dos lecturas
/// no se pierde, y las tramas que no se han pedido (OSD por MSP) se ignoran.
pub struct FcLink {
    io: Box<dyn Transport>,
    parser: MspParser,
    pub v2: bool,
    /// Peticiones enviadas y rechazadas por la lista blanca.
    pub sent: u64,
    pub refused: u64,
}

impl FcLink {
    pub fn new(io: Box<dyn Transport>) -> Self {
        Self {
            io,
            parser: MspParser::from_fc(),
            v2: true,
            sent: 0,
            refused: 0,
        }
    }

    /// Pide `code` y devuelve el payload de su respuesta.
    pub fn request(&mut self, code: u16, timeout: Duration) -> Result<Vec<u8>, LinkError> {
        // En v1 el código ocupa un byte: el crate truncaría 0x1009 a 0x09.
        if !is_allowed(code) || (!self.v2 && code > 0xFF) {
            self.refused += 1;
            return Err(LinkError::Refused(code));
        }
        let frame = match self.v2 {
            true => encode_v2(code, &[]),
            false => encode_v1(code, &[]),
        }
        .map_err(|_| LinkError::Refused(code))?;
        self.io
            .write_all(&frame)
            .and_then(|_| self.io.flush())
            .map_err(|e| LinkError::Gone(e.to_string()))?;
        self.sent += 1;
        let t0 = Instant::now();
        let mut buf = [0u8; 512];
        loop {
            match self.io.read(&mut buf) {
                Ok(0) => {}
                Ok(n) => {
                    for &b in &buf[..n] {
                        let Ok(Some(pkt)) = self.parser.parse(b) else {
                            continue;
                        };
                        if pkt.cmd != code {
                            continue;
                        }
                        match pkt.direction {
                            MspPacketDirection::FromFlightController => {
                                return Ok(pkt.data.as_slice().to_vec())
                            }
                            MspPacketDirection::Unsupported => {
                                return Err(LinkError::Unsupported(code))
                            }
                            // Eco de nuestra propia petición: no es respuesta.
                            MspPacketDirection::ToFlightController => {}
                        }
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(LinkError::Gone(e.to_string())),
            }
            if t0.elapsed() >= timeout {
                return Err(LinkError::Timeout(code));
            }
        }
    }

    /// Saludo: `MSP_API_VERSION` en v2 y, si no contesta, en v1 (la sesión
    /// entera sigue en el formato que haya funcionado).
    pub fn handshake(&mut self) -> Result<(u8, u8), LinkError> {
        for v2 in [true, false] {
            self.v2 = v2;
            match self.request(cmd::API_VERSION, REPLY_TIMEOUT) {
                Ok(d) => {
                    return super::proto::api_version(&d)
                        .ok_or(LinkError::Timeout(cmd::API_VERSION))
                }
                Err(LinkError::Timeout(_)) => continue,
                Err(e) => return Err(e),
            }
        }
        Err(LinkError::Timeout(cmd::API_VERSION))
    }
}

/// VCP USB de las placas Betaflight (`usbd_desc.c`): STM32, GD32 y AT32.
/// Los puentes USB-UART (CP210x, CH340…) no se listan: suelen ser radios o GPS.
pub const FC_VCP: [(u16, u16); 3] = [(0x0483, 0x5740), (0x28E9, 0x018A), (0x2E3C, 0x5740)];

/// Un puerto candidato. Del número de serie USB (que sale del UID del MCU)
/// solo se guarda un resumen.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BenchPort {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub product: Option<String>,
    pub serial_hash: Option<String>,
}

/// Resumen corto (SHA-256) de un identificador de la unidad: sirve para
/// reconocerla sin publicar el número.
pub fn short_hash(raw: &[u8]) -> String {
    let d = Sha256::digest([b"cometa-bench:".as_slice(), raw].concat());
    d[..6].iter().map(|b| format!("{b:02x}")).collect()
}

/// Puertos de FC conectados. Solo enumera: no abre ninguno.
pub fn list_ports() -> Vec<BenchPort> {
    let Ok(ports) = serialport::available_ports() else {
        return Vec::new();
    };
    ports
        .into_iter()
        .filter_map(|p| {
            let serialport::SerialPortType::UsbPort(info) = p.port_type else {
                return None;
            };
            FC_VCP.contains(&(info.vid, info.pid)).then(|| BenchPort {
                name: p.port_name,
                vid: info.vid,
                pid: info.pid,
                product: info.product,
                serial_hash: info.serial_number.map(|s| short_hash(s.as_bytes())),
            })
        })
        .collect()
}

/// Abre el puerto de la FC. Es el único `serialport::new` del banco.
pub fn open(name: &str) -> Result<Box<dyn Transport>, String> {
    let mut port = serialport::new(name, crate::drivers::betaflight::msp::MSP_BAUD)
        .timeout(Duration::from_millis(20))
        .open()
        .map_err(|e| e.to_string())?;
    // El VCP ignora DTR/RTS; se fijan para no depender del valor por defecto.
    let _ = port.write_data_terminal_ready(true);
    Ok(Box::new(port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::mock::{MockFc, Scenario};

    /// Comandos de escritura o peligrosos que nunca deben salir.
    const DANGEROUS: [u16; 14] = [
        11,     // MSP_SET_NAME
        35,     // MSP_SET_MODE_RANGE
        37,     // MSP_SET_FEATURE_CONFIG
        68,     // MSP_REBOOT
        71,     // MSP_DATAFLASH_READ (lectura con argumentos: fuera de v1)
        72,     // MSP_DATAFLASH_ERASE
        99,     // MSP_SET_ARMING_DISABLED
        200,    // MSP_SET_RAW_RC
        205,    // MSP_ACC_CALIBRATION
        208,    // MSP_RESET_CONF
        214,    // MSP_SET_MOTOR
        245,    // MSP_SET_PASSTHROUGH
        250,    // MSP_EEPROM_WRITE
        0x3003, // MSP2_SEND_DSHOT_COMMAND
    ];

    #[test]
    fn every_setter_and_dangerous_id_is_refused_before_the_port() {
        let fc = MockFc::new(Scenario::usb_only());
        let log = fc.log();
        let mut link = FcLink::new(Box::new(fc));
        let mut refused = 0;
        // Todo el rango v1, los setters 200-255 y unos cuantos v2.
        for code in (0..=255u16).chain([0x1000, 0x100A, 0x3000, 0x3003, 0xFFFF]) {
            if !is_allowed(code) {
                assert_eq!(
                    link.request(code, Duration::from_millis(1)),
                    Err(LinkError::Refused(code))
                );
                refused += 1;
            }
        }
        for code in DANGEROUS {
            assert!(!is_allowed(code), "{code} no puede estar permitido");
        }
        for code in 200..=255 {
            assert!(!is_allowed(code), "setter {code}");
        }
        assert!(log.lock().unwrap().received.is_empty(), "nada llegó al FC");
        assert_eq!(link.refused, refused);
        assert_eq!(link.sent, 0);
    }

    #[test]
    fn allowed_reads_reach_the_fc_and_unsolicited_frames_are_ignored() {
        let mut fc = MockFc::new(Scenario::usb_only());
        fc.push_displayport = true; // el OSD por MSP mete tramas sin pedir
        let log = fc.log();
        let mut link = FcLink::new(Box::new(fc));
        assert_eq!(link.handshake(), Ok((1, 46)));
        let d = link.request(cmd::FC_VARIANT, REPLY_TIMEOUT).unwrap();
        assert_eq!(d, b"BTFL");
        let received = log.lock().unwrap().received.clone();
        assert_eq!(received, [cmd::API_VERSION, cmd::FC_VARIANT]);
        assert!(received.iter().all(|c| is_allowed(*c)));
    }

    #[test]
    fn a_reply_split_across_reads_is_not_lost() {
        let mut fc = MockFc::new(Scenario::usb_only());
        fc.chunk = 3; // el mock entrega de 3 en 3 bytes
        let mut link = FcLink::new(Box::new(fc));
        let d = link.request(cmd::STATUS_EX, REPLY_TIMEOUT).unwrap();
        assert_eq!(super::super::proto::status(&d).unwrap().cycle_us, 309);
    }

    #[test]
    fn handshake_falls_back_to_v1() {
        let mut fc = MockFc::new(Scenario::usb_only());
        fc.v1_only = true;
        let mut link = FcLink::new(Box::new(fc));
        assert_eq!(link.handshake(), Ok((1, 46)));
        assert!(!link.v2);
        // Un comando v2 no se puede codificar en v1: se rechaza, no se manda.
        assert_eq!(
            link.request(cmd::MSP2_COMMON_SERIAL_CONFIG, REPLY_TIMEOUT),
            Err(LinkError::Refused(cmd::MSP2_COMMON_SERIAL_CONFIG))
        );
    }

    #[test]
    fn unplugging_is_reported_as_gone() {
        let fc = MockFc::new(Scenario::usb_only());
        let log = fc.log();
        let mut link = FcLink::new(Box::new(fc));
        log.lock().unwrap().unplugged = true;
        assert!(matches!(
            link.request(cmd::STATUS_EX, REPLY_TIMEOUT),
            Err(LinkError::Gone(_))
        ));
    }

    #[test]
    fn serial_hash_is_short_and_stable() {
        let h = short_hash(b"0123456789AB");
        assert_eq!(h.len(), 12);
        assert_eq!(h, short_hash(b"0123456789AB"));
        assert_ne!(h, short_hash(b"0123456789AC"));
    }
}
