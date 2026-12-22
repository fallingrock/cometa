//! Panel persistente en Cometapp Cloud: vinculación por código de dispositivo,
//! exportación de vuelos a JSON/R2 y cabina en vivo opcional.

use super::data;
use super::LiveView;
use crate::app::CometaApp;
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::cloud::{
    self, CloudAccount, DevicePoll, DeviceStart, Quota, SyncFile, SyncOutcome, SyncSource,
};
use cometa_core::settings::Settings;
use cometa_core::sync::lock;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

struct LoginJob {
    handle: JoinHandle<Result<CloudAccount, String>>,
    start: Arc<Mutex<Option<DeviceStart>>>,
    stop: Arc<AtomicBool>,
    gate: Arc<Mutex<()>>,
}

struct SyncJob {
    stop: Arc<AtomicBool>,
    automatic: bool,
    options: SyncOptions,
    handle: JoinHandle<Result<(SyncOutcome, u64), String>>,
}

pub struct CloudPanel {
    account: Option<CloudAccount>,
    quota: Quota,
    status: Arc<Mutex<String>>,
    error: String,
    login: Option<LoginJob>,
    sync: Option<SyncJob>,
    last_sync: Option<Instant>,
    probe: Option<JoinHandle<u64>>,
    retry_at: Option<Instant>,
    retries: u32,
    paused: bool,
    unlink_frame: Option<u64>,
    skipped: usize,
    hashes: Arc<Mutex<HashCache>>,
    auto_stamp: Option<u64>,
    auto_pending_since: Option<Instant>,
    last_auto_check: Option<Instant>,
    last_live: Option<Instant>,
    live_in_flight: Arc<AtomicBool>,
}

