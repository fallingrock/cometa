//! Actualizaciones desde las releases de GitHub.
//!
//! Cada release publica `cometa.exe` y `cometa.exe.sha256` (los sube el CI al
//! etiquetar `vX.Y.Z`). Solo se sustituye el exe: las DLL de ffmpeg y ONNX
//! Runtime y el modelo se quedan en la carpeta instalada.
//! shortcut: si una versión cambia las DLL, hay que reinstalar a mano; entonces
//! publicar también un zip completo y descargarlo aquí.
//! shortcut: el .sha256 viene de la misma release: protege la descarga, no una
//! cuenta de GitHub comprometida; para eso, firmar el exe y verificar la firma aquí.

use flate2::read::GzDecoder;
use ring::signature::{UnparsedPublicKey, ED25519};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const REPO: &str = "josete734/cometa";
pub const ASSET: &str = "cometa.exe";
pub const RUNTIME_ASSET: &str = "cometa-runtime.tar.gz";
/// Techo de descarga: el exe pesa ~17 MB; algo mucho mayor no es nuestro exe.
const MAX_BYTES: u64 = 150 * 1024 * 1024;
/// Techo de extracción del paquete de DLLs de runtime (FFmpeg + ONNX Runtime).
pub const MAX_RUNTIME_BYTES: u64 = 250 * 1024 * 1024;

/// Clave pública Ed25519 (32 bytes) de firma de releases oficiales de Cometa.
/// Fingerprint hex: `8fb57eec8bdb595ce136402c2b8de49e3bee1017499537502343783159235854`.
pub const RELEASE_PUBKEY: [u8; 32] = [
    0x8f, 0xb5, 0x7e, 0xec, 0x8b, 0xdb, 0x59, 0x5c, 0xe1, 0x36, 0x40, 0x2c, 0x2b, 0x8d, 0xe4, 0x9e,
    0x3b, 0xee, 0x10, 0x17, 0x49, 0x95, 0x37, 0x50, 0x23, 0x43, 0x78, 0x31, 0x59, 0x23, 0x58, 0x54,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub exe_url: String,
    pub sha_url: String,
    /// Firma Ed25519 de `cometa.exe.sha256` (`cometa.exe.sha256.sig`).
    pub sig_url: Option<String>,
    /// Paquete opcional de DLLs de runtime (`cometa-runtime.tar.gz`).
    pub runtime_url: Option<String>,
    pub runtime_sha_url: Option<String>,
    /// Notas de la release (Markdown tal cual). Texto externo: solo se pinta como texto.
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing(String),
    /// Exe nuevo en su sitio: falta reiniciar.
    Installed(String),
    Failed(String),
}

/// "v0.4.0" o "0.4.0" → (0, 4, 0). Sufijos tipo "-rc1" no se aceptan.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut it = s.trim().trim_start_matches('v').split('.');
    let v = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    it.next().is_none().then_some(v)
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

/// Las descargas solo pueden venir de las releases de este repo.
fn trusted(url: &str) -> bool {
    url.starts_with(&format!("https://github.com/{REPO}/releases/download/"))
}

