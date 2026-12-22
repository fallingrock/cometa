//! Descarga de la caja negra (Blackbox) por MSP v2 en modo 100 % solo lectura.
//!
//! Usa exclusivamente `MSP_DATAFLASH_READ` (cmd 71) en bloques de 4096 B con
//! `compress = 0`, respetando la longitud real devuelta por la FC (que trunca
//! al tamaño de su búfer o al fin del volumen). Nunca borra la flash.
//! Trocea las cabeceras ASCII `H Product:` sin añadir ninguna dependencia nueva.

use super::link::{FcLink, LinkError};
use super::proto::{self, FlashSummary, Status};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Tamaño pedido en cada transacción `MSP_DATAFLASH_READ` (4 KiB).
pub const CHUNK_SIZE: u16 = 4096;
/// Plazo por bloque de 4 KiB.
const CHUNK_TIMEOUT: Duration = Duration::from_millis(800);
/// Reintentos por bloque ante timeout transitorio.
const CHUNK_RETRIES: u8 = 2;

/// Cabecera resumida de un registro encontrado dentro de un `.bbl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BblLogSummary {
    pub index: usize,
    pub offset: usize,
    /// Tamaño útil del registro (sin el relleno `0xFF` de cola).
    pub size_bytes: usize,
    pub product: String,
    pub firmware: Option<String>,
    /// Fecha de `H Log start datetime` (`None` si no hay RTC / `0000-01-01`).
    pub log_start_datetime: Option<String>,
    /// Tensión de referencia en centivoltios (`H vbatref:403` = 4,03 V).
    pub vbatref_cv: Option<u16>,
    pub craft_name: Option<String>,
}

/// Resultado de una descarga `.bbl` verificada en disco.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlackboxDownload {
    /// Reports are shared: only the file name leaves, never the user's folders.
    #[serde(serialize_with = "file_name_only")]
    pub path: PathBuf,
    pub bytes: usize,
    pub sha256: String,
    pub verified: bool,
    pub logs: Vec<BblLogSummary>,
}

fn file_name_only<S: serde::Serializer>(path: &Path, out: S) -> Result<S::Ok, S::Error> {
    let name = path.file_name().unwrap_or_default();
    out.serialize_str(&name.to_string_lossy())
}

/// Estado visible de la descarga de Blackbox en la UI del banco.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub enum BlackboxState {
    #[default]
    Idle,
    Downloading {
        done: u32,
        total: u32,
    },
    Done(BlackboxDownload),
    Cancelled,
    Failed(String),
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Descarga el contenido usado de la flash por MSP v2, lo guarda atómicamente
/// en `output_path`, relee el archivo para verificar el SHA-256 y trocea las
/// cabeceras `H Product:`.
///
/// Precondiciones obligatorias:
/// - La sesión debe estar en MSP v2 (`link.v2 == true`).
/// - El último `MSP_STATUS` debe confirmar que el FC está desarmado.
/// - `flash` debe indicar soportada, lista y `used_bytes > 0`.
pub fn download_to_file(
    link: &mut FcLink,
    status: Option<&Status>,
    flash: Option<FlashSummary>,
    output_path: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u32, u32),
) -> Result<BlackboxDownload, DownloadError> {
    if !link.v2 {
        return Err(DownloadError::V1Fallback);
    }
    match status {
        None => return Err(DownloadError::UnknownArmState),
        Some(s) if s.armed() => return Err(DownloadError::Armed),
        Some(_) => {}
    }
    let summary = flash.ok_or(DownloadError::NotReady)?;
    if !summary.supported || !summary.ready {
        return Err(DownloadError::NotReady);
    }
    let total = summary.used_bytes;
    if total == 0 {
        return Err(DownloadError::Empty);
    }

    let mut data = Vec::with_capacity(total as usize);
    let mut offset: u32 = 0;
    on_progress(0, total);

    while offset < total {
        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        let remaining = total - offset;
        let ask = remaining.min(CHUNK_SIZE as u32) as u16;
        let chunk = read_chunk_with_retry(link, offset, ask)?;
        if chunk.compress != 0 {
            return Err(DownloadError::CompressedChunk(chunk.compress));
        }
        if chunk.address != offset {
            return Err(DownloadError::AddressMismatch {
                expected: offset,
                got: chunk.address,
            });
        }
        if chunk.data.is_empty() {
            // El FC cortó antes del tamaño que anunció `DATAFLASH_SUMMARY`.
            // No se acepta un fichero truncado como válido.
            break;
        }
        // Respetamos estrictamente la longitud real devuelta por la FC.
        let take = chunk.data.len().min(remaining as usize);
        data.extend_from_slice(&chunk.data[..take]);
        offset = offset.saturating_add(take as u32);
        on_progress(offset, total);
    }

    if offset < total {
        return Err(DownloadError::Truncated { got: offset, total });
    }

    let expected_sha = sha256_hex(&data);
    write_atomic_bytes(output_path, &data).map_err(DownloadError::Io)?;

    // Verificación obligatoria leyendo de nuevo desde disco.
    let disk_bytes = std::fs::read(output_path).map_err(|e| DownloadError::Io(e.to_string()))?;
    let disk_sha = sha256_hex(&disk_bytes);
    if disk_sha != expected_sha {
        return Err(DownloadError::ShaMismatch);
    }

    let logs = parse_bbl_headers(&data);
    Ok(BlackboxDownload {
        path: output_path.to_path_buf(),
        bytes: data.len(),
        sha256: disk_sha,
        verified: true,
        logs,
    })
}