impl Default for CloudPanel {
    fn default() -> Self {
        Self {
            account: cloud::load_account(),
            quota: Quota::default(),
            status: Arc::new(Mutex::new(String::new())),
            error: String::new(),
            login: None,
            sync: None,
            last_sync: None,
            auto_stamp: None,
            probe: None,
            retry_at: None,
            retries: 0,
            paused: false,
            unlink_frame: None,
            skipped: 0,
            hashes: Default::default(),
            auto_pending_since: None,
            last_auto_check: None,
            last_live: None,
            live_in_flight: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SyncOptions {
    videos: bool,
    photos: bool,
    sightings: bool,
}

fn insert_file(
    files: &mut BTreeMap<String, SyncFile>,
    path: String,
    source: SyncSource,
    sha256: String,
    size: u64,
) {
    files.insert(
        path.clone(),
        SyncFile {
            path,
            sha256,
            size,
            source,
        },
    );
}

type HashCache = BTreeMap<PathBuf, (SystemTime, u64, String)>;

fn add_local(
    cache: &Mutex<HashCache>,
    stop: &AtomicBool,
    files: &mut BTreeMap<String, SyncFile>,
    path: String,
    local: PathBuf,
) {
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let Ok(meta) = local.metadata() else { return };
    let size = meta.len();
    let modified = meta.modified().ok();
    let known = lock(cache)
        .get(&local)
        .filter(|(at, len, _)| Some(*at) == modified && *len == size)
        .map(|(_, _, sha)| sha.clone());
    let sha256 = if let Some(sha) = known {
        sha
    } else {
        let Ok((sha, n)) = cloud::file_digest(&local, stop) else {
            return;
        };
        if size != n || local.metadata().and_then(|m| m.modified()).ok() != modified {
            return;
        }
        if let Some(at) = modified {
            let mut hashes = lock(cache);
            if hashes.len() >= 20000 {
                hashes.clear();
            }
            hashes.insert(local.clone(), (at, size, sha.clone()));
        }
        sha
    };
    insert_file(files, path, SyncSource::File(local), sha256, size);
}

fn add_bytes(files: &mut BTreeMap<String, SyncFile>, path: String, value: &serde_json::Value) {
    let Ok(bytes) = serde_json::to_vec(value) else {
        return;
    };
    let sha256 = cloud::sha256_bytes(&bytes);
    let size = bytes.len() as u64;
    insert_file(files, path, SyncSource::Bytes(bytes), sha256, size);
}

/// Construye todos los archivos lógicos que consume el Worker (índice, detalles,
/// catálogo de medios y ficheros descargables) a partir de la carpeta de vuelos.
fn build_sync_files(
    root: &Path,
    opts: &SyncOptions,
    cache: &Mutex<HashCache>,
    stop: &AtomicBool,
) -> Result<Vec<SyncFile>, String> {
    let mut missions = data::list(root).to_vec();
    for m in &mut missions {
        if stop.load(Ordering::Relaxed) {
            return Err("Sincronización cancelada".into());
        }
        m.attach(root);
    }
    let mut summaries = Vec::with_capacity(missions.len());
    let mut recent: Vec<serde_json::Value> = Vec::new();
    for m in &missions {
        if stop.load(Ordering::Relaxed) {
            return Err("Sincronización cancelada".into());
        }
        let mut summary = data::summary(m, root);
        if !opts.videos {
            let count = data::files(m, root)
                .iter()
                .filter(|file| {
                    !matches!(
                        file.get("kind").and_then(serde_json::Value::as_str),
                        Some("video-clean" | "video-hud")
                    )
                })
                .count();
            summary["files"] = json!(count);
        }
        summaries.push(summary);
        if recent.len() < 6 {
            let first = m.first();
            let review = crate::player::Review::new(m);
            for event in review.events().iter().take(2) {
                if recent.len() >= 6 {
                    break;
                }
                recent.push(json!({
                    "mission_id": m.id,
                    "mission": m.title(),
                    "date": crate::mission::display(first),
                    "label": event.kind.label(),
                    "start_s": event.start_s,
                }));
            }
        }
    }
    let index = json!({
        "missions": summaries,
        "recent_incidents": recent,
    });
    let mut media = data::media(root);
    if let Some(items) = media.get_mut("items").and_then(|v| v.as_array_mut()) {
        items.retain(
            |item| match item.get("kind").and_then(|v| v.as_str()).unwrap_or("") {
                "photo" => opts.photos,
                "sighting" => opts.sightings,
                "video" => opts.videos,
                _ => true,
            },
        );
        let mut counts = [0usize; 3];
        for item in items.iter() {
            match item.get("kind").and_then(|v| v.as_str()) {
                Some("video") => counts[0] += 1,
                Some("photo") => counts[1] += 1,
                Some("sighting") => counts[2] += 1,
                _ => {}
            }
        }
        let total = items.len();
        if let Some(obj) = media.as_object_mut() {
            obj.insert(
                "counts".into(),
                json!({"video": counts[0], "photo": counts[1], "sighting": counts[2]}),
            );
            obj.insert("total".into(), json!(total));
        }
    }
    let mut files: BTreeMap<String, SyncFile> = BTreeMap::new();
    add_bytes(&mut files, "index.json".into(), &index);
    add_bytes(&mut files, "media.json".into(), &media);
    for (i, m) in missions.iter_mut().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err("Sincronización cancelada".into());
        }
        let mut detail = data::attached_detail(m, root, index["missions"][i].clone());
        if !opts.videos {
            strip_video_fields(&mut detail);
        }
        add_bytes(&mut files, format!("m/{}.json", m.id), &detail);
        for kind in ["json", "csv", "pdf", "geojson", "video-clean", "video-hud"] {
            if kind.starts_with("video-") && !opts.videos {
                continue;
            }
            if let Some(link) = data::resolve_file(root, m, kind) {
                add_local(
                    cache,
                    stop,
                    &mut files,
                    format!("api/file/{}/{}", m.id, kind),
                    link.path,
                );
            }
        }
    }
    if let Some(items) = media.get("items").and_then(|v| v.as_array()) {
        for item in items {
            if stop.load(Ordering::Relaxed) {
                return Err("Sincronización cancelada".into());
            }
            let kind = item.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            match kind {
                "photo" if opts.photos => {
                    if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                        add_local(
                            cache,
                            stop,
                            &mut files,
                            format!("api/media/photo/{name}"),
                            root.join(name),
                        );
                    }
                }
                "sighting" if opts.sightings => {
                    let (Some(session), Some(stem)) = (
                        item.get("session").and_then(|v| v.as_str()),
                        item.get("name").and_then(|v| v.as_str()),
                    ) else {
                        continue;
                    };
                    let folder = root.join("avistamientos").join(session);
                    add_local(
                        cache,
                        stop,
                        &mut files,
                        format!("api/media/sighting/{session}/{stem}"),
                        folder.join(format!("{stem}.png")),
                    );
                    if item
                        .get("has_mini")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                    {
                        add_local(
                            cache,
                            stop,
                            &mut files,
                            format!("api/media/sighting/{session}/{stem}/mini"),
                            folder.join(format!("{stem}-mini.png")),
                        );
                    }
                }
                _ => {}
            }
        }
    }
    Ok(files.into_values().collect())
}

fn stamp_tree(dir: &Path, depth: u8, stamp: &mut u64) {
    use std::hash::{Hash, Hasher};
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_symlink() {
            continue;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        entry.path().hash(&mut h);
        meta.len().hash(&mut h);
        meta.modified().ok().hash(&mut h);
        *stamp ^= h.finish();
        if depth > 0 && meta.is_dir() {
            stamp_tree(&entry.path(), depth - 1, stamp);
        }
    }
}