/// Respuesta de `GET /repos/{REPO}/releases/latest` → Release.
pub fn parse_release(json: &serde_json::Value) -> Result<Release, String> {
    let tag = json["tag_name"].as_str().ok_or("release sin tag_name")?;
    if parse_version(tag).is_none() {
        return Err(format!("versión no válida: {tag}"));
    }
    let url_of = |name: &str| {
        json["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["name"].as_str() == Some(name))
            .and_then(|a| a["browser_download_url"].as_str())
            .map(str::to_string)
    };
    let exe_url = url_of(ASSET).ok_or_else(|| format!("la release {tag} no trae {ASSET}"))?;
    let sha_url = url_of(&format!("{ASSET}.sha256"))
        .ok_or_else(|| format!("la release {tag} no trae {ASSET}.sha256"))?;
    let sig_url = url_of(&format!("{ASSET}.sha256.sig"));
    let runtime_url = url_of(RUNTIME_ASSET);
    let runtime_sha_url = url_of(&format!("{RUNTIME_ASSET}.sha256"));
    if !trusted(&exe_url)
        || !trusted(&sha_url)
        || sig_url.as_deref().is_some_and(|u| !trusted(u))
        || runtime_url.as_deref().is_some_and(|u| !trusted(u))
        || runtime_sha_url.as_deref().is_some_and(|u| !trusted(u))
    {
        return Err("enlace de descarga fuera del repo de Cometa".into());
    }
    let notes: String = json["body"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(4000)
        .collect();
    Ok(Release {
        version: tag.trim_start_matches('v').to_string(),
        exe_url,
        sha_url,
        sig_url,
        runtime_url,
        runtime_sha_url,
        notes,
    })
}

/// "<64 hex>  cometa.exe" → hex en minúsculas.
pub fn parse_sha_line(text: &str) -> Option<String> {
    let hex = text.split_whitespace().next()?.to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Parsea una firma Ed25519 en crudo (64 bytes) o en hexadecimal (128 caracteres).
pub fn parse_sig_bytes(raw: &[u8]) -> Option<[u8; 64]> {
    if raw.len() == 64 {
        let mut out = [0u8; 64];
        out.copy_from_slice(raw);
        return Some(out);
    }
    let s = std::str::from_utf8(raw).ok()?.trim();
    if s.len() != 128 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 64];
    for (i, chunk) in s.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let hex = std::str::from_utf8(chunk).ok()?;
        out[i] = u8::from_str_radix(hex, 16).ok()?;
    }
    Some(out)
}

/// Verifica estrictamente una firma Ed25519 contra `pubkey`.
/// Falla cerrado si `pubkey` es todo ceros (placeholder sin ceremonia de claves).
pub fn verify_ed25519_with_key(
    pubkey: &[u8; 32],
    message: &[u8],
    sig: &[u8; 64],
) -> Result<(), String> {
    if pubkey.iter().all(|&b| b == 0) {
        return Err(
            "clave pública Ed25519 no configurada en este binario (verificación bloqueada)".into(),
        );
    }
    UnparsedPublicKey::new(&ED25519, pubkey)
        .verify(message, sig)
        .map_err(|_| "firma Ed25519 no válida: actualización rechazada".to_string())
}

/// Extrae un paquete `cometa-runtime.tar.gz` (POSIX ustar sobre gzip) en `dest_dir`.
/// Solo permite ficheros regulares planos `*.dll` (sin rutas relativas, sin `..`,
/// sin enlaces simbólicos y con tope estricto de `MAX_RUNTIME_BYTES`).
pub fn extract_runtime_tar_gz(gz_bytes: &[u8], dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut decoder = GzDecoder::new(gz_bytes);
    let mut tar = Vec::new();
    decoder
        .by_ref()
        .take(MAX_RUNTIME_BYTES + 1)
        .read_to_end(&mut tar)
        .map_err(|e| format!("error descomprimiendo runtime: {e}"))?;
    if tar.len() as u64 > MAX_RUNTIME_BYTES {
        return Err("el paquete de runtime supera el límite de 250 MB".into());
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let mut extracted = Vec::new();
    let mut offset = 0usize;
    while offset + 512 <= tar.len() {
        let hdr = &tar[offset..offset + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[0..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = std::str::from_utf8(&hdr[0..name_end])
            .map_err(|_| "nombre no UTF-8 en tar de runtime".to_string())?
            .trim_start_matches("./");
        let typeflag = hdr[156];
        let size_str = std::str::from_utf8(&hdr[124..136])
            .map_err(|_| "tamaño no válido en tar de runtime".to_string())?
            .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        let size = usize::from_str_radix(size_str, 8)
            .map_err(|_| format!("tamaño octal no válido en tar: {size_str:?}"))?;
        offset += 512;
        if offset + size > tar.len() {
            return Err("archivo tar de runtime truncado".into());
        }
        let payload = &tar[offset..offset + size];
        offset += size.div_ceil(512) * 512;

        // Solo ficheros regulares ('0' o '\0') y solo nombres planos *.dll.
        if typeflag != b'0' && typeflag != 0 {
            return Err(format!(
                "entrada no permitida en runtime (tipo {typeflag}): {name}"
            ));
        }
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.contains("..")
            || !name.to_ascii_lowercase().ends_with(".dll")
        {
            return Err(format!("ruta no permitida en runtime: {name}"));
        }
        let target = dest_dir.join(name);
        let part = dest_dir.join(format!("{name}.part"));
        std::fs::write(&part, payload).map_err(|e| format!("escribir {name}: {e}"))?;
        rename_retry(&part, &target).map_err(|e| format!("colocar {name}: {e}"))?;
        extracted.push(target);
    }
    Ok(extracted)
}

fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let name = exe.file_name().map(|n| n.to_string_lossy().into_owned());
    exe.with_file_name(format!("{}{suffix}", name.unwrap_or_else(|| ASSET.into())))
}

/// El antivirus abre el exe recién escrito unos instantes y Windows niega el
/// renombrado (error 32/5): se reintenta ~3 s antes de rendirse.
pub fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = std::fs::rename(from, to);
    for _ in 0..15 {
        if last.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        last = std::fs::rename(from, to);
    }
    last
}

/// Deja `bytes` como el exe. Windows deja renombrar un exe en marcha, no
/// sobrescribirlo: el actual pasa a `.old` y se borra en el siguiente arranque.
pub fn swap_in(exe: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let new = sibling(exe, ".new");
    let old = sibling(exe, ".old");
    // sync_all: un apagón justo tras el cambio no debe dejar un exe vacío.
    let written = std::fs::File::create(&new).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&new);
        return Err(format!("no pude escribir {}: {e}", new.display()));
    }
    let _ = std::fs::remove_file(&old);
    if let Err(e) = rename_retry(exe, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("no pude apartar el exe actual: {e}"));
    }
    if let Err(e) = rename_retry(&new, exe) {
        // Sin esto el acceso directo apuntaría a un exe que ya no existe.
        let back = match rename_retry(&old, exe) {
            Ok(()) => String::new(),
            Err(r) => format!(
                " (y al revertir: {r}; el original está en {})",
                old.display()
            ),
        };
        let _ = std::fs::remove_file(&new);
        return Err(format!("no pude colocar el exe nuevo: {e}{back}"));
    }
    Ok(())
}