fn read_chunk_with_retry(
    link: &mut FcLink,
    offset: u32,
    size: u16,
) -> Result<proto::DataflashChunk, DownloadError> {
    let mut last_err = None;
    for _ in 0..=CHUNK_RETRIES {
        match link.read_dataflash_chunk(offset, size, CHUNK_TIMEOUT) {
            Ok(c) => return Ok(c),
            Err(LinkError::Timeout(c)) => last_err = Some(LinkError::Timeout(c)),
            Err(LinkError::Gone(e)) => return Err(DownloadError::LinkGone(e)),
            Err(e) => return Err(DownloadError::Protocol(e.to_string())),
        }
    }
    Err(DownloadError::Protocol(
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "timeout en MSP_DATAFLASH_READ".into()),
    ))
}

fn write_atomic_bytes(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("bbl.tmp");
    let res = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(data)?;
        f.sync_all()
    });
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    V1Fallback,
    UnknownArmState,
    Armed,
    NotReady,
    Empty,
    Cancelled,
    CompressedChunk(u8),
    AddressMismatch {
        expected: u32,
        got: u32,
    },
    LinkGone(String),
    Protocol(String),
    Io(String),
    ShaMismatch,
    /// La FC dejó de devolver datos antes del tamaño que anunció el resumen.
    Truncated {
        got: u32,
        total: u32,
    },
}

impl DownloadError {
    pub fn message(&self) -> String {
        match self {
            Self::V1Fallback => "La descarga requiere MSP v2 (esta sesión cayó a MSP v1).".into(),
            Self::UnknownArmState => {
                "No se puede descargar sin confirmar antes el estado de armado (MSP_STATUS).".into()
            }
            Self::Armed => "No se descarga la caja negra con el dron armado.".into(),
            Self::NotReady => "La flash de la caja negra no está lista.".into(),
            Self::Empty => "La flash está vacía (0 B).".into(),
            Self::Cancelled => "Descarga cancelada.".into(),
            Self::CompressedChunk(c) => {
                format!("La FC devolvió un bloque comprimido ({c}); se esperaba compress=0.")
            }
            Self::AddressMismatch { expected, got } => {
                format!("Dirección MSP inesperada: esperada {expected}, recibida {got}.")
            }
            Self::LinkGone(e) => format!("Puerto USB perdido durante la descarga: {e}"),
            Self::Protocol(e) => format!("Error MSP al leer la flash: {e}"),
            Self::Io(e) => format!("No se pudo guardar el archivo .bbl: {e}"),
            Self::ShaMismatch => "El SHA-256 leído del disco no coincide con lo descargado.".into(),
            Self::Truncated { got, total } => format!(
                "Descarga incompleta: la FC solo entregó {got} de {total} B. No se da por válida."
            ),
        }
    }
}

const MARKER: &[u8] = b"H Product:";

