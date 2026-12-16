//! One optional notice per normal startup. Never show a late dialog during an activity.

use super::*;
use crate::i18n::t;
use cometa_core::update::{self, UpdateState};
use std::path::Path;
use std::sync::mpsc;

pub(super) struct Prompt {
    phase: Phase,
    preview: bool,
    version: String,
}

enum Phase {
    Waiting,
    Capturing(Instant, mpsc::Receiver<egui::ColorImage>),
    Visible(Option<egui::TextureHandle>),
    Closed,
}

impl Prompt {
    pub(super) fn startup(check: bool, screenshot: bool) -> Self {
        let preview = cfg!(debug_assertions) && screenshot && crate::preview_panel("update");
        Self {
            phase: if check || preview {
                Phase::Waiting
            } else {
                Phase::Closed
            },
            preview,
            version: String::new(),
        }
    }

    pub(super) fn visible(&self) -> bool {
        matches!(self.phase, Phase::Visible(_))
    }

    pub(super) fn announced(&self) -> bool {
        !self.version.is_empty()
    }

    fn poll(&mut self, ctx: &egui::Context, state: &UpdateState, skip: &Path) {
        match &self.phase {
            Phase::Waiting => {
                let version = match state {
                    _ if self.preview => {
                        let (major, minor, patch) =
                            update::parse_version(cometa_core::VERSION).unwrap_or((1, 1, 1));
                        format!("{major}.{minor}.{}", patch.saturating_add(1))
                    }
                    UpdateState::Checking => return,
                    UpdateState::Available(r)
                        if update::is_newer(&r.version, cometa_core::VERSION) =>
                    {
                        r.version.clone()
                    }
                    _ => {
                        self.phase = Phase::Closed;
                        return;
                    }
                };
                self.version = version;
                if !self.preview && skipped(skip, &self.version) {
                    self.phase = Phase::Closed;
                    return;
                }
                // A single app framebuffer, never a desktop capture. No pixels
                // go to disk. A renderer without readback still gets the dialog.
                let (tx, rx) = mpsc::channel();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |image| {
                        let _ = std::thread::Builder::new()
                            .name("cometa-backdrop".into())
                            .spawn(move || {
                                if let Some(blur) = backdrop(&image) {
                                    let _ = tx.send(blur);
                                }
                            });
                    }),
                ));
                self.phase = Phase::Capturing(Instant::now(), rx);
            }
            Phase::Capturing(started, rx) => {
                self.phase = match rx.try_recv() {
                    Ok(image) => Phase::Visible(Some(ctx.load_texture(
                        "update-backdrop",
                        image,
                        egui::TextureOptions::LINEAR,
                    ))),
                    Err(mpsc::TryRecvError::Empty)
                        if started.elapsed() < Duration::from_secs(1) =>
                    {
                        return
                    }
                    Err(_) => Phase::Visible(None),
                };
            }
            Phase::Closed | Phase::Visible(_) => {}
        }
    }
}

fn skipped(path: &Path, version: &str) -> bool {
    path.symlink_metadata()
        .is_ok_and(|f| f.is_file() && f.len() <= 64)
        && std::fs::read_to_string(path).is_ok_and(|saved| saved.trim() == version)
}

// Limit the filtered texture to 320 px on its longest side, also on Retina.
// Four samples per texel preserve thin details without copying a full 4K frame.
fn backdrop(image: &egui::ColorImage) -> Option<egui::ColorImage> {
    let [w, h] = image.resolution();
    if w == 0 || h == 0 {
        return None;
    }
    let stride = w.max(h).div_ceil(320);
    let (width, height) = (w.div_ceil(stride), h.div_ceil(stride));
    let small = image::RgbaImage::from_fn(width as u32, height as u32, |x, y| {
        let mut sum = [0u16; 3];
        for dy in [stride / 4, 3 * stride / 4] {
            for dx in [stride / 4, 3 * stride / 4] {
                let sx = (x as usize * stride + dx).min(w - 1);
                let sy = (y as usize * stride + dy).min(h - 1);
                let pixel = image.pixels()[sy * w + sx];
                for (value, channel) in sum.iter_mut().zip(pixel.to_array()) {
                    *value += u16::from(channel);
                }
            }
        }
        let [r, g, b] = sum.map(|v| (v / 4) as u8);
        image::Rgba([r, g, b, 255])
    });
    let blur = image::imageops::fast_blur(&small, 1.5);
    Some(egui::ColorImage::from_rgba_premultiplied(
        [width, height],
        blur.as_raw(),
    ))
}

