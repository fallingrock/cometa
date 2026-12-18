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
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct LoginJob {
    handle: JoinHandle<Result<CloudAccount, String>>,
    start: Arc<Mutex<Option<DeviceStart>>>,
    stop: Arc<AtomicBool>,
    gate: Arc<Mutex<()>>,
}

struct SyncJob {
    handle: JoinHandle<Result<SyncOutcome, String>>,
}

pub struct CloudPanel {
    account: Option<CloudAccount>,
    quota: Quota,
    status: Arc<Mutex<String>>,
    error: String,
    login: Option<LoginJob>,
    sync: Option<SyncJob>,
    last_sync: Option<Instant>,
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
            auto_pending_since: None,
            last_auto_check: None,
            last_live: None,
            live_in_flight: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[derive(Clone)]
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
    let mut file = SyncFile {
        path: String::new(),
        sha256,
        size,
        source,
    };
    // Keep the map key and the struct field in sync via a small wrapper below.
    file.path = path.clone();
    files.insert(path, file);
}

fn add_local(files: &mut BTreeMap<String, SyncFile>, path: String, local: PathBuf) {
    let Ok((sha256, size)) = cloud::sha256_file(&local) else {
        return;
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
fn build_sync_files(root: &Path, opts: &SyncOptions) -> Result<Vec<SyncFile>, String> {
    let mut missions = data::list(root);
    for m in &mut missions {
        m.attach(root);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut summaries = Vec::with_capacity(missions.len());
    let mut recent: Vec<serde_json::Value> = Vec::new();
    for m in &missions {
        summaries.push(data::summary(m, root));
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
        "generated_at": now,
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
    for m in &mut missions {
        let mut detail = data::detail(m.clone(), root);
        if !opts.videos {
            strip_video_fields(&mut detail);
        }
        add_bytes(&mut files, format!("m/{}.json", m.id), &detail);
        for kind in ["json", "csv", "pdf", "geojson", "video-clean", "video-hud"] {
            if kind.starts_with("video-") && !opts.videos {
                continue;
            }
            if let Some(link) = data::resolve_file(root, m, kind) {
                add_local(&mut files, format!("api/file/{}/{}", m.id, kind), link.path);
            }
        }
    }
    if let Some(items) = media.get("items").and_then(|v| v.as_array()) {
        for item in items {
            let kind = item.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            match kind {
                "photo" if opts.photos => {
                    if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                        add_local(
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
    let Ok(meta) = std::fs::metadata(dir) else {
        return;
    };
    if let Ok(modified) = meta.modified() {
        if let Ok(secs) = modified.duration_since(UNIX_EPOCH) {
            *stamp = (*stamp).max(secs.as_secs());
        }
    }
    if depth == 0 || !meta.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            stamp_tree(&path, depth - 1, stamp);
        } else if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
            if let Ok(secs) = modified.duration_since(UNIX_EPOCH) {
                *stamp = (*stamp).max(secs.as_secs());
            }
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

fn flights_stamp(root: &Path) -> u64 {
    let mut stamp = 0u64;
    for dir in [
        root.to_path_buf(),
        root.join("missions"),
        root.join("reports"),
        root.join("avistamientos"),
    ] {
        stamp_tree(&dir, 2, &mut stamp);
    }
    stamp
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

    pub fn unlink(&mut self) {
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

    pub fn start_sync(&mut self, settings: &Settings, quiet_auto: bool) {
        if self.sync.is_some() || self.login.is_some() {
            return;
        }
        let Some(account) = self.account.clone() else {
            self.error = "Vincula primero tu cuenta de Cometapp Cloud.".into();
            return;
        };
        self.error.clear();
        lock(&self.status).clear();
        if !quiet_auto {
            self.last_sync = None;
        }
        self.auto_pending_since = None;
        let opts = SyncOptions {
            videos: settings.cloud_include_videos,
            photos: settings.cloud_include_photos,
            sightings: settings.cloud_include_sightings,
        };
        let status = self.status.clone();
        let auto_stamp = flights_stamp(&cometa_core::cred::flights_dir());
        self.auto_stamp = Some(auto_stamp);
        let handle = std::thread::Builder::new()
            .name("cometa-cloud-sync".into())
            .spawn(move || {
                *lock(&status) = "Preparando vuelos…".into();
                let root = cometa_core::cred::flights_dir();
                let local = build_sync_files(&root, &opts)?;
                *lock(&status) = "Consultando la nube…".into();
                let mut manifest = cloud::fetch_manifest(&account)?;
                let outcome = cloud::sync_files(&account, &mut manifest, local, &|msg| {
                    *lock(&status) = msg;
                })?;
                *lock(&status) = String::new();
                Ok(outcome)
            })
            .map_err(|e| e.to_string());
        match handle {
            Ok(handle) => self.sync = Some(SyncJob { handle }),
            Err(e) => self.error = format!("No se pudo iniciar la sincronización: {e}"),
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
                        self.auto_stamp = Some(0);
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
                    Ok(outcome) => {
                        self.quota = outcome.quota.clone();
                        self.last_sync = Some(Instant::now());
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
                    Err(e) => {
                        lock(&self.status).clear();
                        self.error = e;
                    }
                }
            }
        }
        if self.login.is_none()
            && self.sync.is_none()
            && settings.cloud_sync_enabled
            && self.account.is_some()
        {
            // Auto-sync: probe the flights folder at most every 3 s and wait
            // a 10 s debounce after changes before uploading.
            let now = Instant::now();
            let should_probe = self
                .last_auto_check
                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(3));
            if should_probe {
                self.last_auto_check = Some(now);
                let root = cometa_core::cred::flights_dir();
                let stamp = flights_stamp(&root);
                match self.auto_stamp {
                    None => self.auto_stamp = Some(stamp),
                    Some(old) if old != stamp => {
                        self.auto_stamp = Some(stamp);
                        self.auto_pending_since = Some(now);
                    }
                    Some(_) => {}
                }
            }
            if settings.cloud_auto_sync
                && self
                    .auto_pending_since
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(10))
            {
                self.start_sync(settings, true);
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
                "Sincroniza tus vuelos con app.cometapp.org para verlos desde cualquier navegador. La nube es de solo lectura: no vuela, no graba y no cambia ajustes.",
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
                    "{} · {:.1} / {:.1} MB",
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
                if widgets::pill_button(ui, "Desvincular", Kind::Danger, true).clicked() {
                    app.cloud_panel.unlink();
                }
            });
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
            } else if app.cloud_panel.last_sync_text() != "nunca" {
                ui.label(
                    egui::RichText::new(crate::i18n::text(format!(
                        "Última sincronización: {}",
                        app.cloud_panel.last_sync_text()
                    )))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
                );
            }
            let mut auto = app.settings.cloud_auto_sync;
            let mut videos = app.settings.cloud_include_videos;
            let mut photos = app.settings.cloud_include_photos;
            let mut sightings = app.settings.cloud_include_sightings;
            let a = crate::i18n::text("Sincronizar automáticamente al cambiar los vuelos");
            let v = crate::i18n::text("Incluir vídeos MP4 (consumen gran parte de la cuota)");
            let p = crate::i18n::text("Incluir fotos");
            let s = crate::i18n::text("Incluir avistamientos");
            ui.checkbox(&mut auto, a);
            ui.checkbox(&mut videos, v);
            ui.checkbox(&mut photos, p);
            ui.checkbox(&mut sightings, s);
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
        let files = build_sync_files(root, &opts).expect("sync files");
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
        let files = build_sync_files(root, &opts).expect("sync files with photos");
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