/// Localiza todas las cabeceras `H Product:` dentro de un volcado `.bbl` y
/// extrae sus metadatos principales sin decodificar las tramas binarias.
pub fn parse_bbl_headers(data: &[u8]) -> Vec<BblLogSummary> {
    let mut offsets = Vec::new();
    let mut pos = 0;
    while pos + MARKER.len() <= data.len() {
        if let Some(rel) = find_bytes(&data[pos..], MARKER) {
            let abs = pos + rel;
            offsets.push(abs);
            pos = abs + MARKER.len();
        } else {
            break;
        }
    }

    offsets
        .iter()
        .enumerate()
        .map(|(index, &start)| {
            let raw_end = offsets.get(index + 1).copied().unwrap_or(data.len());
            let slice = &data[start..raw_end];
            // Recortar relleno 0xFF de flash borrada al final del segmento.
            let trimmed_len = slice
                .iter()
                .rposition(|&b| b != 0xFF)
                .map_or(0, |last| last + 1);

            let mut product = String::new();
            let mut firmware = None;
            let mut log_start_datetime = None;
            let mut vbatref_cv = None;
            let mut craft_name = None;

            let mut cursor = 0;
            while cursor < trimmed_len {
                let rest = &slice[cursor..trimmed_len];
                if !rest.starts_with(b"H ") {
                    break;
                }
                let line_end = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
                let line_bytes = &rest[..line_end];
                let line = String::from_utf8_lossy(line_bytes)
                    .trim_end_matches('\r')
                    .to_string();
                if let Some((key, val)) = line[2..].split_once(':') {
                    let val = val.trim();
                    match key {
                        "Product" => product = val.to_string(),
                        "Firmware revision" if !val.is_empty() => {
                            firmware = Some(val.to_string());
                        }
                        "Log start datetime"
                            if !val.is_empty() && !val.starts_with("0000-01-01") =>
                        {
                            log_start_datetime = Some(val.to_string());
                        }
                        "vbatref" => {
                            vbatref_cv = val.parse::<u16>().ok();
                        }
                        "Craft name" if !val.is_empty() => {
                            craft_name = Some(val.to_string());
                        }
                        _ => {}
                    }
                }
                cursor += line_end + usize::from(line_end < rest.len());
            }

            BblLogSummary {
                index,
                offset: start,
                size_bytes: trimmed_len,
                product,
                firmware,
                log_start_datetime,
                vbatref_cv,
                craft_name,
            }
        })
        .collect()
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::link::{is_allowed, FcLink};
    use crate::bench::mock::{MockFc, Scenario};
    use crate::bench::proto::cmd;

    fn synthetic_bbl() -> Vec<u8> {
        let mut buf = Vec::new();
        // Registro 0 en offset 0 con fecha y vbatref 403 (4,03 V)
        buf.extend_from_slice(
            b"H Product:Blackbox flight data recorder by Nicholas Sherlock\n\
              H Firmware revision:Betaflight 4.5.3 (0e533ba76) STM32G47X\n\
              H Craft name:Meteor75 Pro\n\
              H Log start datetime:2026-01-15T10:20:30.000+00:00\n\
              H vbatref:403\n\
              I\x01\x02\x03\x04binary-log-zero-payload",
        );
        // Relleno 0xFF hasta el offset 4096 (simula alineación de páginas flash)
        buf.resize(4096, 0xFF);
        // Registro 1 en offset 4096 sin RTC (0000-01-01) y vbatref 422 (4,22 V)
        buf.extend_from_slice(
            b"H Product:Blackbox flight data recorder by Nicholas Sherlock\n\
              H Firmware revision:Betaflight 4.5.3 (0e533ba76) STM32G47X\n\
              H Craft name:Meteor75 Pro\n\
              H Log start datetime:0000-01-01T00:00:00.000+00:00\n\
              H vbatref:422\n",
        );
        // Añadir carga binaria de ~6 KB para forzar varias peticiones fragmentadas.
        for i in 0..6013usize {
            buf.push((i % 251) as u8);
        }
        buf
    }

    #[test]
    fn fragmented_download_verifies_sha256_and_splits_h_product_headers() {
        let bbl = synthetic_bbl();
        let mut scenario = Scenario::usb_only();
        scenario.flash_used = bbl.len() as u32;
        scenario.flash_data = bbl.clone();
        // Simular que la FC trunca cada respuesta a 1500 B aunque pidamos 4096 B.
        scenario.flash_max_chunk = 1500;

        let fc = MockFc::new(scenario);
        let log = fc.log();
        let mut link = FcLink::new(Box::new(fc));
        assert_eq!(link.handshake(), Ok((1, 46)));
        assert!(link.v2);

        let status = proto::status(&link.request(cmd::STATUS_EX, CHUNK_TIMEOUT).unwrap()).unwrap();
        let flash =
            proto::dataflash_summary(&link.request(cmd::DATAFLASH_SUMMARY, CHUNK_TIMEOUT).unwrap());

        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("test.bbl");
        let cancel = AtomicBool::new(false);
        let mut progress = Vec::new();

        let dl = download_to_file(&mut link, Some(&status), flash, &out, &cancel, |d, t| {
            progress.push((d, t));
        })
        .unwrap();

        assert!(dl.verified);
        assert_eq!(dl.bytes, bbl.len());
        assert_eq!(dl.sha256, sha256_hex(&bbl));
        assert_eq!(std::fs::read(&out).unwrap(), bbl);

        // Progreso monotónico y completo (7+ bloques por el truncado a 1500 B).
        assert!(progress.len() >= 8, "{progress:?}");
        assert_eq!(progress.first(), Some(&(0, bbl.len() as u32)));
        assert_eq!(progress.last(), Some(&(bbl.len() as u32, bbl.len() as u32)));
        assert!(progress.windows(2).all(|w| w[0].0 <= w[1].0));

        // Troceo de cabeceras H Product:
        assert_eq!(dl.logs.len(), 2);
        assert_eq!(dl.logs[0].offset, 0);
        assert_eq!(
            dl.logs[0].log_start_datetime.as_deref(),
            Some("2026-01-15T10:20:30.000+00:00")
        );
        assert_eq!(dl.logs[0].vbatref_cv, Some(403));
        assert_eq!(dl.logs[0].craft_name.as_deref(), Some("Meteor75 Pro"));
        assert!(dl.logs[0].size_bytes < 4096, "recorta relleno 0xFF");

        assert_eq!(dl.logs[1].offset, 4096);
        assert_eq!(dl.logs[1].log_start_datetime, None, "0000-01-01 = sin RTC");
        assert_eq!(dl.logs[1].vbatref_cv, Some(422));

        // Lista blanca: cero comandos prohibidos (nunca MSP_DATAFLASH_ERASE = 72).
        let received = log.lock().unwrap().received.clone();
        assert!(received.contains(&cmd::DATAFLASH_READ));
        assert!(!received.contains(&72));
        assert!(received.iter().all(|c| is_allowed(*c)));
    }

    /// Si la FC anuncia más bytes de los que entrega, el fichero no se acepta
    /// como verificado: antes se marcaba `verified: true` con datos truncados.
    #[test]
    fn a_short_download_is_rejected_instead_of_being_marked_verified() {
        let bbl = synthetic_bbl();
        let mut scenario = Scenario::usb_only();
        // Anuncia el doble de lo que hay: la FC se queda sin datos a mitad.
        scenario.flash_used = (bbl.len() as u32) * 2;
        scenario.flash_data = bbl.clone();

        let fc = MockFc::new(scenario);
        let mut link = FcLink::new(Box::new(fc));
        assert_eq!(link.handshake(), Ok((1, 46)));

        let status = proto::status(&link.request(cmd::STATUS_EX, CHUNK_TIMEOUT).unwrap()).unwrap();
        let flash =
            proto::dataflash_summary(&link.request(cmd::DATAFLASH_SUMMARY, CHUNK_TIMEOUT).unwrap());

        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("short.bbl");
        let cancel = AtomicBool::new(false);
        let err = download_to_file(&mut link, Some(&status), flash, &out, &cancel, |_, _| {})
            .expect_err("una descarga corta no puede darse por buena");
        assert!(
            matches!(err, DownloadError::Truncated { got, total } if got == bbl.len() as u32 && total == bbl.len() as u32 * 2),
            "{err:?}"
        );
    }

    #[test]
    fn refuses_download_on_v1_or_when_armed_or_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("nope.bbl");
        let cancel = AtomicBool::new(false);
        let flash = Some(FlashSummary {
            supported: true,
            ready: true,
            sectors: 256,
            total_bytes: 16_777_216,
            used_bytes: 4096,
        });
        let disarmed = Status::default();

        // 1. Sesión caída a MSP v1 -> rechazo sin enviar DATAFLASH_READ.
        let mut fc_v1 = MockFc::new(Scenario::usb_only());
        fc_v1.v1_only = true;
        let log_v1 = fc_v1.log();
        let mut link_v1 = FcLink::new(Box::new(fc_v1));
        link_v1.handshake().unwrap();
        assert!(!link_v1.v2);
        assert_eq!(
            download_to_file(
                &mut link_v1,
                Some(&disarmed),
                flash,
                &out,
                &cancel,
                |_, _| {}
            ),
            Err(DownloadError::V1Fallback)
        );
        assert!(!log_v1
            .lock()
            .unwrap()
            .received
            .contains(&cmd::DATAFLASH_READ));

        // 2. Dron armado -> rechazo.
        let mut link = FcLink::new(Box::new(MockFc::new(Scenario::armed())));
        let armed = Status {
            mode_flags: 1,
            ..Default::default()
        };
        assert_eq!(
            download_to_file(&mut link, Some(&armed), flash, &out, &cancel, |_, _| {}),
            Err(DownloadError::Armed)
        );

        // 3. Sin MSP_STATUS -> rechazo.
        assert_eq!(
            download_to_file(&mut link, None, flash, &out, &cancel, |_, _| {}),
            Err(DownloadError::UnknownArmState)
        );

        // 4. Cancelado antes del primer bloque -> Cancelled.
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            download_to_file(&mut link, Some(&disarmed), flash, &out, &cancel, |_, _| {}),
            Err(DownloadError::Cancelled)
        );
    }
}