fn strip_video_fields(detail: &mut serde_json::Value) {
    if let Some(obj) = detail.as_object_mut() {
        obj.insert("videos".into(), json!([]));
        if let Some(list) = obj.get_mut("files_data").and_then(|v| v.as_array_mut()) {
            list.retain(|f| {
                !matches!(
                    f.get("kind").and_then(|v| v.as_str()),
                    Some("video-clean" | "video-hud")
                )
            });
        }
    }
}

fn flights_stamp(root: &Path, opts: SyncOptions) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    opts.hash(&mut h);
    root.hash(&mut h);
    let mut stamp = h.finish();
    stamp_tree(root, 2, &mut stamp);
    stamp
}

impl From<&Settings> for SyncOptions {
    fn from(s: &Settings) -> Self {
        Self {
            videos: s.cloud_include_videos,
            photos: s.cloud_include_photos,
            sightings: s.cloud_include_sightings,
        }
    }
}

impl Drop for CloudPanel {
    fn drop(&mut self) {
        if let Some(job) = &self.sync {
            job.stop.store(true, Ordering::Relaxed);
        }
        if let Some(job) = &self.login {
            job.stop.store(true, Ordering::Relaxed);
        }
    }
}

fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("Cometa · {}", s.trim()))
        .unwrap_or_else(|| "Cometa escritorio".into())
}

impl CloudPanel {
    pub fn account(&self) -> Option<&CloudAccount> {
        self.account.as_ref()
    }
    pub fn quota(&self) -> &Quota {
        &self.quota
    }
    pub fn status(&self) -> String {
        lock(&self.status).clone()
    }
    pub fn error(&self) -> Option<&str> {
        (!self.error.is_empty()).then_some(self.error.as_str())
    }
    pub fn login_active(&self) -> bool {
        self.login.is_some()
    }
    pub fn login_info(&self) -> Option<DeviceStart> {
        self.login.as_ref().and_then(|job| lock(&job.start).clone())
    }
    pub fn sync_active(&self) -> bool {
        self.sync.is_some()
    }
    pub fn last_sync_text(&self) -> String {
        match self.last_sync {
            Some(at) => {
                let secs = at.elapsed().as_secs();
                if secs < 60 {
                    format!("hace {secs} s")
                } else if secs < 3600 {
                    format!("hace {} min", secs / 60)
                } else {
                    format!("hace {} h", secs / 3600)
                }
            }
            None => "nunca".into(),
        }
    }