/// Borra el `.old` que deja una actualización (al arrancar ya no está en uso).
pub fn cleanup_old(exe: &Path) {
    let _ = std::fs::remove_file(sibling(exe, ".old"));
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("cometa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| format!("cliente HTTP: {e}"))
}

/// GitHub limita a 60 consultas por hora sin cuenta: ese 403 no es un fallo de Cometa.
fn http_error(code: u16) -> String {
    match code {
        403 | 429 => "GitHub limita las consultas: prueba de nuevo dentro de un rato".into(),
        404 => "GitHub no tiene esa versión publicada".into(),
        _ => format!("GitHub respondió {code}"),
    }
}

async fn get_bytes(c: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    get_bytes_limit(c, url, MAX_BYTES).await
}

async fn get_bytes_limit(
    c: &reqwest::Client,
    url: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let resp = c.get(url).send().await.map_err(|e| {
        if e.is_connect() || e.is_timeout() {
            "sin conexión con GitHub".to_string()
        } else {
            format!("GitHub no respondió: {e}")
        }
    })?;
    if !resp.status().is_success() {
        return Err(http_error(resp.status().as_u16()));
    }
    if resp.content_length().is_some_and(|n| n > max_bytes) {
        return Err("la descarga es demasiado grande".into());
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("descarga cortada: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("la descarga es demasiado grande".into());
    }
    Ok(bytes.to_vec())
}

pub async fn latest() -> Result<Release, String> {
    let c = client()?;
    let body = get_bytes(
        &c,
        &format!("https://api.github.com/repos/{REPO}/releases/latest"),
    )
    .await?;
    let json: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("respuesta no válida: {e}"))?;
    parse_release(&json)
}

pub async fn install(rel: &Release, exe: &Path) -> Result<(), String> {
    let sig_url = rel
        .sig_url
        .as_deref()
        .ok_or("la release no incluye firma Ed25519 (cometa.exe.sha256.sig)")?;
    let c = client()?;
    let sha_text = get_bytes(&c, &rel.sha_url).await?;
    let sig_raw = get_bytes(&c, sig_url).await?;
    let sig = parse_sig_bytes(&sig_raw).ok_or("la firma Ed25519 tiene un formato no válido")?;
    verify_ed25519_with_key(&RELEASE_PUBKEY, &sha_text, &sig)?;
    let want = parse_sha_line(&String::from_utf8_lossy(&sha_text))
        .ok_or("el fichero .sha256 no es válido")?;
    let bytes = get_bytes(&c, &rel.exe_url).await?;
    let got = sha256_hex(&bytes);
    if got != want {
        return Err(format!(
            "el exe descargado no coincide con su sha256 ({}… ≠ {}…)",
            &got[..12],
            &want[..12]
        ));
    }
    if let (Some(rt_url), Some(rt_sha_url), Some(dest_dir)) = (
        rel.runtime_url.as_deref(),
        rel.runtime_sha_url.as_deref(),
        exe.parent(),
    ) {
        let rt_sha_text = get_bytes(&c, rt_sha_url).await?;
        let rt_want = parse_sha_line(&String::from_utf8_lossy(&rt_sha_text))
            .ok_or("el fichero .sha256 del runtime no es válido")?;
        let rt_bytes = get_bytes_limit(&c, rt_url, MAX_RUNTIME_BYTES).await?;
        let rt_got = sha256_hex(&rt_bytes);
        if rt_got != rt_want {
            return Err(format!(
                "el paquete de runtime no coincide con su sha256 ({}… ≠ {}…)",
                &rt_got[..12],
                &rt_want[..12]
            ));
        }
        extract_runtime_tar_gz(&rt_bytes, dest_dir)?;
    }
    swap_in(exe, &bytes)
}

/// Estado compartido con la UI; el trabajo de red va en un hilo propio.
#[derive(Clone, Default)]
pub struct Updater {
    state: Arc<Mutex<UpdateState>>,
}

impl Updater {
    pub fn state(&self) -> UpdateState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, s: UpdateState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    /// Ocupado, o ya instalado: el exe en marcha sigue siendo el viejo, así que
    /// otra búsqueda ofrecería la misma versión y una segunda instalación fallaría.
    fn busy(&self) -> bool {
        matches!(
            self.state(),
            UpdateState::Checking | UpdateState::Installing(_) | UpdateState::Installed(_)
        )
    }

    fn spawn(&self, name: &str, job: impl FnOnce(&Updater) + Send + 'static) {
        let me = self.clone();
        let fail = self.clone();
        if std::thread::Builder::new()
            .name(name.into())
            .spawn(move || job(&me))
            .is_err()
        {
            fail.set(UpdateState::Failed("no pude arrancar el hilo".into()));
        }
    }

    pub fn check(&self) {
        if self.busy() {
            return;
        }
        self.set(UpdateState::Checking);
        self.spawn("cometa-update-check", |me| {
            let res = runtime().and_then(|rt| rt.block_on(latest()));
            // Para probar el flujo entero con la release vigente (COMETA_FAKE_VERSION=0.0.0).
            let current = std::env::var("COMETA_FAKE_VERSION")
                .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());
            me.set(match res {
                Ok(r) if is_newer(&r.version, &current) => UpdateState::Available(r),
                Ok(_) => UpdateState::UpToDate,
                Err(e) => UpdateState::Failed(e),
            });
        });
    }

    pub fn install(&self, rel: Release) {
        if self.busy() {
            return;
        }
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => return self.set(UpdateState::Failed(format!("ruta del exe: {e}"))),
        };
        self.set(UpdateState::Installing(rel.version.clone()));
        self.spawn("cometa-update-install", move |me| {
            let res = runtime().and_then(|rt| rt.block_on(install(&rel, &exe)));
            me.set(match res {
                Ok(()) => UpdateState::Installed(rel.version),
                Err(e) => UpdateState::Failed(e),
            });
        });
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("runtime: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_is_explained() {
        assert!(http_error(403).contains("limita"));
        assert!(http_error(500).contains("500"));
    }

    #[test]
    fn versions_compare_numerically() {
        assert_eq!(parse_version("v0.4.0"), Some((0, 4, 0)));
        assert_eq!(parse_version("0.10.2"), Some((0, 10, 2)));
        assert_eq!(parse_version("v1.0"), None);
        assert_eq!(parse_version("1.0.0-rc1"), None);
        assert_eq!(parse_version("1.0.0.1"), None);
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.4.0", "0.4.0"));
        assert!(!is_newer("0.3.9", "0.4.0"));
        assert!(!is_newer("basura", "0.1.0"));
    }

    fn release_json(exe_url: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name": "v0.5.0",
            "assets": [
                {"name": "cometa.exe", "browser_download_url": exe_url},
                {"name": "cometa.exe.sha256",
                 "browser_download_url": "https://github.com/josete734/cometa/releases/download/v0.5.0/cometa.exe.sha256"},
            ]
        })
    }

    #[test]
    fn release_parses_and_rejects_foreign_urls() {
        let ok = "https://github.com/josete734/cometa/releases/download/v0.5.0/cometa.exe";
        let r = parse_release(&release_json(ok)).unwrap();
        assert_eq!(r.version, "0.5.0");
        assert_eq!(r.exe_url, ok);
        for bad in [
            "https://evil.example/cometa.exe",
            "http://github.com/josete734/cometa/releases/download/v0.5.0/cometa.exe",
            "https://github.com/otro/cometa/releases/download/v0.5.0/cometa.exe",
        ] {
            assert!(parse_release(&release_json(bad)).is_err(), "{bad}");
        }
        assert_eq!(r.notes, "", "sin body, notas vacías");
        let mut with_body = release_json(ok);
        with_body["body"] = "### Añadido\n- Acerca de".repeat(1000).into();
        let r = parse_release(&with_body).unwrap();
        assert!(r.notes.starts_with("### Añadido"));
        assert_eq!(r.notes.chars().count(), 4000, "las notas se recortan");
        let mut no_sha = release_json(ok);
        no_sha["assets"].as_array_mut().unwrap().pop();
        assert!(parse_release(&no_sha).is_err());
    }

    #[test]
    fn sha_line_and_digest() {
        let hex = sha256_hex(b"abc");
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            parse_sha_line(&format!("{}  cometa.exe\n", hex.to_uppercase())),
            Some(hex)
        );
        assert_eq!(parse_sha_line("abc  cometa.exe"), None);
        assert_eq!(parse_sha_line(""), None);
    }

    #[test]
    fn swap_replaces_exe_and_keeps_old_until_cleanup() {
        let dir = std::env::temp_dir().join(format!("cometa-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("cometa.exe");
        std::fs::write(&exe, b"viejo").unwrap();
        swap_in(&exe, b"nuevo").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"nuevo");
        assert_eq!(std::fs::read(dir.join("cometa.exe.old")).unwrap(), b"viejo");
        assert!(!dir.join("cometa.exe.new").exists());
        swap_in(&exe, b"otra").unwrap();
        assert_eq!(std::fs::read(dir.join("cometa.exe.old")).unwrap(), b"nuevo");
        cleanup_old(&exe);
        assert!(!dir.join("cometa.exe.old").exists());
        // Sin exe que apartar, falla sin dejar el .new suelto.
        let missing = dir.join("no-existe.exe");
        assert!(swap_in(&missing, b"x").is_err());
        assert!(!dir.join("no-existe.exe.new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ed25519_signature_verification_is_strict() {
        use ring::rand::SystemRandom;
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pubkey: [u8; 32] = pair.public_key().as_ref().try_into().unwrap();
        let msg = b"deadbeef  cometa.exe";
        let sig_bytes: [u8; 64] = pair.sign(msg).as_ref().try_into().unwrap();

        // Firma válida pasa (tanto en binario como en hex).
        assert!(verify_ed25519_with_key(&pubkey, msg, &sig_bytes).is_ok());
        let hex: String = sig_bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(parse_sig_bytes(hex.as_bytes()), Some(sig_bytes));

        // Mensaje alterado falla.
        assert!(verify_ed25519_with_key(&pubkey, b"tampered", &sig_bytes).is_err());
        // Clave cero (placeholder) siempre falla cerrado.
        assert!(verify_ed25519_with_key(&[0u8; 32], msg, &sig_bytes).is_err());
        // La clave oficial incrustada en v1.0.0 está configurada y coincide con su hex.
        let pub_hex: String = RELEASE_PUBKEY.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            pub_hex,
            "8fb57eec8bdb595ce136402c2b8de49e3bee1017499537502343783159235854"
        );
    }

    fn make_tar_gz(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;
        let mut tar = Vec::new();
        for &(name, typeflag, data) in entries {
            let mut hdr = [0u8; 512];
            hdr[..name.len()].copy_from_slice(name.as_bytes());
            let size_oct = format!("{:011o}\0", data.len());
            hdr[124..136].copy_from_slice(size_oct.as_bytes());
            hdr[156] = typeflag;
            tar.extend_from_slice(&hdr);
            tar.extend_from_slice(data);
            let pad = (512 - (data.len() % 512)) % 512;
            tar.extend(std::iter::repeat_n(0u8, pad));
        }
        tar.extend(std::iter::repeat_n(0u8, 1024));
        let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(&tar).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn runtime_tar_gz_extracts_flat_dll_and_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!("cometa-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ok_gz = make_tar_gz(&[("avcodec.dll", b'0', b"MZfake")]);
        let files = extract_runtime_tar_gz(&ok_gz, &dir).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(std::fs::read(dir.join("avcodec.dll")).unwrap(), b"MZfake");

        // Rechaza traversal, subdirectorios, enlaces simbólicos y no-DLL.
        for bad in [
            make_tar_gz(&[("../evil.dll", b'0', b"x")]),
            make_tar_gz(&[("sub/a.dll", b'0', b"x")]),
            make_tar_gz(&[("a.dll", b'2', b"")]),
            make_tar_gz(&[("run.exe", b'0', b"x")]),
        ] {
            assert!(extract_runtime_tar_gz(&bad, &dir).is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
