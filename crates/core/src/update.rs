//! Actualizaciones desde las releases de GitHub.
//!
//! El actualizador de Windows sustituye solo cometa.exe. El ZIP completo se
//! instala por separado. La firma Ed25519 cubre el SHA-256, el nombre del archivo
//! y la versión. La primera línea sigue siendo legible por el cliente 1.0.3.

use ring::signature::{UnparsedPublicKey, ED25519};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const REPO: &str = "josete734/cometa";
pub const ASSET: &str = "cometa.exe";
const MAX_BYTES: u64 = 150 * 1024 * 1024;

/// Clave pública Ed25519 (32 bytes) de firma de releases oficiales de Cometa.
/// Fingerprint hex: `8fb57eec8bdb595ce136402c2b8de49e3bee1017499537502343783159235854`.
pub const RELEASE_PUBKEY: [u8; 32] = [
    0x8f, 0xb5, 0x7e, 0xec, 0x8b, 0xdb, 0x59, 0x5c, 0xe1, 0x36, 0x40, 0x2c, 0x2b, 0x8d, 0xe4, 0x9e,
    0x3b, 0xee, 0x10, 0x17, 0x49, 0x95, 0x37, 0x50, 0x23, 0x43, 0x78, 0x31, 0x59, 0x23, 0x58, 0x54,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    exe_url: String,
    sha_url: String,
    sig_url: String,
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

fn version_number(s: &str) -> Option<u64> {
    if (s.starts_with('0') && s.len() > 1) || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Solo versiones estables del servidor. Una etiqueta preliminar nunca es
/// candidata a actualización, ni siquiera si GitHub la marca como estable.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut it = s.strip_prefix('v').unwrap_or(s).split('.');
    let v = (
        version_number(it.next()?)?,
        version_number(it.next()?)?,
        version_number(it.next()?)?,
    );
    it.next().is_none().then_some(v)
}

/// Solo la versión instalada puede ser alpha.N, beta.N o rc.N. Una estable
/// de la misma base la reemplaza, pero una estable anterior no.
fn stable_update_available(latest: &str, current: &str) -> Option<bool> {
    let remote = parse_version(latest)?;
    let (base, preview) = if let Some((base, suffix)) = current.split_once('-') {
        let (channel, build) = suffix.split_once('.')?;
        if !matches!(channel, "alpha" | "beta" | "rc") {
            return None;
        }
        version_number(build)?;
        (base, true)
    } else {
        (current, false)
    };
    let installed = parse_version(base)?;
    Some(remote > installed || (preview && remote == installed))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    stable_update_available(latest, current) == Some(true)
}

fn checked_release(release: Release, current: &str) -> UpdateState {
    match stable_update_available(&release.version, current) {
        Some(true) => UpdateState::Available(release),
        Some(false) => UpdateState::UpToDate,
        None => UpdateState::Failed("versión instalada no reconocida".into()),
    }
}

/// The first notarized Mac ZIP was added after the 1.1.1 tag was cut.
/// Link to the exact release, including any subsequently published assets.
/// Older source-only installations still need their matching build guide.
pub fn mac_install_guide(state: &UpdateState) -> Option<String> {
    mac_install_guide_for(state, crate::VERSION)
}

fn mac_install_guide_for(state: &UpdateState, installed: &str) -> Option<String> {
    let version = match state {
        UpdateState::Available(r) if is_newer(&r.version, installed) => r.version.as_str(),
        _ => installed,
    };
    let (major, minor, patch) = parse_version(version)?;
    let tag = format!("v{major}.{minor}.{patch}");
    if (major, minor, patch) >= (1, 1, 1) {
        Some(format!("https://github.com/{REPO}/releases/tag/{tag}"))
    } else {
        Some(format!(
            "https://github.com/{REPO}/blob/{tag}/docs/macos.md"
        ))
    }
}

/// Respuesta de GET /repos/{REPO}/releases/latest. Nunca mezclar versiones.
pub fn parse_release(json: &serde_json::Value) -> Result<Release, String> {
    let tag = json["tag_name"].as_str().ok_or("release sin tag_name")?;
    if parse_version(tag).is_none()
        || !tag.starts_with('v')
        || json["draft"] != false
        || json["prerelease"] != false
    {
        return Err("la versión no es una publicación estable".into());
    }
    let assets = json["assets"].as_array().ok_or("release sin archivos")?;
    if assets.iter().any(|a| {
        a["name"]
            .as_str()
            .is_some_and(|s| s.starts_with("cometa-runtime."))
    }) {
        return Err("esta versión requiere instalar el ZIP completo".into());
    }
    let url_of = |name: &str| {
        let url = format!("https://github.com/{REPO}/releases/download/{tag}/{name}");
        let mut found = assets.iter().filter(|a| a["name"].as_str() == Some(name));
        if found
            .next()
            .and_then(|a| a["browser_download_url"].as_str())
            != Some(url.as_str())
            || found.next().is_some()
        {
            return Err(format!(
                "falta el enlace oficial único de {name} para {tag}"
            ));
        }
        Ok(url)
    };
    let exe_url = url_of(ASSET)?;
    let sha_url = url_of(&format!("{ASSET}.sha256"))?;
    let sig_url = url_of(&format!("{ASSET}.sha256.sig"))?;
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
        notes,
    })
}

