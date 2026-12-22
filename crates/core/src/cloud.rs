//! Cliente de Cometapp Cloud: flujo de dispositivo, cuenta local privada,
//! manifiesto remoto, subida por lotes/multipart y cabina en vivo.
//!
//! Solo habla con el `api_base` configurado (por defecto
//! `https://app.cometapp.org`; se permite http solo en loopback para desarrollo).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Las subidas directas se limitan a 20 MiB para no cargar archivos grandes en RAM.
pub const SINGLE_UPLOAD_LIMIT: u64 = 20 * 1024 * 1024;
/// Tamaño de cada parte multipart (R2 exige >= 5 MiB salvo la última).
pub const MULTIPART_PART_BYTES: usize = 20 * 1024 * 1024;
const ACCOUNT_FILE: &str = "cloud_account.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CloudAccount {
    pub api_base: String,
    pub token: String,
    pub email: String,
    pub name: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default)]
    pub interval: u64,
    #[serde(default)]
    pub expires_in: u64,
}

#[derive(Debug, Clone)]
pub enum DevicePoll {
    Pending,
    Approved(CloudAccount),
    Denied,
    Expired,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct RemoteFile {
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Quota {
    #[serde(default)]
    pub used: u64,
    #[serde(default)]
    pub limit: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct RemoteManifest {
    /// Only send deltas when the server explicitly supports merging.
    #[serde(default)]
    pub merge_files: bool,
    #[serde(default)]
    pub deleted: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub files: BTreeMap<String, RemoteFile>,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub quota: Quota,
}

pub enum SyncSource {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub struct SyncFile {
    /// Ruta lógica acordada con el Worker (`index.json`, `m/<id>.json`, `api/...`).
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub source: SyncSource,
}

#[derive(Debug, Clone, Default)]
pub struct SyncOutcome {
    pub uploaded: usize,
    pub skipped: usize,
    pub bytes_uploaded: u64,
    pub skipped_files: Vec<String>,
    pub quota: Quota,
}

pub fn normalize_base(raw: &str) -> Result<String, String> {
    let base = raw.trim().trim_end_matches('/').to_string();
    if base.is_empty() || base.len() > 200 {
        return Err("La dirección de Cometapp Cloud no es válida.".into());
    }
    if base.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("La dirección de Cometapp Cloud no es válida.".into());
    }
    let local = base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost");
    if !base.starts_with("https://") && !(cfg!(debug_assertions) && local) {
        return Err("Cometapp Cloud debe usar https://.".into());
    }
    Ok(base)
}

pub fn account_path() -> PathBuf {
    crate::cred::config_dir().join(ACCOUNT_FILE)
}

pub fn load_account() -> Option<CloudAccount> {
    let raw = crate::cred::read_private(&account_path())?;
    let mut account: CloudAccount = serde_json::from_str(&raw).ok()?;
    if account.token.trim().is_empty() {
        return None;
    }
    account.api_base = normalize_base(&account.api_base).ok()?;
    Some(account)
}

pub fn save_account(account: &CloudAccount) -> Result<(), String> {
    let api_base = normalize_base(&account.api_base)?;
    let stored = CloudAccount {
        api_base,
        ..account.clone()
    };
    let text = serde_json::to_string_pretty(&stored).map_err(|e| e.to_string())? + "\n";
    crate::cred::write_private(&account_path(), &text)
        .map_err(|e| format!("No se pudo guardar la cuenta: {e}"))
}

pub fn clear_account() {
    let _ = std::fs::remove_file(account_path());
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("cometa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| format!("cliente HTTP: {e}"))
}

fn block_on<F: std::future::Future>(future: F) -> Result<F::Output, String> {
    let rt = crate::runtime::io()?;
    Ok(rt.block_on(future))
}

const ACCOUNT_FULL: &str = "Tu espacio en la nube está lleno";
const CLOUD_FULL: &str = "El espacio gratuito de Cometapp está lleno";
const TOO_LARGE: &str = "El archivo es demasiado grande para la nube";

async fn response_error(response: reqwest::Response) -> String {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
        if let Some(code) = value.get("error").and_then(|v| v.as_str()) {
            return match code {
                "quota_exceeded" => ACCOUNT_FULL.into(),
                "global_quota_exceeded" => CLOUD_FULL.into(),
                "too_large" | "file_too_large" => TOO_LARGE.into(),
                "unauthorized" => "La sesión ha caducado · Vuelve a vincular la cuenta".into(),
                _ => format!("{code} (HTTP {})", status.as_u16()),
            };
        }
    }
    let snippet: String = text.chars().take(120).collect();
    if snippet.is_empty() {
        format!("HTTP {}", status.as_u16())
    } else {
        format!("HTTP {}: {snippet}", status.as_u16())
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

pub fn start_device(api_base: &str, device_name: &str) -> Result<DeviceStart, String> {
    let base = normalize_base(api_base)?;
    let c = client()?;
    let name = device_name.to_string();
    let result = block_on(async move {
        let response = c
            .post(format!("{base}/api/device/start"))
            .json(&serde_json::json!({ "name": name }))
            .send()
            .await
            .map_err(|_| "Sin conexión con Cometapp Cloud".to_string())?;
        if !response.status().is_success() {
            return Err(response_error(response).await);
        }
        response
            .json::<DeviceStart>()
            .await
            .map_err(|e| format!("Respuesta no válida: {e}"))
    })?;
    result
}

pub fn poll_device(api_base: &str, device_code: &str) -> Result<DevicePoll, String> {
    let base = normalize_base(api_base)?;
    let c = client()?;
    let code = device_code.to_string();
    let result = block_on(async move {
        let response = c
            .post(format!("{base}/api/device/poll"))
            .json(&serde_json::json!({ "device_code": code }))
            .send()
            .await
            .map_err(|_| "Sin conexión con Cometapp Cloud".to_string())?;
        if !response.status().is_success() {
            return Err(response_error(response).await);
        }
        let value = response
            .json::<serde_json::Value>()
            .await
            .map_err(|e| format!("Respuesta no válida: {e}"))?;
        match value.get("status").and_then(|v| v.as_str()).unwrap_or("") {
            "pending" => Ok(DevicePoll::Pending),
            "denied" => Ok(DevicePoll::Denied),
            "expired" => Ok(DevicePoll::Expired),
            "approved" => {
                let token = value
                    .get("token")
                    .and_then(|v| v.as_str())
                    .ok_or("La nube no devolvió el token del equipo")?
                    .to_string();
                let user = value.get("user");
                let email = user
                    .and_then(|u| u.get("email"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let name = user
                    .and_then(|u| u.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let device = value
                    .get("device")
                    .and_then(|d| d.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Cometa")
                    .to_string();
                Ok(DevicePoll::Approved(CloudAccount {
                    api_base: base,
                    token,
                    email,
                    name,
                    device_name: device,
                }))
            }
            other => Err(format!("Estado de vinculación desconocido: {other}")),
        }
    })?;
    result
}

pub fn revoke_account(account: &CloudAccount) {
    let base = match normalize_base(&account.api_base) {
        Ok(b) => b,
        Err(_) => return,
    };
    let token = account.token.clone();
    let _ = block_on(async move {
        if let Ok(c) = client() {
            let _ = c
                .post(format!("{base}/api/device/revoke"))
                .header("Authorization", bearer(&token))
                .timeout(Duration::from_secs(10))
                .send()
                .await;
        }
    });
}

pub fn fetch_manifest(account: &CloudAccount) -> Result<RemoteManifest, String> {
    let base = normalize_base(&account.api_base)?;
    let token = account.token.clone();
    let c = client()?;
    block_on(async move {
        let response = c
            .get(format!("{base}/api/sync/manifest"))
            .header("Authorization", bearer(&token))
            .send()
            .await
            .map_err(|_| "Sin conexión con Cometapp Cloud".to_string())?;
        if !response.status().is_success() {
            return Err(response_error(response).await);
        }
        response
            .json::<RemoteManifest>()
            .await
            .map_err(|e| format!("Manifiesto remoto no válido: {e}"))
    })?
}

/// Drop the HTTP future when the user stops a transfer, even during a long
/// body upload. An already committed remote write is reconciled on the next sync.
async fn upload_request(
    stop: &std::sync::atomic::AtomicBool,
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    let cancelled = async {
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        biased;
        ()=cancelled=>Err("Sincronización cancelada".into()),
        result=request.send()=>result.map_err(|_|"Sin conexión con Cometapp Cloud".to_owned()),
    }
}

async fn put_bytes(
    stop: &std::sync::atomic::AtomicBool,
    c: &reqwest::Client,
    base: &str,
    token: &str,
    path: &str,
    bytes: Vec<u8>,
    sha256: &str,
) -> Result<(), String> {
    let url = format!("{base}/api/sync/file?path={}", url_encode(path));
    let response = upload_request(
        stop,
        c.put(url)
            .header("Authorization", bearer(token))
            .header("X-Cometa-Sha256", sha256)
            .header("Content-Type", "application/octet-stream")
            .header("Content-Length", bytes.len())
            .body(bytes)
            .timeout(Duration::from_secs(180)),
    )
    .await?;
    if !response.status().is_success() {
        return Err(response_error(response).await);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn upload_multipart(
    stop: &std::sync::atomic::AtomicBool,
    c: &reqwest::Client,
    base: &str,
    token: &str,
    path: &str,
    file: &Path,
    size: u64,
    sha256: &str,
) -> Result<(), String> {
    let start = upload_request(
        stop,
        c.post(format!("{base}/api/sync/multipart/start"))
            .header("Authorization", bearer(token))
            .json(&serde_json::json!({ "path": path, "size": size })),
    )
    .await?;
    if !start.status().is_success() {
        return Err(response_error(start).await);
    }
    let start_json: serde_json::Value = start
        .json()
        .await
        .map_err(|e| format!("Respuesta no válida: {e}"))?;
    let upload_id = start_json
        .get("uploadId")
        .and_then(|v| v.as_str())
        .ok_or("La nube no devolvió uploadId")?
        .to_string();
    let mut parts: Vec<serde_json::Value> = Vec::new();
    let mut fh = match std::fs::File::open(file) {
        Ok(f) => f,
        Err(e) => return Err(format!("No se pudo abrir {}: {e}", file.display())),
    };
    let mut part_number = 1u32;
    loop {
        let mut buf = vec![0u8; MULTIPART_PART_BYTES];
        let mut filled = 0usize;
        while filled < buf.len() {
            match fh.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("No se pudo leer {}: {e}", file.display())),
            }
        }
        if filled == 0 {
            break;
        }
        buf.truncate(filled);
        let url = format!(
            "{base}/api/sync/multipart/part?path={}&uploadId={}&partNumber={}",
            url_encode(path),
            url_encode(&upload_id),
            part_number
        );
        let mut uploaded = None;
        let mut last_error = String::new();
        for attempt in 0..3 {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let response = upload_request(
                stop,
                c.put(&url)
                    .header("Authorization", bearer(token))
                    .header("Content-Length", buf.len())
                    .body(buf.clone())
                    .timeout(Duration::from_secs(300)),
            )
            .await;
            match response {
                Ok(r) if r.status().is_success() => {
                    let value: serde_json::Value = r
                        .json()
                        .await
                        .map_err(|e| format!("Parte no válida: {e}"))?;
                    uploaded = Some(value);
                    break;
                }
                Ok(r) => {
                    let refused = r.status().is_client_error();
                    last_error = response_error(r).await;
                    if refused {
                        break;
                    }
                }
                Err(error) => {
                    last_error = error;
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                }
            }
            if attempt < 2 {
                std::thread::sleep(Duration::from_millis(500 * (attempt + 1) as u64));
            }
        }
        let Some(value) = uploaded else {
            let _ = c
                .post(format!("{base}/api/sync/multipart/abort"))
                .header("Authorization", bearer(token))
                .json(&serde_json::json!({ "path": path, "uploadId": upload_id }))
                .send()
                .await;
            return Err(if last_error.is_empty() {
                "No se pudo subir una parte del archivo".into()
            } else {
                last_error
            });
        };
        parts.push(serde_json::json!({
            "partNumber": value.get("partNumber").and_then(|v| v.as_u64()).unwrap_or(part_number as u64),
            "etag": value.get("etag").and_then(|v| v.as_str()).unwrap_or(""),
        }));
        part_number += 1;
        if filled < MULTIPART_PART_BYTES {
            break;
        }
    }
    if stop.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = c
            .post(format!("{base}/api/sync/multipart/abort"))
            .header("Authorization", bearer(token))
            .json(&serde_json::json!({"path":path,"uploadId":upload_id}))
            .send()
            .await;
        return Err("Sincronización cancelada".into());
    }
    let complete = upload_request(
        stop,
        c.post(format!("{base}/api/sync/multipart/complete"))
            .header("Authorization", bearer(token))
            .json(&serde_json::json!({
                "path": path, "uploadId": upload_id, "size": size, "sha256": sha256, "parts": parts
            }))
            .timeout(Duration::from_secs(180)),
    )
    .await?;
    if !complete.status().is_success() {
        return Err(response_error(complete).await);
    }
    Ok(())
}

fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Sube los archivos nuevos o cambiados, respeta la cuota y fusiona el manifiesto remoto.
pub fn sync_files(
    account: &CloudAccount,
    manifest: &mut RemoteManifest,
    files: Vec<SyncFile>,
    progress: &dyn Fn(String),
) -> Result<SyncOutcome, String> {
    sync_cancellable(
        account,
        manifest,
        files,
        progress,
        &std::sync::atomic::AtomicBool::new(false),
    )
}

pub fn sync_cancellable(
    account: &CloudAccount,
    manifest: &mut RemoteManifest,
    files: Vec<SyncFile>,
    progress: &dyn Fn(String),
    stop: &std::sync::atomic::AtomicBool,
) -> Result<SyncOutcome, String> {
    let check = || {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            Err("Sincronización cancelada".to_owned())
        } else {
            Ok(())
        }
    };
    check()?;
    let base = normalize_base(&account.api_base)?;
    let token = account.token.clone();
    let c = client()?;
    let mut outcome = SyncOutcome {
        quota: manifest.quota.clone(),
        ..Default::default()
    };
    let mut changes = BTreeMap::new();
    let mut unsaved_bytes = 0u64;
    let total = files.len();
    // Whatever fails, the files already stored must reach the manifest below.
    let failure = (|| -> Result<(), String> {
        for (index, file) in files.into_iter().enumerate() {
            check()?;
            let mission = file
                .path
                .strip_prefix("m/")
                .and_then(|id| id.strip_suffix(".json"))
                .or_else(|| {
                    file.path
                        .strip_prefix("api/file/")?
                        .split_once('/')
                        .map(|(id, _)| id)
                });
            let media = file
                .path
                .strip_prefix("api/media/photo/")
                .map(|name| format!("photo:{name}"))
                .or_else(|| {
                    file.path
                        .strip_prefix("api/media/sighting/")
                        .map(|name| format!("sighting:{}", name.trim_end_matches("/mini")))
                })
                .or_else(|| {
                    mission
                        .filter(|_| {
                            file.path.ends_with("/video-clean") || file.path.ends_with("/video-hud")
                        })
                        .map(|id| format!("video:{id}"))
                });
            if mission.is_some_and(|id| manifest.deleted.contains(id))
                || media.is_some_and(|id| manifest.deleted.contains(&id))
            {
                outcome.skipped += 1;
                continue;
            }
            if let Some(remote) = manifest.files.get(&file.path) {
                if remote.sha256 == file.sha256 && remote.size == file.size {
                    outcome.skipped += 1;
                    continue;
                }
            }
            progress(format!("Subiendo {}/{} · {}", index + 1, total, file.path));
            let result = block_on(async {
                let source = match file.source {
                    SyncSource::Bytes(bytes) => {
                        put_bytes(stop, &c, &base, &token, &file.path, bytes, &file.sha256).await
                    }
                    SyncSource::File(path) => {
                        if file.size <= SINGLE_UPLOAD_LIMIT {
                            let bytes = std::fs::read(&path)
                                .map_err(|e| format!("No se pudo leer {}: {e}", path.display()))?;
                            put_bytes(stop, &c, &base, &token, &file.path, bytes, &file.sha256)
                                .await
                        } else {
                            upload_multipart(
                                stop,
                                &c,
                                &base,
                                &token,
                                &file.path,
                                &path,
                                file.size,
                                &file.sha256,
                            )
                            .await
                        }
                    }
                };
                source
            })?;
            match result {
                Ok(()) => {
                    changes.insert(
                        file.path,
                        RemoteFile {
                            sha256: file.sha256,
                            size: file.size,
                        },
                    );
                    outcome.uploaded += 1;
                    outcome.bytes_uploaded += file.size;
                    // Checkpoint: a dropped network or a closed app must not
                    // forget what is already stored. A failed one is retried.
                    unsaved_bytes += file.size;
                    if (changes.len() >= 10 || unsaved_bytes >= SINGLE_UPLOAD_LIMIT)
                        && push_manifest(&c, &base, &token, manifest, changes.clone(), &mut outcome)
                            .is_ok()
                    {
                        changes.clear();
                        unsaved_bytes = 0;
                    }
                }
                Err(e)
                    if [ACCOUNT_FULL, CLOUD_FULL, TOO_LARGE]
                        .iter()
                        .any(|full| e.contains(full)) =>
                {
                    outcome.skipped_files.push(format!("{} ({e})", file.path));
                }
                Err(e) => return Err(format!("{}: {e}", file.path)),
            }
        }
        Ok(())
    })()
    .and_then(|()| check())
    .err();
    if let Some(err) = failure {
        // Best effort, and not cancellable: a stopped sync still records its progress.
        if !changes.is_empty() {
            let _ = push_manifest(&c, &base, &token, manifest, changes, &mut outcome);
        }
        return Err(err);
    }
    push_manifest(&c, &base, &token, manifest, changes, &mut outcome)?;
    Ok(outcome)
}

fn push_manifest(
    c: &reqwest::Client,
    base: &str,
    token: &str,
    manifest: &mut RemoteManifest,
    changes: BTreeMap<String, RemoteFile>,
    outcome: &mut SyncOutcome,
) -> Result<(), String> {
    let stop = std::sync::atomic::AtomicBool::new(false);
    // Avoid replaying an old snapshot over edits another device made while
    // we were uploading. Legacy servers still require the complete catalog.
    let mut payload = if manifest.merge_files {
        BTreeMap::new()
    } else {
        manifest.files.clone()
    };
    payload.extend(changes);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let body = serde_json::json!({
        "version": 1,
        "updated_at": now,
        "files": &payload,
    });
    let response = block_on(upload_request(
        &stop,
        c.put(format!("{base}/api/sync/manifest"))
            .header("Authorization", bearer(token))
            .json(&body)
            .timeout(Duration::from_secs(60)),
    ))??;
    if !response.status().is_success() {
        let err = block_on(response_error(response))?;
        return Err(format!("No se pudo guardar el manifiesto: {err}"));
    }
    let value: serde_json::Value = block_on(async {
        response
            .json::<serde_json::Value>()
            .await
            .map_err(|e| e.to_string())
    })??;
    if let Some(used) = value
        .get("used")
        .and_then(|v| v.as_u64())
        .or_else(|| value.get("bytes").and_then(|v| v.as_u64()))
    {
        outcome.quota.used = used;
    }
    outcome.quota.limit = manifest.quota.limit;
    manifest.quota = outcome.quota.clone();
    manifest.updated_at = value
        .get("updated_at")
        .and_then(|v| v.as_u64())
        .unwrap_or(now);
    manifest.files.extend(payload);
    Ok(())
}

pub fn push_live(account: &CloudAccount, live: &serde_json::Value) -> Result<(), String> {
    let base = normalize_base(&account.api_base)?;
    let token = account.token.clone();
    let c = client()?;
    let payload = live.clone();
    block_on(async move {
        let response = c
            .post(format!("{base}/api/ingest/live"))
            .header("Authorization", bearer(&token))
            .json(&payload)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|_| "Sin conexión con Cometapp Cloud".to_string())?;
        if !response.status().is_success() {
            return Err(response_error(response).await);
        }
        Ok(())
    })?
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub fn sha256_file(path: &Path) -> Result<(String, u64), String> {
    file_digest(path, &std::sync::atomic::AtomicBool::new(false))
}

pub fn file_digest(
    path: &Path,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<(String, u64), String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut size = 0u64;
    loop {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Sincronización cancelada".into());
        }
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((format!("{:x}", hasher.finalize()), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_requires_https_except_local_debug() {
        assert_eq!(
            normalize_base("https://app.cometapp.org/").unwrap(),
            "https://app.cometapp.org"
        );
        assert!(normalize_base("http://example.com").is_err());
        assert!(normalize_base("https://exa mple.com").is_err());
        assert!(normalize_base("").is_err());
        let local = normalize_base("http://127.0.0.1:8787/");
        if cfg!(debug_assertions) {
            assert_eq!(local.unwrap(), "http://127.0.0.1:8787");
        } else {
            assert!(local.is_err());
        }
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn cancelled_upload_never_starts_http() {
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        let invalid = client().unwrap().put("invalid request");
        let err = block_on(upload_request(&cancelled, invalid))
            .unwrap()
            .unwrap_err();
        assert_eq!(err, "Sincronización cancelada");
    }

    #[test]
    fn url_encode_escapes_reserved_bytes() {
        assert_eq!(url_encode("m/a b?x=1"), "m%2Fa%20b%3Fx%3D1");
    }

    /// Minimal HTTP server: records `(method, path)` and PUT bodies; the file
    /// PUT for `fail_path` answers 500 while `fail` is set.
    struct Mock {
        base: String,
        log: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
        fail: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    fn mock_server(fail_path: &'static str) -> Mock {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::sync::{atomic::AtomicBool, Arc, Mutex};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(AtomicBool::new(true));
        let (l, f) = (log.clone(), fail.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (l, f) = (l.clone(), f.clone());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut out = stream;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let mut it = line.split_whitespace();
                        let (method, target) = (
                            it.next().unwrap_or("").to_string(),
                            it.next().unwrap_or("").to_string(),
                        );
                        let mut len = 0usize;
                        loop {
                            let mut h = String::new();
                            reader.read_line(&mut h).unwrap();
                            if h.trim().is_empty() {
                                break;
                            }
                            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                len = v.trim().parse().unwrap();
                            }
                        }
                        let mut body = vec![0u8; len];
                        reader.read_exact(&mut body).unwrap();
                        l.lock().unwrap().push((
                            method,
                            target.clone(),
                            String::from_utf8_lossy(&body).into_owned(),
                        ));
                        let (status, reply) = if target.contains(fail_path)
                            && f.load(std::sync::atomic::Ordering::Relaxed)
                        {
                            ("500 Internal Server Error", "{\"error\":\"boom\"}")
                        } else {
                            ("200 OK", "{\"ok\":true,\"used\":1}")
                        };
                        let _ = write!(out, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{reply}", reply.len());
                    }
                });
            }
        });
        Mock { base, log, fail }
    }

    fn five_files() -> Vec<SyncFile> {
        (1..=5)
            .map(|n| {
                let bytes = format!("file {n}").into_bytes();
                SyncFile {
                    path: format!("m/f{n}.json"),
                    sha256: sha256_bytes(&bytes),
                    size: bytes.len() as u64,
                    source: SyncSource::Bytes(bytes),
                }
            })
            .collect()
    }

    #[test]
    fn long_sync_records_progress_before_it_ends() {
        let mock = mock_server("never");
        let account = CloudAccount {
            api_base: mock.base.clone(),
            token: "t".into(),
            ..Default::default()
        };
        let mut manifest = RemoteManifest {
            merge_files: true,
            ..Default::default()
        };
        let files = (1..=12)
            .map(|n| {
                let bytes = format!("file {n}").into_bytes();
                SyncFile {
                    path: format!("m/g{n}.json"),
                    sha256: sha256_bytes(&bytes),
                    size: bytes.len() as u64,
                    source: SyncSource::Bytes(bytes),
                }
            })
            .collect();
        sync_files(&account, &mut manifest, files, &|_| {}).unwrap();
        let log = mock.log.lock().unwrap();
        let at = |needle: &str| log.iter().position(|r| r.1.contains(needle)).unwrap();
        // A network drop or a closed app after this point keeps the first ten.
        assert!(at("/api/sync/manifest") < at("g11.json"));
        assert_eq!(manifest.files.len(), 12);
    }

    #[test]
    fn interrupted_sync_records_what_was_uploaded() {
        let mock = mock_server("f5.json");
        let account = CloudAccount {
            api_base: mock.base.clone(),
            token: "t".into(),
            ..Default::default()
        };
        let mut manifest = RemoteManifest {
            merge_files: true,
            ..Default::default()
        };
        let err = sync_files(&account, &mut manifest, five_files(), &|_| {}).unwrap_err();
        assert!(err.contains("f5.json"), "{err}");
        let puts = |log: &Vec<(String, String, String)>| {
            log.iter()
                .filter(|r| r.1.contains("/api/sync/file"))
                .count()
        };
        let sent = mock
            .log
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.1.contains("/api/sync/manifest"))
            .cloned()
            .expect("delta manifest sent on failure");
        let sent: serde_json::Value = serde_json::from_str(&sent.2).unwrap();
        assert_eq!(sent["files"].as_object().unwrap().len(), 4);
        assert_eq!(manifest.files.len(), 4);
        // Second attempt: the 4 stored files are skipped and only the fifth goes up.
        mock.fail.store(false, std::sync::atomic::Ordering::Relaxed);
        let before = puts(&mock.log.lock().unwrap());
        let out = sync_files(&account, &mut manifest, five_files(), &|_| {}).unwrap();
        assert_eq!((out.uploaded, out.skipped), (1, 4));
        assert_eq!(puts(&mock.log.lock().unwrap()) - before, 1);
    }
}