    pub fn start_login(&mut self, api_base: &str) {
        if self.login.is_some() {
            return;
        }
        self.error.clear();
        lock(&self.status).clear();
        let base = api_base.to_string();
        let start_slot: Arc<Mutex<Option<DeviceStart>>> = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(Mutex::new(()));
        let slot = start_slot.clone();
        let stop_flag = stop.clone();
        let gate_thread = gate.clone();
        let handle = std::thread::Builder::new()
            .name("cometa-cloud-login".into())
            .spawn(move || {
                let device = device_name();
                let start = cloud::start_device(&base, &device)?;
                *lock(&slot) = Some(start.clone());
                let deadline =
                    Instant::now() + Duration::from_secs(start.expires_in.clamp(60, 900));
                let interval = Duration::from_secs(start.interval.clamp(2, 10));
                let mut last_poll = Instant::now() - interval;
                let mut network_failures = 0u32;
                while Instant::now() < deadline {
                    if stop_flag.load(Ordering::Relaxed) {
                        return Err("Vinculación cancelada".into());
                    }
                    if last_poll.elapsed() >= interval {
                        last_poll = Instant::now();
                        match cloud::poll_device(&base, &start.device_code) {
                            Ok(DevicePoll::Pending) => network_failures = 0,
                            Ok(DevicePoll::Approved(mut account)) => {
                                let _guard = lock(&gate_thread);
                                if stop_flag.load(Ordering::Relaxed) {
                                    return Err("Vinculación cancelada".into());
                                }
                                account.device_name = device.clone();
                                cloud::save_account(&account)?;
                                return Ok(account);
                            }
                            Ok(DevicePoll::Denied) => {
                                return Err("Autorización denegada en la web".into())
                            }
                            Ok(DevicePoll::Expired) => {
                                return Err("El código caducó; vuelve a intentarlo".into())
                            }
                            Err(e) => {
                                network_failures += 1;
                                if network_failures >= 5 {
                                    return Err(e);
                                }
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err("El código caducó; vuelve a intentarlo".into())
            })
            .map_err(|e| e.to_string());
        match handle {
            Ok(handle) => {
                self.login = Some(LoginJob {
                    handle,
                    start: start_slot,
                    stop,
                    gate,
                })
            }
            Err(e) => self.error = format!("No se pudo iniciar la vinculación: {e}"),
        }
    }

    pub fn cancel_login(&mut self) {
        if let Some(job) = self.login.take() {
            let _guard = lock(&job.gate);
            job.stop.store(true, Ordering::Relaxed);
            // Do not block the UI waiting on an in-flight HTTP request; the
            // thread observes `stop` and exits without saving an account.
        }
        lock(&self.status).clear();
    }

    fn cancel_sync(&mut self) {
        if let Some(job) = self.sync.take() {
            job.stop.store(true, Ordering::Relaxed);
        }
        self.status = Default::default();
        self.retries = 0;
        self.retry_at = None;
        self.auto_pending_since = None;
        self.auto_stamp = None;
        self.probe = None;
    }

    pub fn unlink(&mut self) {
        self.cancel_sync();
        self.skipped = 0;
        self.paused = false;
        self.unlink_frame = None;
        self.hashes = Default::default();
        self.cancel_login();
        if let Some(account) = self.account.take() {
            // Network revocation must never block the UI thread.
            let _ = std::thread::Builder::new()
                .name("cometa-cloud-revoke".into())
                .spawn(move || cloud::revoke_account(&account));
        }
        cloud::clear_account();
        self.quota = Quota::default();
        self.last_sync = None;
        self.auto_stamp = None;
        self.auto_pending_since = None;
        self.error.clear();
        lock(&self.status).clear();
    }

    fn sync_failed(&mut self, error: String) {
        lock(&self.status).clear();
        self.error = error;
        self.retries = (self.retries + 1).min(6);
        self.retry_at = Some(Instant::now() + Duration::from_secs(5 << self.retries));
    }

    pub fn start_sync(&mut self, settings: &Settings, quiet_auto: bool) {
        if !settings.cloud_sync_enabled || self.sync.is_some() || self.login.is_some() {
            return;
        }
        let Some(account) = self.account.clone() else {
            self.error = "Vincula primero tu cuenta de Cometapp Cloud.".into();
            return;
        };
        self.error.clear();
        lock(&self.status).clear();
        self.paused = false;
        self.unlink_frame = None;
        if !quiet_auto {
            self.retries = 0;
        }
        self.auto_pending_since = None;
        let opts = SyncOptions::from(settings);
        self.probe = None;
        self.retry_at = None;
        let status = self.status.clone();
        let hashes = self.hashes.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let handle = std::thread::Builder::new()
            .name("cometa-cloud-sync".into())
            .spawn(move || {
                *lock(&status) = "Preparando vuelos…".into();
                let root = cometa_core::cred::flights_dir();
                let stamp = flights_stamp(&root, opts);
                let local = build_sync_files(&root, &opts, &hashes, &cancelled)?;
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Sincronización cancelada".into());
                }
                *lock(&status) = "Consultando la nube…".into();
                let mut manifest = cloud::fetch_manifest(&account)?;
                let outcome = cloud::sync_cancellable(
                    &account,
                    &mut manifest,
                    local,
                    &|msg| {
                        *lock(&status) = msg;
                    },
                    &cancelled,
                )?;
                *lock(&status) = String::new();
                Ok((outcome, stamp))
            })
            .map_err(|e| e.to_string());
        match handle {
            Ok(handle) => {
                self.sync = Some(SyncJob {
                    handle,
                    stop,
                    automatic: quiet_auto,
                    options: opts,
                })
            }
            Err(e) => self.sync_failed(format!("No se pudo iniciar la sincronización: {e}")),
        }
    }

    pub fn live_due(&mut self, settings: &Settings) -> bool {
        if !settings.cloud_sync_enabled || self.account.is_none() {
            return false;
        }
        let now = Instant::now();
        if self
            .last_live
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
        {
            return false;
        }
        self.last_live = Some(now);
        true
    }

    pub fn publish_live(&mut self, settings: &Settings, view: &LiveView) {
        if !settings.cloud_sync_enabled {
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        if self.live_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        let Ok(payload) = serde_json::to_value(view) else {
            self.live_in_flight.store(false, Ordering::Release);
            return;
        };
        let flag = self.live_in_flight.clone();
        let spawned = std::thread::Builder::new()
            .name("cometa-cloud-live".into())
            .spawn(move || {
                let _ = cloud::push_live(&account, &payload);
                flag.store(false, Ordering::Release);
            });
        if spawned.is_err() {
            self.live_in_flight.store(false, Ordering::Release);
        }
    }

    /// Sondea trabajos en curso y lanza la sincronización automática si toca.
    /// Devuelve un aviso para la UI cuando termina una tarea.
    pub fn tick(&mut self, settings: &Settings, ctx: &egui::Context) -> Option<(String, bool)> {
        if self.sync.as_ref().is_some_and(|job| {
            !settings.cloud_sync_enabled
                || (job.automatic && !settings.cloud_auto_sync)
                || job.options != SyncOptions::from(settings)
        }) {
            self.cancel_sync();
        }
        let mut notice = None;
        if let Some(job) = &self.login {
            if job.handle.is_finished() {
                let job = self.login.take().unwrap();
                match job
                    .handle
                    .join()
                    .unwrap_or_else(|_| Err("Error interno".into()))
                {
                    Ok(account) => {
                        self.account = Some(account.clone());
                        self.quota = Quota::default();
                        self.last_sync = None;
                        self.auto_stamp = None;
                        self.retries = 0;
                        self.retry_at = None;
                        self.skipped = 0;
                        self.paused = false;
                        self.auto_pending_since = None;
                        self.last_auto_check = None;
                        notice = Some((
                            crate::i18n::text(format!("Cuenta vinculada: {}", account.email)),
                            true,
                        ));
                    }
                    Err(e) => {
                        self.error = e;
                    }
                }
            }
        }
        if let Some(job) = &self.sync {
            if job.handle.is_finished() {
                let job = self.sync.take().unwrap();
                match job
                    .handle
                    .join()
                    .unwrap_or_else(|_| Err("Error interno".into()))
                {
                    Ok((outcome, stamp)) => {
                        self.auto_stamp = Some(stamp);
                        self.retries = 0;
                        self.quota = outcome.quota.clone();
                        self.last_sync = Some(Instant::now());
                        self.skipped = outcome.skipped_files.len();
                        let mut msg = if outcome.uploaded == 0 {
                            "Todo estaba ya sincronizado".to_string()
                        } else {
                            format!("Sincronizado: {} archivos subidos", outcome.uploaded)
                        };
                        if !outcome.skipped_files.is_empty() {
                            msg.push_str(&format!(
                                " · {} omitidos por cuota",
                                outcome.skipped_files.len()
                            ));
                        }
                        lock(&self.status).clear();
                        notice = Some((crate::i18n::text(msg), outcome.skipped_files.is_empty()));
                    }
                    Err(e) => self.sync_failed(e),
                }
            }
        }
        if self.login.is_none()
            && self.sync.is_none()
            && settings.cloud_sync_enabled
            && self.account.is_some()
        {
            // The folder is the durable queue. Reconcile once at each automatic
            // startup, including after a crash between file and manifest commits.
            if settings.cloud_auto_sync && !self.paused {
                let now = Instant::now();
                if self.probe.as_ref().is_some_and(|p| p.is_finished()) {
                    if let Some(stamp) = self.probe.take().and_then(|p| p.join().ok()) {
                        if self.auto_stamp != Some(stamp) {
                            self.auto_stamp = Some(stamp);
                            self.auto_pending_since = Some(now);
                        }
                    }
                }
                if self.retry_at.is_some_and(|at| now >= at)
                    || (self.retry_at.is_none()
                        && self
                            .auto_pending_since
                            .is_some_and(|t| t.elapsed() >= Duration::from_secs(10)))
                {
                    self.start_sync(settings, true);
                } else if self.probe.is_none()
                    && self
                        .last_auto_check
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
                {
                    self.last_auto_check = Some(now);
                    let opts = SyncOptions::from(settings);
                    self.probe = std::thread::Builder::new()
                        .name("cometa-cloud-scan".into())
                        .spawn(move || flights_stamp(&cometa_core::cred::flights_dir(), opts))
                        .ok();
                }
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        if self.login.is_some() || self.sync.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        notice
    }
}

pub(super) fn settings(app: &mut CometaApp, ui: &mut egui::Ui) {
    widgets::section(ui, "Panel en la nube", |ui| {
        ui.label(
            egui::RichText::new(crate::i18n::text(
                "Sincroniza y gestiona las copias de tus vuelos en app.cometapp.org. El panel no controla el dron.",
            ))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        let enabled = app.settings.cloud_sync_enabled;
        let desc = crate::i18n::text(
            "Sube el historial, las rutas, las gráficas, la galería y el estado de la cabina mientras la app esté abierta. La copia local no se toca.",
        );
        if let Some(on) = widgets::switch(ui, "Sincronizar con Cometapp Cloud", &desc, enabled) {
            app.edit_settings(|s| s.cloud_sync_enabled = on);
            if !on {
                app.cloud_panel.cancel_sync();
            }
            app.cloud_panel.paused = false;
        }
        let account = app.cloud_panel.account().cloned();
        if app.cloud_panel.login_active() {
            if let Some(start) = app.cloud_panel.login_info() {
                ui.separator();
                ui.label(
                    egui::RichText::new(crate::i18n::text("Autoriza este equipo en la web"))
                        .font(medium(FONT_LABEL))
                        .color(TXT),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{}  {}",
                        crate::i18n::t("Código"),
                        start.user_code
                    ))
                    .font(mono_bold(FONT_KPI))
                    .color(TXT),
                );
                ui.label(
                    egui::RichText::new(crate::i18n::text(
                        "Se abrirá app.cometapp.org: inicia sesión (o crea tu cuenta) y confirma el código.",
                    ))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
                );
                ui.horizontal_wrapped(|ui| {
                    if widgets::pill_button(ui, "Abrir página de autorización", Kind::Primary, true)
                        .clicked()
                    {
                        super::ui::open_external(&start.verification_uri);
                    }
                    if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
                        app.cloud_panel.cancel_login();
                    }
                });
            } else {
                ui.label(
                    egui::RichText::new(crate::i18n::text("Preparando la vinculación…"))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                );
            }
        } else if let Some(account) = account {
            ui.separator();
            // Keep the confirmation while this page stays open, including
            // multiple layout passes. Leaving the page disarms it.
            let frame = ui.ctx().cumulative_frame_nr();
            if let Some(last) = app.cloud_panel.unlink_frame {
                app.cloud_panel.unlink_frame = (frame.saturating_sub(last) <= 1).then_some(frame);
            }
            let who = if account.email.is_empty() {
                account.name.clone()
            } else {
                account.email.clone()
            };
            ui.label(
                egui::RichText::new(format!("{}  {who}", crate::i18n::t("Conectado")))
                    .font(medium(FONT_LABEL))
                    .color(GRN),
            );
            let quota = app.cloud_panel.quota().clone();
            let quota_text = if quota.limit > 0 {
                format!(
                    "{} · {:.1} / {:.1} MiB",
                    crate::i18n::t("Nube"),
                    quota.used as f64 / 1_048_576.0,
                    quota.limit as f64 / 1_048_576.0
                )
            } else {
                crate::i18n::text("Cuota disponible tras la primera sincronización")
            };
            ui.label(
                egui::RichText::new(quota_text)
                    .font(mono(FONT_LABEL))
                    .color(MUT),
            );
            if quota.limit > 0 {
                let fraction = (quota.used as f32 / quota.limit as f32).clamp(0., 1.);
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_width(ui.available_width())
                        .desired_height(SPACE_2)
                        .fill(if fraction >= 0.9 { AMB } else { ICE }),
                );
            }
            if app.cloud_panel.skipped > 0 {
                ui.colored_label(
                    AMB,
                    crate::i18n::text(format!("{} omitidos por cuota", app.cloud_panel.skipped)),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if widgets::pill_button(ui, "Abrir panel en la nube", Kind::Normal, true).clicked()
                {
                    super::ui::open_external(&account.api_base);
                }
                if widgets::pill_button(
                    ui,
                    "Sincronizar ahora",
                    Kind::Primary,
                    !app.cloud_panel.sync_active() && app.settings.cloud_sync_enabled,
                )
                .clicked()
                {
                    let settings = app.settings.clone();
                    app.cloud_panel.start_sync(&settings, false);
                }
                if app.cloud_panel.sync_active()
                    && widgets::pill_button(ui, "Cancelar", Kind::Normal, true).clicked()
                {
                    app.cloud_panel.cancel_sync();
                    app.cloud_panel.paused = true;
                }
                if app.cloud_panel.unlink_frame.is_none()
                    && widgets::pill_button(ui, "Desvincular", Kind::Ghost, true).clicked()
                {
                    app.cloud_panel.unlink_frame = Some(frame);
                }
            });
            if app.cloud_panel.unlink_frame.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{} · {who}", crate::i18n::t("Desvincular")));
                    if widgets::pill_button(ui, "Cancelar", Kind::Normal, true).clicked() {
                        app.cloud_panel.unlink_frame = None;
                    }
                    if widgets::pill_button(ui, "Confirmar", Kind::Danger, true).clicked() {
                        app.cloud_panel.unlink();
                    }
                });
                if app.cloud_panel.account.is_none() {
                    return;
                }
            }
            let status = app.cloud_panel.status();
            if !status.is_empty() {
                ui.label(
                    egui::RichText::new(crate::i18n::text(status))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                );
            }
            if let Some(error) = app.cloud_panel.error().map(str::to_string) {
                ui.label(
                    egui::RichText::new(format!(
                        "{}: {}",
                        crate::i18n::t("Error"),
                        crate::i18n::text(error)
                    ))
                    .font(proportional(FONT_SMALL))
                    .color(RED),
                );
            }
            if app.cloud_panel.sync_active() {
                ui.label(
                    egui::RichText::new(crate::i18n::text("Sincronizando…"))
                        .font(proportional(FONT_SMALL))
                        .color(ICE),
                );
            } else if app.cloud_panel.paused {
                ui.colored_label(ICE, crate::i18n::t("Archivos en pausa. Pulsa Sincronizar ahora para reanudar. La cabina en vivo sigue activa."));
            } else if app.settings.cloud_auto_sync && app.settings.cloud_sync_enabled {
                if let Some(at) = app.cloud_panel.retry_at {
                    let seconds = at
                        .saturating_duration_since(Instant::now())
                        .as_secs_f32()
                        .ceil() as u64;
                    if seconds > 0 {
                        ui.label(crate::i18n::text(format!("Reintento en {seconds} s")));
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                    }
                }
            }
            if app.cloud_panel.last_sync.is_some() {
                ui.label(
                    egui::RichText::new(crate::i18n::text(format!(
                        "Última sincronización: {}",
                        crate::i18n::text(app.cloud_panel.last_sync_text())
                    )))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
                );
            }
            let mut auto = app.settings.cloud_auto_sync;
            let mut videos = app.settings.cloud_include_videos;
            let mut photos = app.settings.cloud_include_photos;
            let mut sightings = app.settings.cloud_include_sightings;
            for (label, value) in [
                (
                    "Sincronizar automáticamente al cambiar los vuelos",
                    &mut auto,
                ),
                (
                    "Incluir vídeos MP4 (consumen gran parte de la cuota)",
                    &mut videos,
                ),
                ("Incluir fotos", &mut photos),
                ("Incluir avistamientos", &mut sightings),
            ] {
                if let Some(next) = widgets::switch(ui, label, "", *value) {
                    *value = next;
                }
            }
            if auto && !app.settings.cloud_auto_sync {
                app.cloud_panel.paused = false;
                app.cloud_panel.auto_stamp = None;
                app.cloud_panel.retry_at = None;
            }
            if auto != app.settings.cloud_auto_sync
                || videos != app.settings.cloud_include_videos
                || photos != app.settings.cloud_include_photos
                || sightings != app.settings.cloud_include_sightings
            {
                app.edit_settings(|st| {
                    st.cloud_auto_sync = auto;
                    st.cloud_include_videos = videos;
                    st.cloud_include_photos = photos;
                    st.cloud_include_sightings = sightings;
                });
            }
        } else {
            ui.separator();
            if widgets::pill_button(ui, "Crear cuenta o iniciar sesión", Kind::Primary, true)
                .clicked()
            {
                let base = app.settings.cloud_api_base.clone();
                app.cloud_panel.start_login(&base);
            }
            if let Some(error) = app.cloud_panel.error().map(str::to_string) {
                ui.label(
                    egui::RichText::new(format!(
                        "{}: {}",
                        crate::i18n::t("Error"),
                        crate::i18n::text(error)
                    ))
                    .font(proportional(FONT_SMALL))
                    .color(RED),
                );
            }
            ui.label(
                egui::RichText::new(crate::i18n::text(
                    "Se abre la web para entrar con Google o GitHub y autorizar este equipo. La app guarda un token privado; puedes desvincularlo cuando quieras.",
                ))
                .font(proportional(FONT_SMALL))
                .color(MUT),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synced(files: &[SyncFile], path: &str) -> bool {
        files.iter().any(|f| f.path == path)
    }

    #[test]
    fn cloud_probe_sees_edits_and_options_even_if_times_do_not_advance() {
        let dir = tempfile::tempdir().unwrap();
        let opts = SyncOptions::from(&Settings::default());
        let initial = flights_stamp(dir.path(), opts);
        let file = dir.path().join("photo.png");
        std::fs::write(&file, b"data").unwrap();
        let snapshot = flights_stamp(dir.path(), opts);
        assert_ne!(initial, snapshot);
        assert_ne!(
            snapshot,
            flights_stamp(
                dir.path(),
                SyncOptions {
                    photos: !opts.photos,
                    ..opts
                }
            )
        );
        let cache = Mutex::new(HashCache::new());
        let mut files = BTreeMap::new();
        let stop = AtomicBool::new(false);
        add_local(&cache, &stop, &mut files, "one".into(), file.clone());
        std::fs::write(&file, b"updated data").unwrap();
        assert_ne!(snapshot, flights_stamp(dir.path(), opts));
        add_local(&cache, &stop, &mut files, "two".into(), file.clone());
        assert_ne!(files["one"].sha256, files["two"].sha256);
        stop.store(true, Ordering::Relaxed);
        add_local(&cache, &stop, &mut files, "cancelled".into(), file);
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn failed_sync_preserves_last_success_and_limits_retry_delay() {
        let last = Instant::now();
        let mut panel = CloudPanel::default();
        panel.last_sync = Some(last);
        for _ in 0..10 {
            panel.sync_failed("offline".into());
        }
        assert_eq!(panel.last_sync, Some(last));
        assert!(
            panel
                .retry_at
                .unwrap()
                .saturating_duration_since(Instant::now())
                <= Duration::from_secs(320)
        );
        panel.cancel_sync();
        assert_eq!(panel.last_sync, Some(last));
        assert!(panel.retry_at.is_none());
    }

    #[test]
    fn auto_failure_retries_without_an_edit_and_unlink_discards_completion() {
        let mut panel = CloudPanel::default();
        let settings = Settings {
            cloud_sync_enabled: true,
            cloud_auto_sync: true,
            ..Default::default()
        };
        let stop = Arc::new(AtomicBool::new(false));
        let job = || SyncJob {
            handle: std::thread::spawn(|| Err("offline".to_owned())),
            stop: stop.clone(),
            automatic: true,
            options: SyncOptions::from(&settings),
        };
        panel.sync = Some(job());
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(3);
        while panel.sync.is_some() {
            panel.tick(&settings, &ctx);
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(panel.retry_at.is_some_and(|at| at > Instant::now()));
        panel.sync = Some(job());
        panel.cancel_sync();
        assert!(stop.load(Ordering::Relaxed));
        assert!(panel.sync.is_none() && panel.retry_at.is_none());
    }

    #[test]
    fn strip_video_fields_removes_unuploaded_video_references() {
        let mut detail = json!({
            "id": "flight-video",
            "videos": [{"kind": "video-clean", "name": "clean.mp4"}],
            "files_data": [
                {"kind": "csv", "name": "vuelo.csv", "size": 10},
                {"kind": "video-clean", "name": "clean.mp4", "size": 20},
                {"kind": "video-hud", "name": "hud.mp4", "size": 30}
            ]
        });
        strip_video_fields(&mut detail);
        assert_eq!(detail["videos"].as_array().unwrap().len(), 0);
        let kinds: Vec<&str> = detail["files_data"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["kind"].as_str())
            .collect();
        assert_eq!(kinds, vec!["csv"]);
    }

    #[test]
    fn build_sync_files_exports_missions_and_filters_media() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("oaks.csv"),
            include_bytes!("../../../../docs/examples/oaks.csv"),
        )
        .unwrap();
        std::fs::write(root.join("foto-20260101-120000-000.png"), b"png-bytes").unwrap();

        let opts = SyncOptions {
            videos: false,
            photos: false,
            sightings: false,
        };
        let files = build_sync_files(root, &opts, &Default::default(), &AtomicBool::new(false))
            .expect("sync files");
        let missions = data::list(root);
        let id = &missions[0].id;
        assert!(synced(&files, "index.json"));
        assert!(synced(&files, "media.json"));
        assert!(synced(&files, &format!("m/{id}.json")));
        assert!(synced(&files, &format!("api/file/{id}/csv")));
        assert!(!synced(
            &files,
            "api/media/photo/foto-20260101-120000-000.png"
        ));
        let media_file = files.iter().find(|f| f.path == "media.json").unwrap();
        let SyncSource::Bytes(bytes) = &media_file.source else {
            panic!("media.json must be in memory");
        };
        let media: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(media["items"].as_array().unwrap().len(), 0);
        assert_eq!(media["total"], 0);
        assert_eq!(media["counts"]["photo"], 0);

        let opts = SyncOptions {
            videos: false,
            photos: true,
            sightings: false,
        };
        let files = build_sync_files(root, &opts, &Default::default(), &AtomicBool::new(false))
            .expect("sync files with photos");
        assert!(synced(
            &files,
            "api/media/photo/foto-20260101-120000-000.png"
        ));
        let media_file = files.iter().find(|f| f.path == "media.json").unwrap();
        let SyncSource::Bytes(bytes) = &media_file.source else {
            panic!("media.json must be in memory");
        };
        let media: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(media["items"].as_array().unwrap().len(), 1);
        assert_eq!(media["total"], 1);
        assert_eq!(media["counts"]["photo"], 1);
    }
}
