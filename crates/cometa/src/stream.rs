//! Local video-output rehearsal. The simulator path has no socket, encoder or
//! saved settings. A loopback publisher starts only after `arm_loopback` with
//! the pilot's consent, and only toward 127.0.0.1. Recording stays independent.
use crate::grafito::{layout, typography as face};
use crate::i18n::t;
use crate::studio::*;
use crate::theme::*;
use crate::widgets::{self, Kind};
use egui::{vec2, Align2, Color32, Rect, RichText, Sense, Stroke, TextureId, Ui, Vec2};
use std::time::{Duration, Instant};

const PROTOCOLS: [&str; 2] = ["RTMPS", "RTMP"];
const SIGNALS: [&str; 2] = ["Solo cámara", "Con indicadores"];
const SIZES: [&str; 3] = ["1080p · 30 fps", "720p · 30 fps", "480p · 30 fps"];
const RATES: [&str; 4] = ["6000 kb/s", "4000 kb/s", "2500 kb/s", "1500 kb/s"];
const NOTICE: &str = "Simulación local. No se envía vídeo a ningún servidor.";
type Image = (TextureId, Vec2);

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Step {
    #[default]
    Edit,
    Check,
    Ready,
    Failed(&'static str),
    Live,
    Interrupted,
    Confirm {
        interrupted: bool,
    },
    Finished,
}

// Intentionally neither Debug, Clone nor Serialize. These two fields never enter
// any app settings, history or formatted message, including validation errors.
struct Destination {
    server: String,
    key: String,
}

impl Destination {
    fn sample(protocol: usize) -> Self {
        Self {
            server: format!(
                "{}://directo.example/live",
                PROTOCOLS[protocol].to_ascii_lowercase()
            ),
            key: "cometa-demo".into(),
        }
    }

    fn set_protocol(&mut self, protocol: usize) {
        if let Some((_, address)) = self.server.split_once("://") {
            self.server = format!("{}://{address}", PROTOCOLS[protocol].to_ascii_lowercase());
        }
    }

    fn check(&self, protocol: usize) -> Step {
        if protocol == 1 {
            if let Ok(endpoint) = cometa_core::emit::vet_endpoint(&self.server) {
                if endpoint.protocol == cometa_core::emit::Protocol::Rtmp {
                    return self.key_step();
                }
            }
        }
        let prefix = if protocol == 0 { "rtmps://" } else { "rtmp://" };
        // Deliberately narrow grammar for a rehearsal. No userinfo, real host,
        // query, fragment, encoded delimiters or extra path containing a key.
        let invalid = Step::Failed(
            "Usa un destino .example y una ruta de aplicación. Escribe la clave aparte.",
        );
        let Some((authority, path)) = self
            .server
            .strip_prefix(prefix)
            .and_then(|v| v.split_once('/'))
        else {
            return invalid;
        };
        let host = match authority.split_once(':') {
            Some((h, port))
                if port.bytes().all(|c| c.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|v| v > 0) =>
            {
                h
            }
            Some(_) => return invalid,
            None => authority,
        };
        let valid_label = |s: &str| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        };
        if !host.ends_with(".example")
            || host.len() > 253
            || !host.split('.').all(valid_label)
            || !valid_label(path)
        {
            return invalid;
        }
        self.key_step()
    }

    fn key_step(&self) -> Step {
        if self.key.is_empty()
            || self
                .key
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Step::Failed("Escribe una clave ficticia sin espacios.");
        }
        Step::Ready
    }
}

#[derive(Default)]
pub struct Stream {
    step: Step,
    destination: Option<Destination>,
    protocol: usize,
    signal: usize,
    resolution: usize,
    rate: usize,
    cuts: u32,
    elapsed: Duration,
    since: Option<Instant>,
    frame: Option<Image>,
    sample: Option<egui::TextureHandle>,
    scroll_home: bool,
    focus_next: bool,
    emit: Option<cometa_core::emit::Handle>,
    in_flight: bool,
}

impl Stream {
    /// Local capture fixture. The caller limits this to a simulator screenshot.
    #[cfg(debug_assertions)]
    pub(crate) fn preview(&mut self, panel: &str) {
        if !matches!(
            panel,
            "stream-live"
                | "stream-cut"
                | "stream-confirm"
                | "stream-finished"
                | "stream-review"
                | "stream-error"
        ) {
            return;
        }
        let now = Instant::now();
        let mut sample = Destination::sample(self.protocol);
        if panel == "stream-error" {
            sample.key.clear();
        }
        self.step = sample.check(self.protocol);
        self.destination = Some(sample);
        if matches!(panel, "stream-review" | "stream-error") {
            return;
        }
        self.start(true, now);
        if panel == "stream-cut" {
            self.interrupt(now);
        } else if matches!(panel, "stream-confirm" | "stream-finished") {
            self.step = Step::Confirm { interrupted: false };
            if panel == "stream-finished" {
                self.confirm(true);
            }
        }
    }