/// "<64 hex>  cometa.exe" → hex en minúsculas.
pub fn parse_sha_line(text: &str) -> Option<String> {
    let hex = text.split_whitespace().next()?.to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

pub fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
    hex(Sha256::digest(bytes))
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

fn signed_checksum(
    key: &[u8; 32],
    version: &str,
    raw: &[u8],
    signature: &[u8],
) -> Result<String, String> {
    let sig = parse_sig_bytes(signature).ok_or("la firma Ed25519 tiene un formato no válido")?;
    verify_ed25519_with_key(key, raw, &sig)?;
    let text = std::str::from_utf8(raw).map_err(|_| "el fichero .sha256 no es válido")?;
    let sha = parse_sha_line(text).ok_or("el fichero .sha256 no es válido")?;
    if text != format!("{sha}  {ASSET}\n# cometa v{version}\n") {
        return Err("la firma no corresponde al archivo y versión solicitados".into());
    }
    Ok(sha)
}

fn verified_swap(exe: &Path, bytes: &[u8], sha: &str) -> Result<(), String> {
    if !bytes.starts_with(b"MZ") || sha256_hex(bytes) != sha {
        return Err("el exe descargado no coincide con su sha256 o no es un ejecutable".into());
    }
    swap_in(exe, bytes)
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

/// Nombre libre para la copia del exe actual. Un `.old` anterior se borra, pero
/// en Windows puede seguir bloqueado (antivirus, proceso vivo): entonces
/// `.old1`…`.old9`, para que no impida actualizar. Lo que no sea un archivo no se toca.
fn backup_path(
    exe: &Path,
    remove: &dyn Fn(&Path) -> std::io::Result<()>,
) -> Result<PathBuf, String> {
    for n in 0..=9 {
        let candidate = sibling(
            exe,
            &if n == 0 {
                ".old".into()
            } else {
                format!(".old{n}")
            },
        );
        match candidate.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Err(e) => return Err(format!("no pude comprobar {}: {e}", candidate.display())),
            Ok(meta) if !meta.is_file() => {
                return Err(format!("{} no es un archivo", candidate.display()))
            }
            Ok(_) if remove(&candidate).is_ok() => return Ok(candidate),
            Ok(_) => {}
        }
    }
    Err("todas las copias .old siguen bloqueadas".into())
}

/// Si el exe falta y hay copia, la devuelve a su sitio.
#[cfg(any(windows, test))]
fn restore_backup(exe: &Path, old: &Path) -> std::io::Result<()> {
    if exe.symlink_metadata().is_err() && old.symlink_metadata().is_ok_and(|m| m.is_file()) {
        rename_retry(old, exe)?;
    }
    Ok(())
}

/// Calls `replace` until it works, and never leaves a try (or the pause after
/// it) without `exe`: a half-done replace can leave only the `old` copy.
#[cfg(any(windows, test))]
fn replace_with_retry(
    exe: &Path,
    old: &Path,
    pause: std::time::Duration,
    mut replace: impl FnMut() -> std::io::Result<()>,
) -> bool {
    for _ in 0..16 {
        if replace().is_ok() {
            return true;
        }
        let _ = restore_backup(exe, old);
        std::thread::sleep(pause);
    }
    false
}

/// Sustituye el exe y deja el anterior en `old` en una sola llamada del
/// sistema. Si falla a medias, `replace_with_retry` devuelve el exe a su sitio.
#[cfg(windows)]
fn replace_file(exe: &Path, new: &Path, old: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
    let (exe, new, old) = (wide(exe), wide(new), wide(old));
    // SAFETY: the three paths are NUL-terminated UTF-16 that outlive the call;
    // the exclude and reserved arguments must be null.
    let ok = unsafe {
        ReplaceFileW(
            exe.as_ptr(),
            new.as_ptr(),
            old.as_ptr(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Deja `bytes` como el exe. Windows deja renombrar un exe en marcha, no
/// sobrescribirlo: el actual pasa a `.old` y se borra en el siguiente arranque.
fn swap_in(exe: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    if !exe.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("falta el ejecutable actual".into());
    }
    let old = backup_path(exe, &|p| std::fs::remove_file(p))?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".cometa-update-")
        .tempfile_in(exe.parent().ok_or("directorio no válido")?)
        .map_err(|e| format!("no pude crear el archivo temporal: {e}"))?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| format!("no pude escribir el exe nuevo: {e}"))?;
    let new = tmp.into_temp_path();
    #[cfg(windows)]
    {
        let pause = std::time::Duration::from_millis(200);
        if replace_with_retry(exe, &old, pause, || replace_file(exe, &new, &old)) {
            return Ok(());
        }
    }
    rename_retry(exe, &old).map_err(|e| format!("no pude apartar el exe actual: {e}"))?;
    if let Err(e) = rename_retry(&new, exe) {
        // Sin esto el acceso directo apuntaría a un exe que ya no existe.
        let back = match rename_retry(&old, exe) {
            Ok(()) => String::new(),
            Err(r) => format!(
                " (y al revertir: {r}; el original está en {})",
                old.display()
            ),
        };
        return Err(format!("no pude colocar el exe nuevo: {e}{back}"));
    }
    Ok(())
}

/// Borra el `.old` que deja una actualización (al arrancar ya no está en uso).
pub fn cleanup_old(exe: &Path) -> std::io::Result<()> {
    let old = sibling(exe, ".old");
    if !exe.symlink_metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    // Names `swap_in` falls back to when `.old` was locked: best effort.
    for n in 1..=9 {
        let alt = sibling(exe, &format!(".old{n}"));
        if alt.symlink_metadata().is_ok_and(|m| m.is_file()) {
            let _ = std::fs::remove_file(alt);
        }
    }
    // A previous Windows process can still hold an image handle just
    // after it releases the instance lock. Bound retries to 300 ms.
    for attempt in 0..=3 {
        let result = old.symlink_metadata().and_then(|meta| {
            if !meta.is_file() {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            std::fs::remove_file(&old)
        });
        match result {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e)
                if attempt < 3
                    && matches!(
                        e.kind(),
                        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy
                    ) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            other => return other,
        }
    }
    unreachable!()
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("cometa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| format!("cliente HTTP: {e}"))
}

/// Large downloads need a per-read timeout, not a total cap: a slow link can
/// legitimately take longer than 180 s for ~150 MB.
fn download_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("cometa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(8))
        .read_timeout(std::time::Duration::from_secs(30))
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

async fn get_bytes_limit(
    c: &reqwest::Client,
    url: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let mut resp = c.get(url).send().await.map_err(|e| {
        if e.is_connect() || e.is_timeout() {
            "sin conexión con GitHub".to_string()
        } else {
            format!("GitHub no respondió: {}", e.without_url())
        }
    })?;
    if !resp.status().is_success() {
        return Err(http_error(resp.status().as_u16()));
    }
    if resp.content_length().is_some_and(|n| n > max_bytes) {
        return Err("la descarga es demasiado grande".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("descarga cortada: {}", e.without_url()))?
    {
        if chunk.len() as u64 > max_bytes - bytes.len() as u64 {
            return Err("la descarga es demasiado grande".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub async fn latest() -> Result<Release, String> {
    let c = client()?;
    // A captive portal or offline startup must not keep the metadata check
    // pending for the full installer download timeout.
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = tokio::time::timeout(
        std::time::Duration::from_secs(12),
        get_bytes_limit(&c, &url, 2 * 1024 * 1024),
    )
    .await
    .map_err(|_| "sin conexión con GitHub".to_owned())??;
    let json: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("respuesta no válida: {e}"))?;
    parse_release(&json)
}

async fn download(rel: &Release) -> Result<(Vec<u8>, String), String> {
    if !cfg!(windows) || !is_newer(&rel.version, env!("CARGO_PKG_VERSION")) {
        return Err("la instalación requiere una versión posterior para Windows".into());
    }
    let c = download_client()?;
    let sha = get_bytes_limit(&c, &rel.sha_url, 1024).await?;
    let sig = get_bytes_limit(&c, &rel.sig_url, 256).await?;
    let want = signed_checksum(&RELEASE_PUBKEY, &rel.version, &sha, &sig)?;
    let bytes = get_bytes_limit(&c, &rel.exe_url, MAX_BYTES).await?;
    Ok((bytes, want))
}

pub async fn install(rel: &Release, exe: &Path) -> Result<(), String> {
    let (bytes, want) = download(rel).await?;
    verified_swap(exe, &bytes, &want)
}

/// Estado compartido con la UI; el trabajo de red va en un hilo propio.
#[derive(Clone, Default)]
pub struct Updater {
    state: Arc<Mutex<UpdateState>>,
    // El hilo de descarga puede sobrevivir a la ventana. El cambio del exe
    // y su posible reversión deben terminar antes del cierre del proceso.
    closing: Arc<Mutex<bool>>,
}

impl Updater {
    /// Si la descarga sigue en curso, impide que empiece a reemplazar el exe.
    /// Si el reemplazo ya empezó, espera solo a la operación local.
    pub fn shutdown(&self) {
        *self.closing.lock().unwrap_or_else(|e| e.into_inner()) = true;
    }

    fn while_open(&self, replace: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let closing = self.closing.lock().unwrap_or_else(|e| e.into_inner());
        if *closing {
            return Err("actualización cancelada al cerrar Cometa".into());
        }
        replace()
    }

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
        crate::logbuf::info("update", "check_started");
        self.set(UpdateState::Checking);
        self.spawn("cometa-update-check", |me| {
            let res = runtime().and_then(|rt| rt.block_on(latest()));
            // Never let an inherited development override mask a real update.
            let current = crate::VERSION;
            #[cfg(debug_assertions)]
            let simulated = std::env::var("COMETA_FAKE_VERSION").ok();
            #[cfg(debug_assertions)]
            let current = simulated.as_deref().unwrap_or(current);
            let state = match res {
                Ok(r) => checked_release(r, current),
                Err(e) => UpdateState::Failed(e),
            };
            match &state {
                UpdateState::Available(rel) => crate::logbuf::info(
                    "update",
                    &format!("check_available version={}", rel.version),
                ),
                UpdateState::UpToDate => crate::logbuf::info("update", "check_up_to_date"),
                UpdateState::Failed(e) => {
                    crate::logbuf::warn("update", &format!("check_failed err=\"{e}\""))
                }
                _ => {}
            }
            me.set(state);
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
        crate::logbuf::info(
            "update",
            &format!("install_started version={}", rel.version),
        );
        self.set(UpdateState::Installing(rel.version.clone()));
        self.spawn("cometa-update-install", move |me| {
            let res = runtime()
                .and_then(|rt| rt.block_on(download(&rel)))
                .and_then(|(bytes, want)| me.while_open(|| verified_swap(&exe, &bytes, &want)));
            match &res {
                Ok(()) => {
                    crate::logbuf::info("update", &format!("install_ok version={}", rel.version))
                }
                Err(e) => crate::logbuf::error("update", &format!("install_failed err=\"{e}\"")),
            }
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
    fn a_half_done_replace_puts_the_exe_back_before_retrying() {
        let dir = tempfile::tempdir().unwrap();
        let (exe, old) = (
            dir.path().join("cometa.exe"),
            dir.path().join("cometa.exe.old"),
        );
        std::fs::write(&exe, b"current").unwrap();
        let mut tries = 0;
        let done = replace_with_retry(&exe, &old, std::time::Duration::ZERO, || {
            tries += 1;
            // ERROR_UNABLE_TO_MOVE_REPLACEMENT_2: the exe already moved to `.old`.
            assert!(exe.is_file(), "try {tries} starts without cometa.exe");
            std::fs::rename(&exe, &old)?;
            Err(std::io::ErrorKind::PermissionDenied.into())
        });
        assert!(!done);
        assert_eq!(std::fs::read(&exe).unwrap(), b"current");
    }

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

    fn tagged_release(version: &str) -> serde_json::Value {
        let tag = format!("v{version}");
        let assets = [ASSET, "cometa.exe.sha256.sig", "cometa.exe.sha256"].map(|name| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{name}"),
            })
        });
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false, "assets": assets,
        })
    }

    fn release_json(exe_url: &str) -> serde_json::Value {
        let mut r = tagged_release("0.5.0");
        r["assets"][0]["browser_download_url"] = exe_url.into();
        r
    }

    #[test]
    fn preview_installs_only_advance_to_the_same_or_a_later_stable_base() {
        let target = parse_release(&tagged_release("1.1.0")).unwrap();
        assert!(is_newer(&target.version, "1.0.4"));
        assert!(!is_newer(&target.version, "1.1.0"));
        for suffix in ["alpha.1", "alpha.2", "beta.1", "rc.10"] {
            let local = format!("1.1.0-{suffix}");
            assert_eq!(stable_update_available("1.0.4", &local), Some(false));
            assert!(is_newer("1.1.1", &local));
            assert_eq!(
                checked_release(target.clone(), &local),
                UpdateState::Available(target.clone())
            );
            assert!(!is_newer(&local, "1.0.4"));
            assert!(parse_release(&tagged_release(&local)).is_err());
        }
    }

    #[test]
    fn invalid_installed_versions_never_report_up_to_date_or_allow_install() {
        let target = parse_release(&tagged_release("0.5.0")).unwrap();
        for bad in [
            "",
            "unknown",
            "0.1.0-alpha",
            "0.1.0-beta.",
            "0.1.0-rc.01",
            "0.1.0-nightly.1",
            "0.1.0-rc.2.extra",
            "0.1.0-rc.-1",
            "0.1.0-rc.18446744073709551616",
        ] {
            assert!(!is_newer(&target.version, bad), "{bad}");
            assert!(
                matches!(checked_release(target.clone(), bad), UpdateState::Failed(_)),
                "{bad}"
            );
        }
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
    fn closing_during_download_prevents_a_late_replacement() {
        let updater = Updater::default();
        let worker = updater.clone();
        updater.shutdown();
        assert!(worker
            .while_open(|| panic!("replacement after shutdown"))
            .is_err());
    }

    #[test]
    fn closing_during_replacement_waits_for_rollback() {
        use std::{fs, sync::mpsc, thread};
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(ASSET);
        fs::write(&exe, b"old").unwrap();
        let updater = Updater::default();
        let worker = updater.clone();
        let (moved, wait) = mpsc::channel();
        let (resume, locked) = mpsc::channel();
        thread::scope(|s| {
            let path = exe.clone();
            let task = s.spawn(move || {
                worker.while_open(|| {
                    let old = sibling(&path, ".old");
                    fs::rename(&path, &old).unwrap();
                    moved.send(()).unwrap();
                    locked.recv().unwrap();
                    fs::rename(&old, &path).unwrap();
                    Err("rollback".into())
                })
            });
            wait.recv().unwrap();
            assert!(!exe.exists());
            assert!(updater.closing.try_lock().is_err());
            let exit = s.spawn(|| {
                updater.shutdown();
                assert_eq!(fs::read(&exe).unwrap(), b"old");
            });
            resume.send(()).unwrap();
            assert_eq!(task.join().unwrap().unwrap_err(), "rollback");
            exit.join().unwrap();
        });
    }

    #[test]
    fn cleanup_requires_a_replacement_and_preserves_non_files() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("cometa.exe");
        let old = sibling(&exe, ".old");
        std::fs::write(&old, b"original").unwrap();
        assert!(cleanup_old(&exe).is_err());
        assert_eq!(std::fs::read(&old).unwrap(), b"original");
        std::fs::write(&exe, b"replacement").unwrap();
        cleanup_old(&exe).unwrap();
        cleanup_old(&exe).unwrap();
        std::fs::create_dir(&old).unwrap();
        assert!(cleanup_old(&exe).is_err());
        assert!(old.is_dir());
    }

    #[test]
    fn a_locked_old_backup_does_not_block_the_next_update() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("cometa.exe");
        std::fs::write(&exe, b"v1").unwrap();
        let old = sibling(&exe, ".old");
        std::fs::write(&old, b"stale").unwrap();
        // Windows refuses to delete a file an antivirus or a live process holds.
        let locked = |p: &Path| {
            if p == old {
                Err(std::io::ErrorKind::PermissionDenied.into())
            } else {
                std::fs::remove_file(p)
            }
        };
        let backup = backup_path(&exe, &locked).unwrap();
        assert_eq!(backup, sibling(&exe, ".old1"));
        std::fs::write(&backup, b"locked too").unwrap();
        let backup = backup_path(&exe, &|p: &Path| {
            if p == old || p == sibling(&exe, ".old1") {
                Err(std::io::ErrorKind::PermissionDenied.into())
            } else {
                std::fs::remove_file(p)
            }
        })
        .unwrap();
        assert_eq!(backup, sibling(&exe, ".old2"));
        // An unlocked stale copy is simply replaced; a non-file is never touched.
        assert_eq!(
            backup_path(&exe, &|p: &Path| std::fs::remove_file(p)).unwrap(),
            old
        );
        std::fs::remove_file(sibling(&exe, ".old1")).unwrap();
        std::fs::create_dir(&old).unwrap();
        assert!(backup_path(&exe, &|p: &Path| std::fs::remove_file(p)).is_err());
        std::fs::remove_dir(&old).unwrap();
        // Start-up cleanup also clears the alternate names.
        std::fs::write(sibling(&exe, ".old3"), b"x").unwrap();
        cleanup_old(&exe).unwrap();
        assert!(!sibling(&exe, ".old3").exists());
    }

    #[test]
    fn an_interrupted_swap_puts_the_original_back() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("cometa.exe");
        let old = sibling(&exe, ".old");
        std::fs::write(&old, b"original").unwrap();
        restore_backup(&exe, &old).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"original");
        assert!(!old.exists());
        // With an exe in place the backup is never moved over it.
        std::fs::write(&old, b"other").unwrap();
        restore_backup(&exe, &old).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"original");
        assert!(old.exists());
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
        cleanup_old(&exe).unwrap();
        swap_in(&exe, b"otra").unwrap();
        assert_eq!(std::fs::read(dir.join("cometa.exe.old")).unwrap(), b"nuevo");
        cleanup_old(&exe).unwrap();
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

    #[test]
    fn only_a_complete_unambiguous_stable_release_is_offered() {
        let ok = "https://github.com/josete734/cometa/releases/download/v0.5.0/cometa.exe";
        for bad in ["vv0.5.0", "v01.5.0", "0.+5.0", "v0.5.0 ", "v0..0"] {
            assert!(parse_version(bad).is_none(), "{bad}");
        }
        for key in ["draft", "prerelease"] {
            let mut j = release_json(ok);
            j[key] = true.into();
            assert!(parse_release(&j).is_err());
        }
        for bad in [
            ok.replace("0.5.0", "0.4.0"),
            format!("{ok}.zip"),
            format!("{ok}?mirror"),
        ] {
            assert!(parse_release(&release_json(&bad)).is_err());
        }
        let mut j = release_json(ok);
        let sig = j["assets"].as_array_mut().unwrap().remove(1);
        assert!(parse_release(&j).is_err());
        j["assets"]
            .as_array_mut()
            .unwrap()
            .extend([sig.clone(), sig]);
        assert!(parse_release(&j).is_err());
        let mut j = release_json(ok);
        j["assets"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name":"cometa-runtime.tar.gz"}));
        assert!(parse_release(&j).is_err());
    }

    #[test]
    fn signed_update_binds_name_and_version_and_fails_before_writing() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pair = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
        let key = pair.public_key().as_ref().try_into().unwrap();
        let bytes = b"MZ-new";
        let want = sha256_hex(bytes);
        let message = format!("{want}  cometa.exe\n# cometa v1.0.4\n");
        let sign = |s: &str| pair.sign(s.as_bytes());
        let check = |s: &str| signed_checksum(&key, "1.0.4", s.as_bytes(), sign(s).as_ref());
        assert_eq!(check(&message).unwrap(), want);
        assert!(check(&message.replace("1.0.4", "1.0.3")).is_err());
        assert!(check(&message.replace("cometa.exe", "Cometa-Windows-x64.zip")).is_err());
        assert!(check(&format!("{want}  cometa.exe")).is_err());
        assert!(
            signed_checksum(&key, "1.0.4", message.as_bytes(), sign("wrong").as_ref()).is_err()
        );
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(ASSET);
        let new = sibling(&exe, ".new");
        std::fs::write(&exe, b"MZ-old").unwrap();
        std::fs::write(&new, b"other").unwrap();
        assert!(verified_swap(&exe, &bytes[..4], &want).is_err());
        assert!(!sibling(&exe, ".old").exists());
        std::fs::create_dir(sibling(&exe, ".old")).unwrap();
        assert!(verified_swap(&exe, bytes, &want).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ-old");
        std::fs::remove_dir(sibling(&exe, ".old")).unwrap();
        verified_swap(&exe, bytes, &want).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), bytes);
        assert_eq!(std::fs::read(&new).unwrap(), b"other");
        assert_eq!(std::fs::read(sibling(&exe, ".old")).unwrap(), b"MZ-old");
    }

    #[test]
    #[ignore = "requires COMETA_UPDATE_PROBE pointing to a signed Windows build"]
    fn verify_release_and_rehearse_swap() {
        let dist = PathBuf::from(std::env::var_os("COMETA_UPDATE_PROBE").unwrap());
        let read = |file: &str| std::fs::read(dist.join(file)).unwrap();
        let raw = read("cometa.exe.sha256");
        let sig = read("cometa.exe.sha256.sig");
        let bytes = read(ASSET);
        let want = signed_checksum(&RELEASE_PUBKEY, env!("CARGO_PKG_VERSION"), &raw, &sig).unwrap();
        assert_eq!(
            Some(want.clone()),
            parse_sha_line(std::str::from_utf8(&raw).unwrap())
        );
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join(ASSET);
        std::fs::write(&exe, b"old").unwrap();
        assert!(verified_swap(&exe, &bytes[..bytes.len() - 1], &want).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        verified_swap(&exe, &bytes, &want).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), bytes);
        assert_eq!(std::fs::read(sibling(&exe, ".old")).unwrap(), b"old");
    }

    #[test]
    fn mac_instructions_follow_the_release_offered_in_settings() {
        let release = parse_release(&tagged_release("1.1.0")).unwrap();
        let guide = "https://github.com/josete734/cometa/blob/v1.1.0/docs/macos.md";
        for installed in ["1.0.4", "1.1.0-alpha.15", "1.1.0-beta.1", "1.1.0-rc.2"] {
            let state = checked_release(release.clone(), installed);
            assert_eq!(
                mac_install_guide_for(&state, installed).as_deref(),
                Some(guide)
            );
        }
        let older = parse_release(&tagged_release("1.0.4")).unwrap();
        let preview = "1.1.0-alpha.15";
        let state = checked_release(older.clone(), preview);
        assert_eq!(state, UpdateState::UpToDate);
        assert_eq!(mac_install_guide_for(&state, preview), None);
        // Even a stale offer must never point to a downgrade.
        let stale = UpdateState::Available(older);
        assert_eq!(mac_install_guide_for(&stale, preview), None);
        assert_eq!(
            mac_install_guide_for(&stale, "1.1.0").as_deref(),
            Some(guide)
        );
        assert_eq!(
            mac_install_guide_for(&UpdateState::Available(release), "unknown"),
            None
        );
    }

    #[test]
    fn mac_downloads_follow_the_matching_release_and_preserve_windows_updates() {
        let mut metadata = tagged_release("1.1.1");
        for asset in ["Cometa-macOS-arm64.zip", "Cometa-macOS-arm64.zip.sha256"] {
            metadata["assets"].as_array_mut().unwrap().push(serde_json::json!({
                "name": asset,
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/v1.1.1/{asset}")
            }));
        }
        let release = parse_release(&metadata).unwrap();
        assert_eq!(release, parse_release(&tagged_release("1.1.1")).unwrap());
        let page = "https://github.com/josete734/cometa/releases/tag/v1.1.1";
        for installed in ["1.0.4", "1.1.1-rc.2", "1.1.1"] {
            let state = checked_release(release.clone(), installed);
            assert_eq!(
                mac_install_guide_for(&state, installed).as_deref(),
                Some(page)
            );
        }
        // A stale offer must never point a newer installation back to 1.1.1.
        assert_eq!(
            mac_install_guide_for(&UpdateState::Available(release), "1.2.0").as_deref(),
            Some("https://github.com/josete734/cometa/releases/tag/v1.2.0")
        );
    }

    #[test]
    fn mac_instructions_without_an_offer_require_an_installed_stable_tag() {
        for state in [
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::UpToDate,
            UpdateState::Failed("offline".into()),
            UpdateState::Installing("1.1.0".into()),
            UpdateState::Installed("1.1.0".into()),
        ] {
            assert_eq!(
                mac_install_guide_for(&state, "1.0.4").as_deref(),
                Some("https://github.com/josete734/cometa/blob/v1.0.4/docs/macos.md")
            );
            for installed in ["1.1.0-alpha.15", "1.1.0-beta.1", "1.1.0-rc.2", "unknown"] {
                assert_eq!(mac_install_guide_for(&state, installed), None);
            }
        }
    }

    /// Offline recovery drill. Only the EXE and the two signed checksum
    /// pairs are read from the previous release. Never run either executable.
    #[test]
    #[ignore = "requires COMETA_BASELINE_DIR and COMETA_BASELINE_VERSION for an older stable release"]
    fn verify_signed_baseline_and_rehearse_rollback() {
        let dist =
            PathBuf::from(std::env::var_os("COMETA_BASELINE_DIR").expect("COMETA_BASELINE_DIR"));
        let tag = std::env::var("COMETA_BASELINE_VERSION").expect("COMETA_BASELINE_VERSION");
        let base = parse_version(&tag).expect("expected a stable X.Y.Z or vX.Y.Z");
        let target = env!("CARGO_PKG_VERSION").split('-').next().unwrap();
        assert!(
            base < parse_version(target).unwrap(),
            "expected an older stable release"
        );
        let version = tag.strip_prefix('v').unwrap_or(&tag);
        let read = |name: &str, limit: u64| {
            let path = dist.join(name);
            let meta = path.symlink_metadata().unwrap();
            assert!(
                meta.is_file() && (1..=limit).contains(&meta.len()),
                "{name}"
            );
            std::fs::read(path).unwrap()
        };
        let raw = read("cometa.exe.sha256", 1024);
        let sig = read("cometa.exe.sha256.sig", 64);
        let want = signed_checksum(&RELEASE_PUBKEY, version, &raw, &sig).unwrap();
        assert!(signed_checksum(&RELEASE_PUBKEY, target, &raw, &sig).is_err());
        assert!(signed_checksum(&RELEASE_PUBKEY, version, &raw, &sig[..63]).is_err());

        // A genuine signature on the ZIP checksum must not authorize the EXE.
        let zip = read("Cometa-Windows-x64.zip.sha256", 1024);
        let zip_sig = read("Cometa-Windows-x64.zip.sha256.sig", 64);
        verify_ed25519_with_key(&RELEASE_PUBKEY, &zip, &parse_sig_bytes(&zip_sig).unwrap())
            .unwrap();
        assert!(signed_checksum(&RELEASE_PUBKEY, version, &zip, &zip_sig).is_err());

        let bytes = read(ASSET, MAX_BYTES);
        assert!(bytes.starts_with(b"MZ"));
        assert_eq!(sha256_hex(&bytes), want);
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join(ASSET);
        let old = sibling(&exe, ".old");
        std::fs::write(&exe, &bytes).unwrap();
        assert!(verified_swap(&exe, &bytes[..bytes.len() - 1], &want).is_err());
        assert!(!old.exists());
        assert_eq!(std::fs::read(&exe).unwrap(), bytes);

        // Exercise the file operations with two copies of the verified EXE.
        // This is not a version upgrade and never bypasses the download gate.
        verified_swap(&exe, &bytes, &want).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), bytes);
        assert_eq!(std::fs::read(&old).unwrap(), bytes);
        // Simulate a broken replacement, then restore the signed backup.
        std::fs::write(&exe, b"broken replacement").unwrap();
        rename_retry(&old, &exe).unwrap();
        assert!(!old.exists());
        assert_eq!(std::fs::read(&exe).unwrap(), bytes);
    }
}