impl CometaApp {
    /// Settings can be open during local REC, a USB session or a pending
    /// connection. None of those necessarily has a live flight link.
    pub(crate) fn update_action_blocker(&self) -> Option<&'static str> {
        if self.demo.is_some() {
            return Some("Salir de la demo");
        }
        if self.snapshot.recording
            || self.recorder.active()
            || self.controller.record_path.is_some()
        {
            return Some("Detén la grabación antes de actualizar.");
        }
        if self.auto_connect.is_some() || !self.controller.idle_for_demo() || self.update_blocked()
        {
            return Some("Desconecta el dron para actualizar: el reinicio corta el enlace.");
        }
        if self.capture.is_some() || self.video_live {
            return Some("Cierra el vídeo externo antes de actualizar.");
        }
        if self.banco.bench.active() {
            return Some("Cierra el banco USB antes de actualizar.");
        }
        None
    }

    pub(super) fn update_prompt_safe(&self) -> bool {
        self.update_action_blocker().is_none()
            && self.snapshot.stage == Stage::Idle
            && self.banner_stage == "idle"
            && !self.menu_open
            && !self.map_studio.open
            && !self.immersive
            && self.confirm.is_none()
            && !self.exit_ok
    }

    pub(super) fn show_startup_update(&mut self, ui: &mut Ui) -> bool {
        if matches!(self.update_prompt.phase, Phase::Closed) {
            return false;
        }
        let preview = self.update_prompt.preview;
        if !self.update_prompt_safe() || (!preview && !self.settings.check_updates) {
            self.update_prompt.phase = Phase::Closed;
            return false;
        }
        // Render the idle view first. Never steal the end of a click or an
        // active text field to install, skip or dismiss a release.
        let ctx = ui.ctx().clone();
        if !self.update_prompt.visible()
            && (self.started.elapsed() < Duration::from_millis(300)
                || ctx.input(|i| i.pointer.any_down() || i.pointer.any_released())
                || ctx.egui_wants_keyboard_input())
        {
            return false;
        }
        let state = self.updater.state();
        let skip = self.settings_path.with_file_name("skipped-update");
        self.update_prompt.poll(&ctx, &state, &skip);
        let Phase::Visible(texture) = &self.update_prompt.phase else {
            return false;
        };
        let version = &self.update_prompt.version;
        let action = dialog(ui, texture.as_ref(), version, &state);
        if action == Action::None {
            return true;
        }
        // Screenshot previews never launch a browser, write preferences,
        // download a release or restart.
        if !preview {
            match action {
                Action::Notes => {
                    let url = format!(
                        "https://github.com/{}/releases/tag/v{version}",
                        update::REPO
                    );
                    if open_url(&url) {
                        return true;
                    }
                    self.toast(t("No se pudo abrir el navegador."), Tone::Warn);
                }
                Action::Skip => {
                    if cred::atomic_write_text(&skip, version).is_err() {
                        self.toast(t("No se pudo guardar la preferencia."), Tone::Warn);
                    }
                }
                Action::Install => {
                    if let UpdateState::Available(r) = state {
                        if cfg!(windows) && r.version == *version && self.update_prompt_safe() {
                            self.updater.install(r);
                            return true;
                        }
                    }
                }
                Action::Guide => {
                    if let Some(url) = update::mac_install_guide(&state) {
                        if !open_url(&url) {
                            self.toast(t("No se pudo abrir el navegador."), Tone::Warn);
                        }
                    }
                }
                Action::Restart
                    if matches!(state, UpdateState::Installed(_)) && self.update_prompt_safe() =>
                {
                    self.restart_after_update();
                }
                Action::Settings => self.show_settings(menu::SettingsPage::System),
                _ => {}
            }
        }
        self.update_prompt.phase = Phase::Closed;
        ctx.request_repaint();
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    Later,
    Skip,
    Notes,
    Install,
    Guide,
    Restart,
    Settings,
}