    pub fn set_demo_frame(&mut self, image: Option<Image>) {
        self.frame = image;
    }

    pub fn live(&self) -> bool {
        matches!(self.step, Step::Live | Step::Confirm { interrupted: false })
    }

    pub fn interrupted(&self) -> bool {
        matches!(
            self.step,
            Step::Interrupted | Step::Confirm { interrupted: true }
        )
    }

    pub fn confirming(&self) -> bool {
        matches!(self.step, Step::Confirm { .. })
    }

    pub fn cancel_confirmation(&mut self) {
        if self.confirming() {
            self.confirm(false);
            self.scroll_home = true;
            self.focus_next = true;
        }
    }

    pub fn set_in_flight(&mut self, in_flight: bool) {
        self.in_flight = in_flight;
        if in_flight {
            self.disarm_emit();
        }
    }

    /// Arms a real RTMP publish to 127.0.0.1. Refuses without consent and never
    /// opens a socket for the simulator rehearsal.
    pub fn arm_loopback(
        &mut self,
        consent: bool,
        port: u16,
        app: &str,
        key: &str,
    ) -> Result<(), &'static str> {
        if self.in_flight {
            return Err("in_flight");
        }
        let url = format!("rtmp://127.0.0.1:{port}/{app}");
        let mut req =
            cometa_core::emit::Request::try_url(&url, key, consent).map_err(|e| e.code())?;
        let (width, height, fps) = match self.resolution {
            0 => (1920, 1080, 30),
            1 => (1280, 720, 30),
            _ => (854, 480, 30),
        };
        req.width = width;
        req.height = height;
        req.fps = fps;
        req.bitrate_kbps = [6000, 4000, 2500, 1500][self.rate.min(3)];
        req.hud = self.signal == 1;
        let handle = cometa_core::emit::Handle::start(req).map_err(|e| e.code())?;
        self.disarm_emit();
        self.emit = Some(handle);
        Ok(())
    }

    pub fn submit_rgb(&mut self, rgb: &[u8], width: u32, height: u32) {
        if let Some(emit) = &self.emit {
            emit.push_rgb(rgb, width, height);
        }
    }

    pub fn emit_phase(&self) -> Option<cometa_core::emit::Phase> {
        self.emit.as_ref().map(|emit| emit.phase())
    }

    pub fn emit_metrics(&self) -> Option<cometa_core::emit::Metrics> {
        self.emit.as_ref().map(|emit| emit.metrics())
    }

    pub fn disarm_emit(&mut self) {
        if let Some(emit) = self.emit.take() {
            emit.cancel();
        }
    }

    pub fn leave(&mut self) {
        if self.live() || self.interrupted() {
            cometa_core::logbuf::info("stream", "rehearsal_left");
        }
        self.disarm_emit();
        self.focus_next = false;
        self.frame = None;
        self.destination = None;
        self.step = if self.live() {
            Step::Live
        } else if self.interrupted() {
            Step::Interrupted
        } else {
            Step::Edit
        };
    }

    fn start(&mut self, demo: bool, now: Instant) {
        cometa_core::logbuf::info(
            "stream",
            &format!("rehearsal_started demo={demo} protocol={}", self.protocol),
        );
        if !demo || !matches!(self.step, Step::Ready | Step::Interrupted) {
            return;
        }
        if self.step == Step::Ready {
            self.elapsed = Duration::ZERO;
            self.cuts = 0;
        }
        self.destination = None;
        self.since = Some(now);
        self.step = Step::Live;
    }

    fn interrupt(&mut self, now: Instant) {
        if self.step != Step::Live {
            return;
        }
        if let Some(start) = self.since.take() {
            self.elapsed += now.saturating_duration_since(start);
        }
        self.cuts = self.cuts.saturating_add(1);
        self.step = Step::Interrupted;
    }

    fn confirm(&mut self, end: bool) {
        if let Step::Confirm { interrupted } = self.step {
            if end {
                self.disarm_emit();
            }
            self.step = if end {
                self.since = None;
                self.destination = None;
                Step::Finished
            } else if interrupted {
                Step::Interrupted
            } else {
                Step::Live
            };
        }
    }

    pub fn show(&mut self, ui: &mut Ui, demo: bool) -> bool {
        if self.in_flight {
            self.disarm_emit();
        }
        if matches!(
            self.emit_phase(),
            Some(cometa_core::emit::Phase::Error | cometa_core::emit::Phase::Finished)
        ) {
            self.disarm_emit();
        }
        let _ = self.emit_metrics();
        if !demo && (self.live() || self.interrupted()) {
            *self = Self::default();
        }
        let frame = self.frame.take().filter(|_| demo);
        if self.scroll_home {
            ui.scroll_to_cursor(Some(egui::Align::Min));
            self.scroll_home = false;
        }
        let step = self.step;
        let close = match step {
            Step::Edit => self.editor(ui, frame),
            Step::Check => {
                heading(
                    ui,
                    "Prueba de conexión",
                    NOTICE,
                    "Simulación local",
                    Tone::Info,
                );
                copy(ui, "Comprobando el formato del ejemplo…");
                self.step = match &self.destination {
                    Some(d) => d.check(self.protocol),
                    None => Step::Edit,
                };
                false
            }
            Step::Ready | Step::Live => self.monitor(ui, demo, frame),
            Step::Failed(_) | Step::Interrupted | Step::Confirm { .. } | Step::Finished => {
                self.outcome(ui)
            }
        };
        if close {
            self.leave();
        } else if self.step != step {
            self.scroll_home = true;
            if step != Step::Check {
                self.focus_next = keyboard_activation(ui);
            }
            ui.ctx().request_repaint();
        } else {
            self.focus_next = false;
        }
        close
    }

    fn editor(&mut self, ui: &mut Ui, frame: Option<Image>) -> bool {
        heading(ui, "Emisión de cámara", NOTICE, "Sin emitir", Tone::Quiet);
        columns(ui, 0.5, |ui, left| {
            panel(
                ui,
                layout::STREAM_PANEL_HEIGHT,
                if left { inset(ui) } else { 0 },
                |ui| {
                    if left {
                        group(ui, "radio", "Servidor de destino");
                        let dest = self
                            .destination
                            .get_or_insert_with(|| Destination::sample(self.protocol));
                        let old = self.protocol;
                        segments(ui, "Protocolo", &mut self.protocol, &PROTOCOLS);
                        if old != self.protocol {
                            dest.set_protocol(self.protocol);
                        }
                        gap(ui, 16.);
                        let server = entry(ui, "Servidor", &mut dest.server, false);
                        if self.focus_next {
                            server.request_focus();
                        }
                        gap(ui, 16.);
                        let _ = entry(ui, "Clave de emisión de prueba", &mut dest.key, true);
                        gap(ui, 10.);
                        ui.label(
                            RichText::new(t(if self.protocol == 0 {
                                "Usa solo datos ficticios."
                            } else {
                                "RTMP sin cifrar. Usa solo datos ficticios."
                            }))
                            .font(proportional(FONT_SUB))
                            .color(if self.protocol == 0 { MUT } else { RED }),
                        );
                        gap(ui, 14.);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().interact_size.y = TOUCH_MIN;
                            ui.spacing_mut().item_spacing = vec2(10., 6.);
                            let w = (ui.available_width() - 10.) / 2.;
                            if button(ui, "Usar ejemplo", Kind::Normal, w).clicked() {
                                *dest = Destination::sample(self.protocol);
                            }
                            if button(ui, "Simular fallo", Kind::Normal, w).clicked() {
                                self.step = Step::Failed(
                                    "Fallo simulado. Puedes revisar los datos o repetir la prueba.",
                                );
                            }
                        });
                    } else {
                        self.paint_preview(ui, frame, true);
                        egui::Frame::new().inner_margin(inset(ui)).show(ui, |ui| {
                            segments(ui, "Señal de salida", &mut self.signal, &SIGNALS);
                            gap(ui, 18.);
                            ui.spacing_mut().item_spacing.x = layout::STREAM_HALF_FIELD_GAP;
                            ui.columns(2, |cols| {
                                select(&mut cols[0], "Resolución", &mut self.resolution, &SIZES);
                                select(&mut cols[1], "Tasa de bits", &mut self.rate, &RATES);
                            });
                            gap(ui, 12.);
                            ui.label(
                                RichText::new(t("H.264 · Sin audio · REC independiente"))
                                    .font(proportional(FONT_SUB))
                                    .color(MUT),
                            );
                        });
                    }
                },
            );
        });
        gap(ui, 22.);
        match actions(
            ui,
            "Solo se comprueba el formato local.",
            ICE,
            &[
                ("Cancelar", Kind::Normal),
                ("Probar conexión", Kind::Primary),
            ],
        ) {
            Some(0) => return true,
            Some(1) => self.step = Step::Check,
            _ => {}
        }
        false
    }

    fn publishing(&self) -> bool {
        matches!(
            self.emit_phase(),
            Some(
                cometa_core::emit::Phase::Preparing
                    | cometa_core::emit::Phase::Emitting
                    | cometa_core::emit::Phase::Retrying
                    | cometa_core::emit::Phase::Cut
            )
        )
    }

    fn ready_loopback(&self) -> bool {
        self.destination.as_ref().is_some_and(|dest| {
            !dest.key.is_empty()
                && cometa_core::emit::vet_endpoint(&dest.server)
                    .is_ok_and(|endpoint| endpoint.protocol == cometa_core::emit::Protocol::Rtmp)
        })
    }

    fn arm_from_destination(&mut self) {
        if self.in_flight {
            self.step = Step::Failed("La emisión está desactivada en vuelo. Usa el ensayo local.");
            return;
        }
        let Some(dest) = self.destination.as_mut() else {
            return;
        };
        let server = dest.server.clone();
        let key = dest.key.clone();
        let Ok(endpoint) = cometa_core::emit::vet_endpoint(&server) else {
            return;
        };
        let armed = self.arm_loopback(true, endpoint.port, &endpoint.app, &key);
        if armed.is_ok() {
            // Drop the key from memory only once the emitter accepted it.
            if let Some(dest) = self.destination.as_mut() {
                dest.key.clear();
            }
            let mut bytes = key.into_bytes();
            bytes.fill(0);
        } else {
            self.step =
                Step::Failed("Fallo simulado. Puedes revisar los datos o repetir la prueba.");
        }
    }

    fn monitor(&mut self, ui: &mut Ui, demo: bool, frame: Option<Image>) -> bool {
        let live = self.live();
        let publishing = self.publishing();
        if publishing {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        let (title, status) = if live {
            ("Emisión en directo", "Directo simulado")
        } else if publishing {
            ("Emisión en directo", "Formato correcto")
        } else {
            ("Comprobar la emisión", "Formato correcto")
        };
        heading(ui, title, NOTICE, status, Tone::Ok);
        columns(
            ui,
            layout::STREAM_PREVIEW_COLUMN_WIDTH
                / (layout::STREAM_PREVIEW_COLUMN_WIDTH + layout::STREAM_SUMMARY_COLUMN_WIDTH),
            |ui, left| {
                panel(
                    ui,
                    layout::STREAM_PANEL_HEIGHT,
                    if left { 0 } else { inset(ui) },
                    |ui| {
                        if left {
                            self.paint_preview(ui, frame, false);
                            egui::Frame::new()
                                .inner_margin(if compact(ui) { 12 } else { 20 })
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(t(if frame.is_some() {
                                            "Cámara del simulador"
                                        } else {
                                            "Imagen de ejemplo"
                                        }))
                                        .font(head(face::UI17_SEMI_BOLD.size))
                                        .color(TXT),
                                    );
                                    gap(ui, 8.);
                                    copy(ui, "H.264 · Sin audio · REC independiente");
                                });
                        } else {
                            group(
                                ui,
                                "radio",
                                if live {
                                    "Estado de la señal"
                                } else {
                                    "Señal de salida"
                                },
                            );
                            if live {
                                let time = (self.elapsed
                                    + self.since.map(|v| v.elapsed()).unwrap_or_default())
                                .as_secs();
                                info(
                                    ui,
                                    "Duración",
                                    &format!("{:02}:{:02}", time / 60, time % 60),
                                    GRN,
                                );
                                info(ui, "Cortes simulados", &self.cuts.to_string(), GRN);
                                ui.ctx().request_repaint_after(Duration::from_secs(1));
                            }
                            for (label, value) in [
                                ("Protocolo", PROTOCOLS[self.protocol]),
                                ("Señal", SIGNALS[self.signal]),
                                ("Resolución", SIZES[self.resolution]),
                                ("Tasa de bits", RATES[self.rate]),
                            ] {
                                info(ui, label, value, TXT);
                            }
                            if !live {
                                gap(ui, 12.);
                                note(
                                    ui,
                                    "La emisión no ha comenzado.",
                                    if demo {
                                        "Solo se ha comprobado el formato del ejemplo."
                                    } else {
                                        "Abre el simulador con F9 para iniciar el ensayo."
                                    },
                                );
                            }
                        }
                    },
                );
            },
        );
        gap(ui, 22.);
        if live {
            match focused_actions(
                ui,
                "",
                MUT,
                &[
                    ("Simular corte", Kind::Normal),
                    ("Ver en cabina", Kind::Normal),
                    ("Detener emisión", Kind::Danger),
                ],
                self.focus_next.then_some(1),
            ) {
                Some(0) => self.interrupt(Instant::now()),
                Some(1) => return true,
                Some(2) => self.step = Step::Confirm { interrupted: false },
                _ => {}
            }
        } else if demo {
            match focused_actions(
                ui,
                "Simulación local",
                ICE,
                &[("Editar", Kind::Normal), ("Iniciar emisión", Kind::Primary)],
                self.focus_next.then_some(0),
            ) {
                Some(0) => self.step = Step::Edit,
                Some(1) => self.start(demo, Instant::now()),
                _ => {}
            }
        } else if publishing {
            if focused_actions(
                ui,
                "",
                MUT,
                &[("Detener emisión", Kind::Danger)],
                self.focus_next.then_some(0),
            ) == Some(0)
            {
                self.disarm_emit();
            }
        } else if self.ready_loopback() {
            match focused_actions(
                ui,
                "Simulación local",
                ICE,
                &[("Editar", Kind::Normal), ("Iniciar emisión", Kind::Primary)],
                self.focus_next.then_some(0),
            ) {
                Some(0) => self.step = Step::Edit,
                Some(1) => self.arm_from_destination(),
                _ => {}
            }
        } else {
            match focused_actions(
                ui,
                "Simulación local",
                ICE,
                &[("Editar", Kind::Normal), ("Cerrar", Kind::Normal)],
                self.focus_next.then_some(0),
            ) {
                Some(0) => self.step = Step::Edit,
                Some(1) => return true,
                _ => {}
            }
        }
        false
    }

    fn outcome(&mut self, ui: &mut Ui) -> bool {
        let (title, status, tone, icon, headline, detail, back, next) = match self.step {
            Step::Failed(reason) => (
                "Prueba de conexión",
                "Sin emitir",
                Tone::Danger,
                "wifi-off",
                "No se pudo validar el destino",
                reason,
                "Revisar datos",
                "Probar de nuevo",
            ),
            Step::Interrupted => (
                "Emisión interrumpida",
                "Sin señal",
                Tone::Danger,
                "wifi-off",
                "Corte simulado",
                "Puedes reanudar el ensayo o finalizarlo. REC conserva su estado.",
                "Finalizar",
                "Reconectar",
            ),
            Step::Confirm { interrupted } => (
                "Detener la emisión",
                if interrupted {
                    "Sin señal"
                } else {
                    "Directo simulado"
                },
                if interrupted { Tone::Danger } else { Tone::Ok },
                "radio",
                "¿Terminar el directo simulado?",
                "Esta acción conserva la grabación local y la sesión de cabina.",
                if interrupted {
                    "Volver"
                } else {
                    "Seguir emitiendo"
                },
                "Detener emisión",
            ),
            Step::Finished => (
                "Emisión finalizada",
                "Sin emitir",
                Tone::Info,
                "circle-check",
                "El ensayo ha terminado",
                "La grabación local conserva su estado.",
                "Nueva emisión",
                "Volver a la cabina",
            ),
            _ => return false,
        };
        heading(ui, title, NOTICE, status, tone);
        let mut close = false;
        panel(ui, layout::STREAM_PANEL_HEIGHT, 24, |ui| {
            ui.vertical_centered(|ui| {
                gap(ui, 30.);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(72.), Sense::hover());
                let (fill, _, fg) = tone.colors();
                ui.painter().circle_filled(r.center(), 36., fill);
                widgets::icon(ui.painter(), icon, r.center(), 34., fg);
                gap(ui, 26.);
                ui.label(RichText::new(t(headline)).font(head(FONT_KPI)).color(TXT));
                gap(ui, 20.);
                copy(ui, detail);
                gap(ui, 50.);
                let primary = if matches!(self.step, Step::Confirm { .. }) {
                    Kind::Danger
                } else {
                    Kind::Primary
                };
                let w = ui.available_width().min(480.);
                ui.allocate_ui_with_layout(
                    vec2(w, 48.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let default =
                            usize::from(matches!(self.step, Step::Interrupted | Step::Finished));
                        let chosen = focused_actions(
                            ui,
                            "",
                            MUT,
                            &[(back, Kind::Normal), (next, primary)],
                            self.focus_next.then_some(default),
                        );
                        let Some(idx) = chosen else {
                            return;
                        };
                        let forward = idx == 1;
                        match self.step {
                            Step::Failed(_) => {
                                self.step = if forward { Step::Check } else { Step::Edit }
                            }
                            Step::Interrupted => {
                                if forward {
                                    self.start(true, Instant::now())
                                } else {
                                    self.step = Step::Confirm { interrupted: true }
                                }
                            }
                            Step::Confirm { .. } => self.confirm(forward),
                            Step::Finished => {
                                if forward {
                                    close = true
                                } else {
                                    self.step = Step::Edit
                                }
                            }
                            _ => {}
                        }
                    },
                );
            });
        });
        close
    }

    fn paint_preview(&mut self, ui: &mut Ui, frame: Option<Image>, small: bool) {
        let w = ui.available_width();
        let h = if small {
            (w * layout::STREAM_SETUP_PREVIEW_HEIGHT / layout::STREAM_SETUP_PREVIEW_WIDTH)
                .min(layout::STREAM_SETUP_PREVIEW_HEIGHT)
        } else {
            (w * 9. / 16.).min(layout::STREAM_PREVIEW_HEIGHT)
        };
        let (r, response) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let label = if frame.is_none() {
            "Imagen de ejemplo"
        } else if self.live() {
            "Directo simulado"
        } else {
            "Vista previa"
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t(label)));
        if !ui.is_rect_visible(r) {
            return;
        }
        let painter = ui.painter_at(r);
        painter.rect_filled(r, RADIUS_PANEL, CHROME);
        let source = frame.or_else(|| {
            if self.sample.is_none() {
                let rgb = image::load_from_memory(include_bytes!("../assets/grafito/Embalse.jpg"))
                    .ok()?
                    .to_rgb8();
                self.submit_rgb(rgb.as_raw(), rgb.width(), rgb.height());
                let color = egui::ColorImage::from_rgb(
                    [rgb.width() as usize, rgb.height() as usize],
                    rgb.as_raw(),
                );
                self.sample = Some(ui.ctx().load_texture(
                    "sample-output",
                    color,
                    egui::TextureOptions::LINEAR,
                ));
            }
            self.sample
                .as_ref()
                .map(|tex| (tex.id(), tex.resolution_vec2()))
        });
        if let Some((id, size)) = source {
            let ratio = (w / size.x).max(h / size.y);
            let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), r.size() / (size * ratio));
            egui::Image::new((id, size))
                .uv(uv)
                .corner_radius(RADIUS_PANEL as f32)
                .paint_at(ui, r);
        }
        let fg = if self.live() { GRN } else { TXT };
        let galley = painter.layout_no_wrap(t(label).to_owned(), head(FONT_BODY), fg);
        let badge = Rect::from_min_size(r.min + vec2(12., 12.), galley.size() + vec2(22., 14.));
        painter.rect_filled(badge, RADIUS, CHROME);
        painter.galley(badge.min + vec2(11., 7.), galley, fg);
        if self.signal == 1 {
            let center = r.center();
            for stroke in [Stroke::new(4., CHROME), Stroke::new(2., TXT)] {
                painter.line_segment([center - vec2(34., 0.), center - vec2(7., 0.)], stroke);
                painter.line_segment([center + vec2(7., 0.), center + vec2(34., 0.)], stroke);
                painter.circle_stroke(center, 5., stroke);
            }
            let plate = Rect::from_min_size(r.right_bottom() - vec2(96., 43.), vec2(84., 31.));
            painter.rect_filled(plate, RADIUS, CHROME);
            painter.text(
                plate.center(),
                Align2::CENTER_CENTER,
                "DEMO",
                mono_bold(face::DATA14_BOLD.size),
                ICE,
            );
        }
    }
}