fn dialog(
    ui: &mut Ui,
    backdrop: Option<&egui::TextureHandle>,
    version: &str,
    state: &UpdateState,
) -> Action {
    let ctx = ui.ctx();
    let screen = ctx.content_rect();
    if let Some(texture) = backdrop {
        ui.painter().image(
            texture.id(),
            screen,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::WHITE,
        );
    } else {
        ui.painter().rect_filled(screen, 0., G0);
    }
    let (title, description, main) = match state {
        UpdateState::Installing(_) => (
            "Actualización en curso",
            "Puedes cerrar este aviso mientras se descarga la actualización.",
            None,
        ),
        UpdateState::Installed(_) => (
            "Actualización instalada",
            "Reinicia Cometa para usar la nueva versión.",
            Some(("Reiniciar", Action::Restart)),
        ),
        UpdateState::Failed(_) => (
            "No se pudo actualizar Cometa",
            "Consulta el motivo en Ajustes y vuelve a intentarlo.",
            Some(("Detalles", Action::Settings)),
        ),
        _ if cfg!(windows) => (
            "Nueva versión disponible",
            "Cometa verificará la firma antes de instalar. Tú decides cuándo reiniciar.",
            Some(("Descargar e instalar", Action::Install)),
        ),
        _ if cfg!(target_os = "macos") => (
            "Nueva versión disponible",
            "Descarga el ZIP para Mac, descomprímelo y cierra Cometa antes de sustituir la app.",
            Some(("Ver descargas", Action::Guide)),
        ),
        _ => (
            "Nueva versión disponible",
            "En este sistema, compila Cometa desde el código fuente.",
            Some(("Ver novedades", Action::Notes)),
        ),
    };
    let frame = egui::Frame::new()
        .fill(G1)
        .stroke(Stroke::new(1., EDGE))
        .corner_radius(RADIUS_PANEL)
        .inner_margin(26)
        .shadow(egui::epaint::Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(160),
        });
    let mut action = Action::None;
    let response = egui::Modal::new(egui::Id::unique("startup-update"))
        .backdrop_color(Color32::from_black_alpha(92))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((screen.width() - 88.).clamp(280., 422.));
            ui.spacing_mut().item_spacing = Vec2::new(SPACE_3, SPACE_2);
            ui.horizontal(|ui| {
                let (logo, _) = ui.allocate_exact_size(Vec2::splat(28.), Sense::hover());
                widgets::logo(ui.painter(), logo.center(), 27.);
                let tone = if matches!(state, UpdateState::Failed(_)) {
                    AMB
                } else {
                    GRN
                };
                ui.label(RichText::new(t(title)).font(head(FONT_SUB)).color(tone));
                if main.is_none() {
                    ui.spinner();
                }
            });
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new(format!("Cometa {version}"))
                    .font(head(FONT_DISPLAY))
                    .color(TXT),
            );
            ui.label(
                RichText::new(format!(
                    "{}   {}",
                    t("Versión instalada"),
                    cometa_core::VERSION
                ))
                .font(mono(FONT_CAPTION))
                .color(DIM),
            );
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new(t(description))
                    .font(proportional(FONT_SUB))
                    .color(MUT),
            );
            if matches!(state, UpdateState::Available(_) | UpdateState::Idle) {
                ui.add_space(SPACE_1);
                ui.horizontal_wrapped(|ui| {
                    if (cfg!(windows) || cfg!(target_os = "macos"))
                        && ui
                            .link(RichText::new(t("Ver novedades")).color(TXT))
                            .clicked()
                    {
                        action = Action::Notes;
                    }
                    if ui
                        .link(RichText::new(t("Omitir esta versión")).color(MUT))
                        .clicked()
                    {
                        action = Action::Skip;
                    }
                });
            }
            ui.add_space(SPACE_4);
            ui.horizontal(|ui| {
                let later = if main.is_some() { "Ahora no" } else { "Cerrar" };
                let width = if main.is_some() {
                    ui.available_width() * 0.36
                } else {
                    ui.available_width()
                };
                if widgets::touch(
                    ui,
                    Vec2::new(width, CONTROL_H_LG),
                    later,
                    "",
                    Kind::Ghost,
                    FONT_BODY,
                    0.,
                    true,
                )
                .clicked()
                {
                    action = Action::Later;
                }
                if let Some((text, primary)) = main {
                    if widgets::touch(
                        ui,
                        Vec2::new(ui.available_width(), CONTROL_H_LG),
                        text,
                        "",
                        Kind::Primary,
                        FONT_BODY,
                        0.,
                        true,
                    )
                    .clicked()
                    {
                        action = primary;
                    }
                }
            });
        });
    if response.should_close() {
        Action::Later
    } else {
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::interaction::isolated_app;

    fn release(version: &str) -> UpdateState {
        let assets = ["cometa.exe", "cometa.exe.sha256", "cometa.exe.sha256.sig"].map(|name| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("https://github.com/{}/releases/download/v{version}/{name}", update::REPO),
            })
        });
        UpdateState::Available(
            update::parse_release(&serde_json::json!({
                "tag_name": format!("v{version}"),
                "draft": false,
                "prerelease": false,
                "assets": assets,
            }))
            .unwrap(),
        )
    }

    #[test]
    fn disabled_offline_and_current_never_announce_manual_checks() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("skipped-update");
        for (enabled, state) in [
            (false, release("100.0.0")),
            (true, UpdateState::UpToDate),
            (true, UpdateState::Failed("offline".into())),
            (true, release("0.1.0")),
        ] {
            let mut prompt = Prompt::startup(enabled, false);
            prompt.poll(&ctx, &state, &path);
            prompt.poll(&ctx, &release("100.0.1"), &path);
            assert!(matches!(prompt.phase, Phase::Closed));
            assert!(!prompt.announced());
        }
        assert!(!path.exists());
    }

    #[test]
    fn skipping_applies_only_to_that_release_and_survives_restart() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skipped-update");
        cred::atomic_write_text(&path, "100.0.0").unwrap();
        let mut prompt = Prompt::startup(true, false);
        prompt.poll(&ctx, &UpdateState::Checking, &path);
        assert!(matches!(prompt.phase, Phase::Waiting));
        prompt.poll(&ctx, &release("100.0.0"), &path);
        assert!(matches!(prompt.phase, Phase::Closed));
        assert!(prompt.announced());
        let mut next = Prompt::startup(true, false);
        next.poll(&ctx, &release("100.0.1"), &path);
        assert!(matches!(next.phase, Phase::Capturing(..)));
        assert_eq!(next.version, "100.0.1");
        // A missing framebuffer callback must not lose the notice.
        let (tx, rx) = mpsc::channel();
        drop(tx);
        next.phase = Phase::Capturing(Instant::now(), rx);
        next.poll(&ctx, &release("100.0.1"), &path);
        assert!(next.visible());
    }

    #[test]
    fn modal_yields_to_connections_and_never_appears_later() {
        let (mut app, ctx) = isolated_app();
        assert!(app.update_prompt_safe());
        app.settings.check_updates = true;
        app.update_prompt.phase = Phase::Visible(None);
        app.controller.connecting.store(true, Ordering::SeqCst);
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            assert!(!app.show_startup_update(ui));
        });
        frame.textures_delta.clear();
        app.controller.connecting.store(false, Ordering::SeqCst);
        assert!(matches!(app.update_prompt.phase, Phase::Closed));
        app.snapshot.stage = Stage::Live;
        assert!(!app.update_prompt_safe());
        app.snapshot.stage = Stage::Idle;
        app.snapshot.recording = true;
        assert!(!app.update_prompt_safe());
        app.snapshot.recording = false;
        app.auto_connect = Some(AutoConnect::Wifi);
        assert!(!app.update_prompt_safe());
    }

    #[test]
    fn settings_can_update_only_after_local_recording_and_video_stop() {
        let (mut app, _ctx) = isolated_app();
        let folder = tempfile::tempdir().unwrap();
        app.show_settings(menu::SettingsPage::System);
        assert!(app.menu_open && !app.update_prompt_safe());
        assert_eq!(app.update_action_blocker(), None);

        app.recorder.start(folder.path().to_owned(), None).unwrap();
        assert!(!app.update_blocked()); // no flight link
        let recording = Some("Detén la grabación antes de actualizar.");
        assert_eq!(app.update_action_blocker(), recording);
        app.video_live = true;
        app.recorder.close();
        assert_eq!(
            app.update_action_blocker(),
            Some("Cierra el vídeo externo antes de actualizar.")
        );
        app.video_live = false;
        app.snapshot.recording = true;
        assert_eq!(app.update_action_blocker(), recording);
        app.snapshot.recording = false;
        app.controller.record_path = Some(folder.path().join("test.hevc"));
        assert_eq!(app.update_action_blocker(), recording);
        app.controller.record_path = None;
        assert_eq!(app.update_action_blocker(), None);
    }

    #[test]
    fn manual_update_protects_pending_connections_but_recovers_after_failure() {
        let (mut app, _ctx) = isolated_app();
        app.auto_connect = Some(AutoConnect::Wifi);
        assert!(app.update_action_blocker().is_some());
        app.auto_connect = None;
        app.controller.connecting.store(true, Ordering::SeqCst);
        assert!(app.update_action_blocker().is_some());
        app.controller.connecting.store(false, Ordering::SeqCst);
        app.snapshot.stage = Stage::Live;
        assert!(app.update_action_blocker().is_some());
        app.snapshot.stage = Stage::Error;
        app.banner_stage = "error".into();
        assert_eq!(app.update_action_blocker(), None);
        assert!(!app.update_prompt_safe());
    }

    #[test]
    fn preview_can_be_dismissed_without_installing_or_repeating() {
        let (mut app, ctx) = isolated_app();
        app.update_prompt = Prompt {
            preview: true,
            phase: Phase::Visible(None),
            version: "100.0.0".into(),
        };
        for escape in [false, false, true] {
            let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                if escape {
                    inject_key(ui.ctx(), egui::Key::Escape);
                }
                app.show_startup_update(ui);
            });
            frame.textures_delta.clear();
        }
        assert!(matches!(app.update_prompt.phase, Phase::Closed));
        assert_eq!(app.updater.state(), UpdateState::Idle);
    }

    #[test]
    fn backdrop_is_bounded_and_really_blurs_sharp_edges() {
        assert!(backdrop(&egui::ColorImage::default()).is_none());
        let mut source = egui::ColorImage::filled([640, 64], Color32::BLACK);
        for row in source.pixels_mut().as_chunks_mut::<640>().0 {
            row[320..].fill(Color32::WHITE);
        }
        let blurred = backdrop(&source).unwrap();
        assert_eq!(blurred.resolution(), [320, 32]);
        assert!((1..255).contains(&blurred.pixels()[159].r()));
        assert_eq!(blurred.pixels()[0], Color32::BLACK);
    }

    #[test]
    fn browser_opens_only_the_allowed_hosts() {
        assert!(browser_url_allowed(
            "https://github.com/josete734/cometa/releases/tag/v1.6.0"
        ));
        assert!(browser_url_allowed(
            "https://josete734.github.io/cometa/manual/"
        ));
        assert!(browser_url_allowed("https://huggingface.co/org/model"));
        assert!(browser_url_allowed("https://zenodo.org/records/1"));
        assert!(browser_url_allowed("https://open-meteo.com/"));
        assert!(browser_url_allowed("https://drones.enaire.es/"));
        for url in [
            "https://example.com/",
            "https://github.com.evil.test/",
            "https://evilgithub.com/",
            "http://github.com/",
            "https://hub.huggingface.co.evil/",
        ] {
            assert!(!browser_url_allowed(url), "{url}");
        }
    }

    #[test]
    fn browser_rejects_non_https_and_invalid_targets() {
        for url in [
            "file:///tmp/test",
            "http://example.org",
            "https:///test",
            "https://a\nb",
            "https://a b",
            "https://a\"b",
        ] {
            assert!(!open_url(url));
        }
    }
}