fn info(ui: &mut Ui, label: &str, value: &str, fg: Color32) {
    let h = if compact(ui) { 34. } else { 45. };
    let text = t(value);
    let value_width = ui
        .painter()
        .layout_no_wrap(text.into(), head(face::UI15_SEMI_BOLD.size), fg)
        .size()
        .x;
    let label_width = ui
        .painter()
        .layout_no_wrap(t(label).into(), proportional(face::UI15_REGULAR.size), MUT)
        .size()
        .x;
    if value_width + label_width + 16. > ui.available_width() {
        copy(ui, label);
        ui.label(
            RichText::new(text)
                .font(head(face::UI15_SEMI_BOLD.size))
                .color(fg),
        );
    } else {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), h),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                copy(ui, label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(text)
                            .font(head(face::UI15_SEMI_BOLD.size))
                            .color(fg),
                    );
                });
            },
        );
    }
    ui.separator();
}

fn entry(ui: &mut Ui, label: &str, text: &mut String, password: bool) -> egui::Response {
    let id = caption(ui, label);
    let mut field = egui::TextEdit::singleline(text)
        .id_salt(label)
        .char_limit(320)
        .password(password)
        .font(proportional(face::UI15_REGULAR.size))
        .desired_width(ui.available_width())
        .min_size(vec2(
            0.,
            if compact(ui) {
                TOUCH_MIN
            } else {
                layout::STREAM_FIELD_HEIGHT
            },
        ))
        .align(Align2::LEFT_CENTER)
        .margin(egui::Margin::symmetric(10, 0))
        .show(ui);
    // egui's password mask hides the visible text but doesn't clear edit history.
    // Drop undo snapshots on each frame to prevent resurrection on a later visit.
    field.state.clear_undoer();
    field.state.store(ui.ctx(), field.response.id);
    field.response.response.labelled_by(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::checks::Canvas;

    #[test]
    fn only_a_separate_key_and_a_mock_endpoint_can_pass_the_format_check() {
        let mut dest = Destination::sample(0);
        assert!(dest.check(0) == Step::Ready);
        dest.set_protocol(1);
        assert!(dest.server.starts_with("rtmp://"));
        assert!(dest.check(1) == Step::Ready);
        assert!(dest.check(0) != Step::Ready);
        for address in [
            "rtmps://real.invalid/live",
            "rtmps://stream.example/live?key=sample",
            "rtmps://stream.example/live/fake-key",
            "rtmps://stream.example/live#key",
            "rtmps://username:secret@stream.example/live",
            "rtmps://.example/live",
            "rtmps://stream.example:0/live",
            "rtmps://stream.example:99999/live",
            "rtmps://stream.example/",
            "rtmps://stream.example/live%2Fsample",
            "rtmp://stream.example/live",
        ] {
            dest.server = address.into();
            assert!(matches!(dest.check(0), Step::Failed(_)));
        }
        dest.server = "rtmps://stream.example:443/live".into();
        assert!(dest.check(0) == Step::Ready);
        dest.key.clear();
        assert!(matches!(dest.check(0), Step::Failed(_)));
    }

    #[test]
    fn start_requires_a_review_and_simulator_and_never_resurrects_inputs() {
        let now = Instant::now();
        let mut stream = Stream {
            destination: Some(Destination::sample(0)),
            ..Default::default()
        };
        stream.start(true, now);
        assert!(!stream.live());
        stream.step = Step::Ready;
        stream.start(false, now);
        assert!(!stream.live());
        stream.start(true, now);
        assert!(stream.live() && stream.destination.is_none());
        stream.leave();
        assert!(stream.live());
        stream.interrupt(now + Duration::from_secs(8));
        stream.leave();
        assert!(stream.interrupted());
        stream.start(true, now + Duration::from_secs(90));
        stream.interrupt(now + Duration::from_secs(92));
        assert_eq!(stream.cuts, 2);
        assert_eq!(stream.elapsed, Duration::from_secs(10));
        stream.step = Step::Confirm { interrupted: true };
        assert!(stream.confirming());
        stream.cancel_confirmation();
        assert!(stream.interrupted() && !stream.confirming());
        stream.step = Step::Confirm { interrupted: true };
        stream.confirm(true);
        assert!(!stream.live() && !stream.interrupted());
    }

    #[test]
    fn masked_field_keeps_no_undo_history() {
        let canvas = Canvas::new(732.);
        let mut sample = String::from("sample-protected");
        let text = canvas.render(vec![], |ui| {
            let response = entry(ui, "Clave de emisión de prueba", &mut sample, true);
            let state = egui::TextEdit::load_state(ui.ctx(), response.id).unwrap();
            let baseline = (egui::text::CCursorRange::default(), String::new());
            assert!(!state.undoer().has_undo(&baseline));
            assert!(!state.undoer().is_in_flux());
        });
        assert!(!text.iter().any(|(s, _)| s.contains(&sample)));
    }

    #[test]
    fn confirmation_needs_a_new_key_press_and_favors_continuing() {
        use egui::{Event, Key, Modifiers};
        let canvas = Canvas::new(732.);
        let mut stream = Stream {
            step: Step::Confirm { interrupted: false },
            focus_next: true,
            ..Default::default()
        };
        let key = |stream: &mut Stream, key: Key, shift: bool, repeat: bool| {
            let events = [true, false].map(|pressed| Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: pressed && repeat,
                modifiers: if shift {
                    Modifiers::SHIFT
                } else {
                    Modifiers::NONE
                },
            });
            canvas.render(events.into(), |ui| {
                stream.show(ui, true);
            });
            canvas.render(vec![], |ui| {
                stream.show(ui, true);
            });
        };
        // egui identifies a repeat from its own pressed-key set. Hold Enter
        // through a focus change before sending the second key-down event.
        canvas.render(
            vec![Event::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            |ui| {
                stream.show(ui, true);
            },
        );
        key(&mut stream, Key::Tab, false, false);
        key(&mut stream, Key::Enter, false, true);
        assert!(matches!(stream.step, Step::Confirm { .. }));
        key(&mut stream, Key::Tab, true, false);
        key(&mut stream, Key::Enter, false, false);
        assert!(stream.step == Step::Live);
        key(&mut stream, Key::Tab, false, false);
        key(&mut stream, Key::Enter, false, false);
        assert!(matches!(stream.step, Step::Confirm { .. }));
        key(&mut stream, Key::Tab, false, false);
        key(&mut stream, Key::Enter, false, false);
        assert!(stream.step == Step::Finished);
        stream.cancel_confirmation();
        assert!(stream.step == Step::Finished);
    }

    #[test]
    fn real_buttons_drive_the_local_rehearsal_at_both_widths() {
        for width in [998., 732.] {
            let canvas = Canvas::new(width);
            let mut stream = Stream::default();
            let click = |stream: &mut Stream, label: &str| {
                canvas.click(label, |ui| {
                    stream.show(ui, true);
                });
            };
            let labels = canvas.render(vec![], |ui| {
                stream.show(ui, true);
            });
            assert!(!labels.iter().any(|(s, _)| s.contains("cometa-demo")));
            click(&mut stream, "RTMP");
            click(&mut stream, "Con indicadores");
            assert_eq!((stream.protocol, stream.signal), (1, 1));
            click(&mut stream, "Simular fallo");
            assert!(matches!(stream.step, Step::Failed(_)));
            click(&mut stream, "Revisar datos");
            assert!(stream.destination.is_some());
            click(&mut stream, "Probar conexión");
            canvas.render(vec![], |ui| {
                stream.show(ui, true);
            });
            assert!(stream.step == Step::Ready && !stream.live());
            click(&mut stream, "Iniciar emisión");
            assert!(stream.live() && stream.destination.is_none());
            click(&mut stream, "Simular corte");
            assert!(stream.interrupted());
            click(&mut stream, "Reconectar");
            assert!(stream.live());
            click(&mut stream, "Detener emisión");
            assert!(matches!(stream.step, Step::Confirm { .. }) && stream.live());
            click(&mut stream, "Seguir emitiendo");
            assert!(stream.step == Step::Live);
            click(&mut stream, "Detener emisión");
            click(&mut stream, "Detener emisión");
            assert!(stream.step == Step::Finished);
            click(&mut stream, "Nueva emisión");
            assert!(stream.step == Step::Edit);
            click(&mut stream, "Cancelar");
            assert!(stream.destination.is_none());
        }
    }

    #[test]
    fn loopback_without_consent_stays_on_the_rehearsal() {
        let mut stream = Stream::default();
        let err = stream.arm_loopback(false, 1935, "live", "pilot-secret-value");
        assert_eq!(err, Err("needs_consent"));
        assert!(stream.emit_phase().is_none());
        assert!(!stream.live());
        stream.submit_rgb(&[], 0, 0);
    }

    #[test]
    fn flight_blocks_loopback_publishing() {
        let mut stream = Stream::default();
        stream.set_in_flight(true);
        let err = stream.arm_loopback(true, 1935, "live", "pilot-secret-value");
        assert_eq!(err, Err("in_flight"));
        assert!(stream.emit_phase().is_none());
        stream.set_in_flight(false);
        assert!(stream
            .arm_loopback(false, 1935, "live", "pilot-secret-value")
            .is_err());
    }
}
