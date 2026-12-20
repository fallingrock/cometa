//! Menú de la cabina. Navegación y cabecera fijas, contenido por pestaña.
//! La navegación y las acciones de vuelo siguen accesibles al desplazar cada página.

use cometa_core::llm::ChatRole;
mod shell;
use crate::missions_ui::charts::replay;
mod instruments;
use cometa_core::video::RgbFrame;
use egui::{Align2, CornerRadius, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2};
use shell::pair;
#[cfg(test)]
use shell::tab_button;
pub(crate) use shell::{heading, panel};
pub(crate) use shell::{show, tabs};
use std::sync::{Arc, Mutex};

use crate::app::CometaApp;
use crate::controller::ConnectKind;
use crate::format;
use crate::theme::{space, *};
use crate::widgets::{self, lock, Kind};
use cometa_core::session::Stage;

/// ASISTENTE (AJUSTES): estado del listado remoto de modelos. El fetch corre
/// en un hilo con runtime tokio propio (mismo patrón que el chat): la UI solo
/// lee el Mutex y si falla cae al input manual — nunca un bloqueo duro.
#[derive(Default)]
pub struct LlmModelsState {
    /// Modelos ordenados del proveedor actual; vacío si no cargó o falló.
    pub models: Arc<Mutex<Vec<String>>>,
    /// Una petición en curso (evita lanzar hilos por frame).
    pub loading: Arc<std::sync::atomic::AtomicBool>,
    /// Proveedor del último intento (recargar solo al cambiar de proveedor).
    pub fetched_for: Arc<Mutex<Option<cometa_core::settings::LlmProvider>>>,
    /// Último error del listado ("no pude listar: comprueba la key").
    pub error: Arc<Mutex<Option<String>>>,
    /// A refetch arrived while a request was in flight; rerun on completion.
    pub rerun: Arc<std::sync::atomic::AtomicBool>,
}

impl LlmModelsState {
    /// Lanza el listado si toca (proveedor nuevo o aún sin intento) y no hay
    /// otro en curso. El resultado llega al Mutex; la UI se entera por frame.
    pub fn ensure_fetched(&self, provider: cometa_core::settings::LlmProvider, key_env: &str) {
        if *lock(&self.fetched_for) == Some(provider)
            || self.loading.load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        if self
            .loading
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let models = self.models.clone();
        let error = self.error.clone();
        let fetched_for = self.fetched_for.clone();
        let loading = self.loading.clone();
        let rerun = self.rerun.clone();
        let key_env = key_env.to_string();
        // Copias para el camino de error del spawn (las originales se mueven
        // al hilo). Sin esto `loading` se quedaba true para siempre.
        let loading_err = self.loading.clone();
        let error_err = self.error.clone();
        let fetched_for_err = self.fetched_for.clone();
        let provider_err = provider;
        std::thread::Builder::new()
            .name("cometa-llm-models".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        *lock(&error) = Some(format!("No pude arrancar el listado: {e}"));
                        *lock(&fetched_for) = Some(provider);
                        loading.store(false, std::sync::atomic::Ordering::Relaxed);
                        return;
                    }
                };
                let res = rt.block_on(cometa_core::llm::list_models(provider, &key_env));
                match res {
                    Ok(list) => {
                        *lock(&models) = list;
                        *lock(&error) = None;
                    }
                    Err(e) => {
                        lock(&models).clear();
                        *lock(&error) = Some(e);
                    }
                }
                let pending = rerun.swap(false, std::sync::atomic::Ordering::Relaxed);
                *lock(&fetched_for) = if pending { None } else { Some(provider) };
                loading.store(false, std::sync::atomic::Ordering::Relaxed);
            })
            .map_err(|e| {
                // Sin esto, `loading` se quedaba true y RECARGAR deshabilitado
                // para siempre ("listando modelos…" eterno).
                loading_err.store(false, std::sync::atomic::Ordering::Relaxed);
                *lock(&fetched_for_err) = Some(provider_err);
                *lock(&error_err) = Some(format!("No pude arrancar el listado: {e}"));
            })
            .ok();
    }

    /// Fuerza otra pasada (botón "recargar lista").
    pub fn refetch(&self, provider: cometa_core::settings::LlmProvider, key_env: &str) {
        *lock(&self.fetched_for) = None;
        if self.loading.load(std::sync::atomic::Ordering::Relaxed) {
            self.rerun.store(true, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        self.ensure_fetched(provider, key_env);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Tab {
    #[default]
    Connection,
    Settings,
    Log,
    Replay,
    Pad,
    Fauna,
    Assistant,
    Autopilot,
}

impl Tab {
    #[allow(dead_code)] // la UI y las teclas usan NAV; ALL sobrevive por compatibilidad
    pub(crate) const ALL: [Tab; 7] = [
        Tab::Connection,
        Tab::Settings,
        Tab::Log,
        Tab::Replay,
        Tab::Pad,
        Tab::Fauna,
        Tab::Assistant,
    ];

    /// Fuente única del orden visual, la cruceta y los atajos F1…F7.
    pub(crate) const NAV: [Tab; 7] = [
        Tab::Connection,
        Tab::Fauna,
        Tab::Log,
        Tab::Replay,
        Tab::Pad,
        Tab::Assistant,
        Tab::Settings,
    ];

    /// Las primeras siete teclas siguen en NAV. F8 y F9 son vídeo y simulador.
    const SIDEBAR: [Tab; 8] = [
        Self::NAV[0],
        Self::NAV[1],
        Self::NAV[2],
        Self::NAV[3],
        Self::NAV[4],
        Self::NAV[5],
        Self::NAV[6],
        Tab::Autopilot,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Connection => "Conexión",
            Tab::Settings => "Ajustes",
            Tab::Log => "Registro",
            Tab::Replay => "Misiones",
            Tab::Pad => "Mando",
            Tab::Fauna => "Visión",
            Tab::Assistant => "Asistente",
            Tab::Autopilot => "Autopilot",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Connection => "link",
            Self::Fauna => "vision",
            Self::Log => "log",
            Self::Replay => "replay",
            Self::Pad => "pad",
            Self::Settings => "settings",
            Self::Assistant => "chat",
            Self::Autopilot => "orbit",
        }
    }

    pub fn group(self) -> &'static str {
        match self {
            Tab::Connection | Tab::Fauna => "Operar",
            Tab::Log | Tab::Replay => "Revisar",
            Tab::Pad | Tab::Settings | Tab::Assistant | Tab::Autopilot => "Controles",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::SIDEBAR.iter().position(|&t| t == self).unwrap_or(0);
        Self::SIDEBAR[(i + 1) % Self::SIDEBAR.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::SIDEBAR.iter().position(|&t| t == self).unwrap_or(0);
        Self::SIDEBAR[(i + Self::SIDEBAR.len() - 1) % Self::SIDEBAR.len()]
    }

    /// Tecla de función que abre esta pestaña (1..7); None = pestaña sin F-key.
    /// Tecla F de la pestaña = su POSICIÓN EN LA NAV VISUAL (`NAV`), no el
    /// orden del enum. Antes la nav se pintaba con `NAV` y las teclas salían
    /// de `ALL`: F5 abría REPLAY pero el botón de F5 era MANDO.
    pub fn fkey(self) -> Option<u8> {
        if self == Self::Autopilot {
            return Some(10);
        }
        let i = Self::NAV.iter().position(|&t| t == self)?;
        Some((i + 1) as u8)
    }

    /// Pestaña que abre la tecla Fn (1..7), en el orden de la nav.
    pub fn from_fkey(n: u8) -> Self {
        if n == 10 {
            return Self::Autopilot;
        }
        Self::NAV
            .get((n.clamp(1, 7) - 1) as usize)
            .copied()
            .unwrap_or_default()
    }

    /// Subtítulo de la tabbar: la F-key a secas («F1»); todas las pestañas
    /// están en el ciclo de atajos, así que siempre hay una.
    pub fn hint_fkey(self) -> String {
        format!("F{}", self.fkey().unwrap_or_default())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFilter {
    #[default]
    All,
    Info,
    Warn,
    Error,
}

impl LogFilter {
    fn min_level(self) -> cometa_core::logbuf::Level {
        use cometa_core::logbuf::Level;
        match self {
            LogFilter::All => Level::Debug,
            LogFilter::Info => Level::Info,
            LogFilter::Warn => Level::Warn,
            LogFilter::Error => Level::Error,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    Flight,
    Safety,
    Zones,
    Video,
    Practice,
    Links,
    System,
    Keys,
    Stream,
}

impl SettingsPage {
    const PAGES: [(&'static str, Option<Self>); 9] = [
        ("Vuelo", Some(Self::Flight)),
        ("Seguridad", Some(Self::Safety)),
        ("Zonas UAS", Some(Self::Zones)),
        ("Vídeo", Some(Self::Video)),
        ("Práctica", Some(Self::Practice)),
        ("Enlaces", Some(Self::Links)),
        ("Atajos", Some(Self::Keys)),
        ("Emisión", Some(Self::Stream)),
        ("Sistema", Some(Self::System)),
    ];
    fn label(self) -> &'static str {
        Self::PAGES
            .iter()
            .find(|(_, page)| *page == Some(self))
            .map_or("", |(label, _)| label)
    }
}

type SettingsGroup = (SettingsPage, &'static str, fn(&mut CometaApp, &mut Ui));

// ---------------------------------------------------------------------------
// CONEXIÓN
// ---------------------------------------------------------------------------

fn connection_mavlink(app: &mut CometaApp, ui: &mut Ui) {
    heading(
        ui,
        "MAVLink",
        "Telemetría. El mando no está validado en banco.",
    );
    panel(ui, |ui| {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "El GCS envía primero por udpout. El heartbeat del puente (componente 68) no es el vehículo.",
            ))
            .font(proportional(FONT_BODY))
            .color(TXT),
        );
        ui.add_space(SPACE_2);
        ui.label(
            egui::RichText::new(crate::i18n::t("udpin queda para SITL y uso avanzado."))
                .font(proportional(FONT_BODY))
                .color(MUT),
        );
        ui.add_space(SPACE_2);
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Sin validación de banco. Quitar SEGURO no arma ni despega.",
            ))
            .font(proportional(FONT_BODY))
            .color(AMB),
        );
        ui.add_space(SPACE_2);
        ui.label(
            egui::RichText::new(crate::i18n::t("IP del puente"))
                .font(medium(FONT_BODY))
                .color(TXT),
        );
        widgets::text_field(
            ui,
            &mut app.dronebridge_host,
            "10.0.0.8",
            ui.available_width(),
        );
        let host_ok = format::bridge_host_ok(&app.dronebridge_host);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if widgets::pill_button(ui, "DroneBridge · udpout :14550", Kind::Normal, host_ok)
                .clicked()
            {
                if let Some(endpoint) = format::dronebridge_endpoint(&app.dronebridge_host) {
                    app.mavlink_endpoint = endpoint;
                    app.controller
                        .log
                        .info("[ui] mavlink_preset kind=dronebridge transport=udpout port=14550");
                }
            }
            if widgets::pill_button(ui, "SITL UDP · 14550", Kind::Normal, true).clicked() {
                app.mavlink_endpoint = "udpin:0.0.0.0:14550".into();
                app.controller
                    .log
                    .info("[ui] mavlink_preset kind=sitl transport=udpin port=14550");
            }
        });
        ui.add_space(SPACE_2);
        widgets::text_field(
            ui,
            &mut app.mavlink_endpoint,
            "udpin:0.0.0.0:14550",
            ui.available_width(),
        );
        let profile_line = match format::mavlink_profile(&app.mavlink_endpoint) {
            format::MavlinkProfile::DroneBridge => "Preset DroneBridge · udpout puerto 14550",
            format::MavlinkProfile::Sitl => "SITL · udpin",
            format::MavlinkProfile::Unvalidated => "Perfil sin validar: SEGURO y sin control.",
        };
        ui.add_space(SPACE_2);
        ui.label(
            egui::RichText::new(crate::i18n::t(profile_line))
                .font(medium(FONT_BODY))
                .color(
                    if matches!(
                        format::mavlink_profile(&app.mavlink_endpoint),
                        format::MavlinkProfile::Unvalidated
                    ) {
                        AMB
                    } else {
                        ICE
                    },
                ),
        );
        if format::mavlink_profile(&app.mavlink_endpoint) == format::MavlinkProfile::DroneBridge
            && !format::mavlink_vehicle_live(&app.snapshot)
        {
            ui.label(
                egui::RichText::new(crate::i18n::t("Esperando el vehículo, no el puente."))
                    .font(proportional(FONT_BODY))
                    .color(MUT),
            );
        }
        if let Some(hold) = format::mavlink_leave_safe(
            &app.mavlink_endpoint,
            app.controller.link_capabilities,
            &app.snapshot,
        )
        .err()
        .filter(|_| app.snapshot.method == "mavlink" && app.dry)
        {
            ui.label(
                egui::RichText::new(crate::i18n::t(hold.message()))
                    .font(proportional(FONT_BODY))
                    .color(AMB),
            );
        }
        if format::neutral_hold_visible(&app.snapshot) {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Centra sticks y suelta botones (0,25 s de neutro)",
                ))
                .font(proportional(FONT_BODY))
                .color(AMB),
            );
        }
        ui.add_space(SPACE_2);
        let linked = matches!(
            app.snapshot.stage,
            Stage::Live | Stage::Init | Stage::Engaging | Stage::Connecting
        );
        if linked {
            if widgets::touch(
                ui,
                Vec2::new(ui.available_width(), CONTROL_H_LG),
                "DESCONECTAR",
                "cierra el enlace MAVLink",
                Kind::Ghost,
                FONT_BODY,
                0.0,
                true,
            )
            .clicked()
            {
                app.disconnect();
            }
        } else if widgets::touch(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H_LG),
            "CONECTAR MAVLINK",
            "ArduPilot y PX4 en desarrollo",
            Kind::Primary,
            FONT_BODY,
            0.0,
            !app.mavlink_endpoint.trim().is_empty(),
        )
        .clicked()
        {
            app.connect(ConnectKind::Mavlink {
                endpoint: app.mavlink_endpoint.trim().to_string(),
            });
        }
    });
}

fn mavlink_safe_row(app: &mut CometaApp, ui: &mut Ui) {
    let hold = format::mavlink_leave_safe(
        &app.mavlink_endpoint,
        app.controller.link_capabilities,
        &app.snapshot,
    )
    .err();
    if let Some(hold) = hold.filter(|_| app.dry) {
        ui.label(
            egui::RichText::new(crate::i18n::t(hold.message()))
                .font(medium(FONT_BODY))
                .color(AMB),
        );
    } else if let Some(v) = widgets::switch(
        ui,
        "Modo seguro",
        "Sin validación de banco. Quitar SEGURO no arma ni despega.",
        app.dry,
    ) {
        app.request_dry(v);
    }
    if format::neutral_hold_visible(&app.snapshot) {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Centra sticks y suelta botones (0,25 s de neutro)",
            ))
            .font(proportional(FONT_BODY))
            .color(AMB),
        );
    }
    if format::mavlink_profile(&app.mavlink_endpoint) == format::MavlinkProfile::DroneBridge
        && !format::mavlink_vehicle_live(&app.snapshot)
    {
        ui.label(
            egui::RichText::new(crate::i18n::t("Esperando el vehículo, no el puente."))
                .font(proportional(FONT_BODY))
                .color(MUT),
        );
    }
}

fn connection(app: &mut CometaApp, ui: &mut Ui) {
    // In the demo there is nothing to connect: its own controls, the way out first.
    if app.demo.is_some() {
        heading(
            ui,
            if app.clip_hides_instruments() {
                "Modo demo"
            } else {
                "Simulador"
            },
            "Sesión simulada, sin dron real",
        );
        panel(ui, |ui| settings_demo(app, ui));
        // Use the existing simulator texture. No additional decoder or capture.
        if let Some((id, size)) = app.video_image().filter(|(_, s)| s.x > 0. && s.y > 0.) {
            let room = (ui.clip_rect().bottom() - ui.next_widget_position().y - SPACE_3).max(150.);
            let scale = (ui.available_width() / size.x).min(room / size.y);
            let (r, response) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), size.y * scale),
                Sense::click(),
            );
            ui.painter().rect_filled(r, CornerRadius::same(RADIUS), G0);
            ui.painter().image(
                id,
                Rect::from_center_size(r.center(), size * scale),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                egui::Color32::WHITE,
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    ui.is_enabled(),
                    crate::i18n::t("Cerrar"),
                )
            });
            if response.has_focus() {
                ui.painter()
                    .rect_stroke(r, RADIUS, Stroke::new(3., ACCENT), StrokeKind::Inside);
            }
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::t("Cerrar"))
                .clicked()
            {
                app.menu_open = false;
            }
        }
        return;
    }
    let (title, tone, text) = format::connection_summary(
        Some(&app.snapshot),
        &app.banner_stage,
        &app.banner_text,
        app.video_live,
        app.fps,
    );
    if app.connect_brand == "dji"
        && crate::lab::suggest(app)
        && widgets::pill_button(
            ui,
            "Equipo USB detectado · Revisar en BETAFPV",
            Kind::Warn,
            true,
        )
        .clicked()
    {
        app.show_betafpv_equipment();
    }
    if app.connect_brand == "betafpv" {
        heading(
            ui,
            "Meteor75 Pro P1",
            "Perfil experimental · Vídeo y mando independientes. Pendiente de validación física.",
        );
        ui.add_space(SPACE_2);
        if let Some(page) = widgets::segmented_sized(
            ui,
            &[("Equipo".into(), false), ("Laboratorio".into(), true)],
            app.lab.open,
            156.,
            CONTROL_H_SM,
        ) {
            app.lab.open = page;
        }
        ui.add_space(SPACE_2);
        if app.lab.open {
            crate::lab::show(app, ui);
            return;
        }
        panel(ui, |ui| settings_capture(app, ui));
        panel(ui, |ui| settings_elrs(app, ui));
        return;
    }
    if app.connect_brand == "betaflight" {
        crate::banco::show(app, ui);
        return;
    }
    if app.connect_brand == "mavlink" {
        connection_mavlink(app, ui);
        return;
    }
    use crate::i18n::t;
    let busy = app.controller.busy();
    let linked = !matches!(
        app.snapshot.stage,
        Stage::Idle | Stage::Error | Stage::Disconnected
    );
    let compact = ui.available_width() < 850.;
    heading(
        ui,
        "Bluetooth y Wi-Fi",
        "Conexión automática para vídeo y control.",
    );
    let checks = format::checklist_items(Some(&app.snapshot), &app.banner_stage);
    pair(
        app,
        ui,
        |app, ui| {
            ui.vertical_centered(|ui| {
                let side = if compact { 90. } else { 157. };
                // The idle state has no status paragraph. Centre its indicator
                // in the height occupied by the checklist at both breakpoints.
                let extra = if title == "SIN ENLACE" {
                    if compact {
                        36.
                    } else {
                        46.
                    }
                } else {
                    0.
                };
                let (r, _) = ui.allocate_exact_size(Vec2::new(side, side + extra), Sense::hover());
                let p = ui.painter();
                for f in [0.48, 0.37, 0.28] {
                    p.circle_stroke(
                        r.center(),
                        side * f,
                        Stroke::new(1., if busy { ICE_LINE } else { EDGE }),
                    );
                }
                p.circle(
                    r.center(),
                    side * 0.21,
                    if busy { ICE_BG } else { G4 },
                    Stroke::new(1., LINE),
                );
                widgets::icon(
                    p,
                    "bluetooth",
                    r.center(),
                    side * 0.22,
                    if busy { ICE } else { TXT },
                );
                ui.label(
                    egui::RichText::new("DJI Neo")
                        .font(head(crate::theme::FONT_HEADING))
                        .color(TXT),
                );
                ui.label(
                    egui::RichText::new(crate::i18n::text(&title))
                        .font(head(FONT_SUB))
                        .color(tone.fg()),
                );
                if title != "SIN ENLACE" {
                    ui.label(
                        egui::RichText::new(crate::i18n::text(&text))
                            .font(proportional(crate::theme::FONT_BODY))
                            .color(MUT),
                    );
                }
                if !linked && !busy {
                    if widgets::touch(
                        ui,
                        Vec2::new(ui.available_width().min(326.), 48.),
                        "Buscar dron",
                        "",
                        Kind::Primary,
                        15.,
                        0.,
                        true,
                    )
                    .on_hover_text(t("empareja y lee la Wi-Fi del dron"))
                    .clicked()
                    {
                        app.connect(ConnectKind::Ble);
                    }
                } else {
                    if busy {
                        ui.spinner();
                    }
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                        if widgets::touch(
                            ui,
                            Vec2::new(w, TOUCH_MIN),
                            if busy { "CANCELAR" } else { "DESCONECTAR" },
                            "",
                            Kind::Normal,
                            FONT_BODY,
                            0.,
                            linked || busy,
                        )
                        .clicked()
                        {
                            app.disconnect();
                        }
                        if widgets::touch(
                            ui,
                            Vec2::new(w, TOUCH_MIN),
                            "REEMPAREJAR",
                            "",
                            Kind::Ghost,
                            FONT_BODY,
                            0.,
                            linked && !busy,
                        )
                        .on_hover_text(t("vuelve a pedir el botón del Neo"))
                        .clicked()
                        {
                            app.repair_ble();
                        }
                    });
                }
            });
        },
        |_, ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.label(
                egui::RichText::new(t("Comprobaciones"))
                    .font(head(crate::theme::FONT_LEAD))
                    .color(TXT),
            );
            ui.add_space(if compact { 6. } else { 14. });
            for (label, state) in &checks {
                let (glyph, ink) = match state {
                    format::CheckState::Info => ("info", MUT),
                    format::CheckState::Ok => ("circle-check", GRN),
                    format::CheckState::Pending => ("ring", DIM),
                    format::CheckState::Warn => ("alert", RED_HI),
                };
                let (r, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), if compact { 32. } else { 42. }),
                    Sense::hover(),
                );
                let p = ui.painter_at(r);
                p.hline(r.x_range(), r.top(), Stroke::new(1., G2));
                if !crate::brand::glyph(&p, glyph, r.left_center() + Vec2::new(10., 0.), 18., ink) {
                    widgets::icon(&p, glyph, r.left_center() + Vec2::new(10., 0.), 18., ink);
                }
                let font = if compact {
                    medium(crate::theme::FONT_BADGE)
                } else {
                    medium(crate::theme::FONT_FIELD)
                };
                let title = crate::i18n::text(label);
                let visible = elide(ui, &title, &font, r.width() - 32.);
                if title != visible {
                    ui.interact(r, ui.scope_id().with(label), Sense::hover())
                        .on_hover_text(title);
                }
                p.text(
                    r.left_center() + Vec2::new(32., 0.),
                    Align2::LEFT_CENTER,
                    visible,
                    font,
                    ink,
                );
            }
        },
    );
    panel(ui, |ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        egui::CollapsingHeader::new(crate::i18n::t("Conexión manual (Wi-Fi)"))
            .default_open(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("SSID"))
                            .font(proportional(FONT_LABEL))
                            .color(MUT),
                    );
                    widgets::text_field_ex(
                        ui,
                        &mut app.ssid,
                        "DJI-NEO-XXXX",
                        f32::INFINITY,
                        true,
                        false,
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("CLAVE"))
                            .font(proportional(FONT_LABEL))
                            .color(MUT),
                    );
                    widgets::text_field_ex(ui, &mut app.psk, "", f32::INFINITY, true, true);
                });
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                    if widgets::touch(
                        ui,
                        Vec2::new(w, 50.0),
                        "WI-FI + UDP",
                        "con SSID y clave",
                        Kind::Normal,
                        FONT_SMALL,
                        0.0,
                        !busy,
                    )
                    .clicked()
                    {
                        app.connect(ConnectKind::Wifi {
                            ssid: app.ssid.trim().to_string(),
                            psk: app.psk.trim().to_string(),
                        });
                    }
                    if widgets::touch(
                        ui,
                        Vec2::new(w, 50.0),
                        "SOLO UDP",
                        "ya en su Wi-Fi",
                        Kind::Normal,
                        FONT_SMALL,
                        0.0,
                        !busy,
                    )
                    .clicked()
                    {
                        app.connect(ConnectKind::Udp);
                    }
                });
            });
    });
}

// ---------------------------------------------------------------------------
// AJUSTES
// ---------------------------------------------------------------------------

fn settings(app: &mut CometaApp, ui: &mut Ui) {
    use crate::i18n::t;
    let searching = !app.settings_query.trim().is_empty();
    let name = if searching {
        "Resultados"
    } else if app.settings_page == SettingsPage::Flight {
        "Perfil de vuelo"
    } else {
        app.settings_page.label()
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        let width = ui.available_width();
        let search_w = (width * 0.42).clamp(200., 356.);
        let title_w = (width - search_w - ui.spacing().item_spacing.x - 1.).max(120.);
        ui.allocate_ui_with_layout(
            Vec2::new(title_w, TOUCH_MIN),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(title_w);
                ui.label(
                    egui::RichText::new(t(name))
                        .font(head(if width >= 850. { 28. } else { 23. }))
                        .color(TXT),
                );
            },
        );
        widgets::search_field(
            ui,
            &mut app.settings_query,
            "Buscar en todos los ajustes…",
            search_w,
        );
    });
    if ui.available_width() >= 850. {
        ui.add_space(20.);
    }
    if app.demo.is_some() && app.settings_page == SettingsPage::Safety {
        ui.colored_label(
            ICE,
            t("Los ajustes del simulador solo se conservan durante esta sesión."),
        );
    }
    let searching = !app.settings_query.trim().is_empty();
    if !searching && app.settings_page == SettingsPage::System {
        panel(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                let (r, _) = ui.allocate_exact_size(Vec2::new(212., 59.), Sense::hover());
                crate::brand::signature(ui.painter(), r);
                ui.add_space(12.);
                let os = match std::env::consts::OS {
                    "macos" => "macOS",
                    "windows" => "Windows",
                    other => other,
                };
                let arch = match (std::env::consts::OS, std::env::consts::ARCH) {
                    ("macos", "aarch64") => "Apple Silicon",
                    (_, arch) => arch,
                };
                ui.label(
                    egui::RichText::new(format!("v{}  /  {os}  /  {arch}", cometa_core::VERSION))
                        .font(mono(crate::theme::FONT_BODY))
                        .color(MUT),
                );
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    manual_link,
                );
            });
        });
    } else if !searching && app.settings_page == SettingsPage::Keys {
        manual_link(ui);
    }
    if app.is_elrs()
        && (matches!(
            app.settings_page,
            SettingsPage::Flight | SettingsPage::Safety
        ) || !app.settings_query.trim().is_empty())
    {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "ELRS · Ganancia, expo, zona muerta y gas al soltar se aplican al momento; modo de sticks e inversiones, al volver a activar el control. Aterrizaje por batería, geocerca y despegue GPS no actúan con ELRS.",
            ))
            .font(medium(FONT_SMALL))
            .color(AMB),
        );
    }
    let q = fold(app.settings_query.trim());
    let mut shown = 0;
    // En la demo los controles viven en Conexión → Simulador; aquí solo
    // estorbarían como segundo panel idéntico.
    let demo_links = app.demo.is_some() && app.settings_page == SettingsPage::Links && q.is_empty();
    if demo_links {
        panel(ui, |ui| {
            widgets::section(ui, "Enlaces externos", |ui| {
                ui.label(
                    egui::RichText::new(t(
                        "Sal de la demo (F9) para conectar la capturadora HDMI o el módulo ELRS.",
                    ))
                    .font(proportional(FONT_BODY))
                    .color(MUT),
                );
            });
        });
        shown += 1;
    }
    let demo_group = app.demo.is_none().then_some(&DEMO_SETTINGS);
    let mut group = None;
    for &(page, keys, draw) in SETTINGS.iter().chain(demo_group) {
        if demo_links && page == SettingsPage::Links {
            continue;
        }
        let matches = if q.is_empty() {
            app.settings_page == page
        } else {
            let indexed = settings_keywords(keys);
            let category = settings_keywords(page.label());
            q.split_whitespace()
                .all(|word| indexed.contains(word) || category.contains(word))
        };
        if !matches {
            continue;
        }
        shown += 1;
        if searching && group != Some(page) {
            group = Some(page);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(t(page.label()))
                        .color(ICE)
                        .font(head(FONT_SUB)),
                );
                if widgets::pill_button(ui, "Ir a", Kind::Ghost, true).clicked() {
                    app.show_settings(page);
                    ui.scroll_to_cursor(Some(egui::Align::TOP));
                }
            });
            if app.settings_query.is_empty() {
                return;
            }
        }
        ui.push_id((page, keys), |ui| {
            if matches!(page, SettingsPage::Flight | SettingsPage::Safety) {
                draw(app, ui);
            } else {
                panel(ui, |ui| draw(app, ui));
            }
        });
    }
    if !q.is_empty() {
        let title = "Emisión";
        if matches_keys(&q, STREAM_KEYS) {
            shown += 1;
            if widgets::pill_button(ui, title, Kind::Normal, true).clicked() {
                app.show_settings(SettingsPage::Stream);
            }
        }
    }
    if shown == 0 {
        ui.label(
            egui::RichText::new(crate::i18n::t("Sin resultados"))
                .font(head(FONT_TITLE))
                .color(TXT),
        );
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Prueba con «batería», «captura» o «versión», o elige una categoría.",
            ))
            .font(proportional(FONT_BODY))
            .color(MUT),
        );
    }
}

fn manual_link(ui: &mut Ui) {
    let url = if matches!(crate::i18n::language_code(), "es" | "ca") {
        "https://josete734.github.io/cometa/es/manual/"
    } else {
        "https://josete734.github.io/cometa/manual/"
    };
    if widgets::pill_button(ui, "Manual de Cometa", Kind::Normal, true).clicked() {
        crate::app::open_url(url);
    }
}

const STREAM_KEYS: &str = "Emisión RTMP RTMPS stream broadcast";

/// Cache only the fixed groups. Neither search strings nor user data are kept.
fn settings_keywords(keys: &str) -> &'static str {
    static INDEX: std::sync::OnceLock<std::collections::HashMap<&'static str, String>> =
        std::sync::OnceLock::new();
    INDEX
        .get_or_init(|| {
            SETTINGS
                .iter()
                .map(|(_, keys, _)| *keys)
                .chain([DEMO_SETTINGS.1, STREAM_KEYS])
                .chain(SettingsPage::PAGES.iter().map(|(name, _)| *name))
                .map(|keys| {
                    let base = fold(keys);
                    let mut terms = base.clone();
                    for (source, translations) in crate::i18n::search_labels() {
                        if base.contains(source) {
                            terms.push(' ');
                            terms.push_str(translations);
                        }
                    }
                    (keys, terms)
                })
                .collect()
        })
        .get(keys)
        .map_or("", String::as_str)
}

fn matches_keys(query: &str, keys: &str) -> bool {
    let indexed = settings_keywords(keys);
    query.split_whitespace().all(|word| indexed.contains(word))
}

const DEMO_SETTINGS: SettingsGroup = (
    SettingsPage::Video,
    "demo vídeo stock prueba simulada comprobar banco",
    settings_demo,
);
const SETTINGS: &[SettingsGroup] = &[
    (
        SettingsPage::Flight,
        "perfil perfiles vuelo presets primeros vuelos fauna visión bosque guardar perfil profile presets flight profiles save",
        settings_profiles,
    ),
    (
        SettingsPage::Flight,
        "sticks respuesta mando ganancia expo zona muerta gas al soltar flotar hover modo invertir ejes throttle yaw pitch roll response gain deadzone deadband invert mode",
        settings_sticks,
    ),
    (
        SettingsPage::Safety,
        "seguridad batería geocerca seguro descenso aterrizar gps despegar rth volver casa satélites altura distancia estabilidad seguro solo vídeo safety battery geofence safe landing takeoff home altitude distance satellites",
        settings_safety,
    ),
    (
        SettingsPage::Safety,
        "posición piloto gps gnss receptor rtk ubicación windows minimapa mapa última posición dron perdido coordenadas position pilot location map coordinates lost",
        |app,ui| panel(ui,|ui|crate::minimap::settings(app,ui)),
    ),
    (
        SettingsPage::Safety,
        "meteorología tiempo viento racha visibilidad open-meteo previsión clima aviso límite despegue weather wind gust visibility forecast climate warning limit",
        |app, ui| panel(ui, |ui| crate::weather::settings(app, ui)),
    ),
    (
        SettingsPage::Zones,
        "zonas uas enaire drones aero urbano infraestructuras aeropuerto mapa capas restricciones geocerca zones restrictions layers airport",
        |app, ui| crate::enaire::settings(app, ui),
    ),
    (
        SettingsPage::Zones,
        "trafico aereo adsb ads-b receptor local nube avion aircraft traffic receiver cloud lan loopback",
        |app, ui| panel(ui, |ui| crate::traffic::settings(app, ui)),
    ),
    (
        SettingsPage::Video,
        "vídeo captura hud pcap telemetría csv grabar grabación render hevc fill pantalla completa pixelado rápido video capture recording telemetry fast fullscreen pixelated",
        settings_video,
    ),
    (SettingsPage::Video, "Recuperar MP4", crate::recovery::settings),
    (
        SettingsPage::Practice,
        "práctica simulador whoop meteor75 angle acro fov cámara inclinación calidad gpu claro practice simulator camera tilt quality clearing",
        settings_practice,
    ),
    (
        SettingsPage::Links,
        "elrs crsf crossfire módulo enlace serie puerto arm betafpv externo canal baudios 400k 921k module link serial port baud channel external",
        settings_elrs,
    ),
    (
        SettingsPage::Links,
        "vídeo externo capturadora hdmi usb vrx p1 artlynk cámara tarjeta captura external video capture card hdmi usb camera",
        settings_capture,
    ),
    (
        SettingsPage::System,
        "Idioma",
        |_, ui| widgets::section(ui, "Idioma", |ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            crate::i18n::picker(ui);
        }),
    ),
    (
        SettingsPage::System,
        "movimiento reducido animaciones accesibilidad motion reduced animation mouvement animationen bewegung",
        settings_motion,
    ),
    (
        SettingsPage::System,
        "panel web local navegador historial movil tableta red local tailscale solo lectura navegador nube sincronizar sincronización cuenta almacenamiento vincular cloud browser history mobile tablet read only sync storage account",
        |app, ui| crate::web_panel::settings(app, ui),
    ),
    (
        SettingsPage::System,
        "actualizar actualización actualizaciones versión nueva release github descargar instalar reiniciar sistema update version download install restart system",
        settings_update,
    ),
    (
        SettingsPage::System,
        "acerca de versión novedades cambios changelog licencias créditos diagnóstico entorno dll modelos commit repo sistema about version changelog licenses credits diagnostics environment models",
        settings_about,
    ),
    (
        SettingsPage::Keys,
        "sesión administrar salir logs carpeta atajos teclado shortcuts teclas t l f r p k h m f11 tab despegar aterrizar foto keyframe sport hud menu pantalla completa session exit folder keyboard keys shortcuts takeoff land photo",
        settings_shortcuts,
    ),
];

/// Minúsculas sin tildes, para buscar «video» y encontrar «vídeo».
pub(crate) fn fold(s: &str) -> String {
    s.to_lowercase()
        .replace('ß', "ss")
        .replace('æ', "ae")
        .replace('œ', "oe")
        .chars()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'ę' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ı' => 'i',
            'ł' => 'l',
            'ñ' | 'ń' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ś' => 's',
            'ş' => 's',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' => 'z',
            'ğ' => 'g',
            'ţ' => 't',
            c => c,
        })
        .collect()
}

/// PERFIL: presets y guardado del ajuste actual como perfil custom.
fn settings_profiles(app: &mut CometaApp, ui: &mut Ui) {
    panel(ui, |ui| {
        let save_id = ui.scope_id().with("save_profile");
        let mut expanded = ui.data(|d| d.get_temp::<bool>(save_id)).unwrap_or(false);
        // Preview before applying. A profile can also change the geofence
        // and battery settings, so opening the list must be harmless.
        let preview_id = ui.scope_id().with("profile_preview");
        let mut selected = ui
            .data(|d| d.get_temp::<usize>(preview_id))
            .filter(|&i| i < app.profiles.len())
            .unwrap_or(app.profile_sel);
        let mut aplicar = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            let compact = ui.available_width() < 820.;
            let button_w = if compact { 130. } else { 186. };
            let stored = app
                .profiles
                .get(selected)
                .is_some_and(|p| p.fields == app.settings.flight_profile().fields);
            let label = ui.label(
                egui::RichText::new(crate::i18n::t(if stored {
                    "Perfil activo"
                } else {
                    "Perfil base"
                }))
                .font(head(if compact { 14. } else { 16. }))
                .color(TXT),
            );
            let select_w = (ui.max_rect().right()
                - label.rect.right()
                - 2. * button_w
                - 3. * ui.spacing().item_spacing.x
                - 2.)
                .max(145.);
            egui::ComboBox::from_id_salt("perfil_actual")
                .selected_text(
                    app.profiles
                        .get(selected)
                        .map(|p| crate::i18n::t(&p.name))
                        .unwrap_or("—"),
                )
                .width(select_w)
                .truncate()
                .show_ui(ui, |ui| {
                    for (i, p) in app.profiles.iter().enumerate() {
                        ui.selectable_value(&mut selected, i, crate::i18n::t(&p.name));
                    }
                });
            if widgets::touch(
                ui,
                Vec2::new(button_w, TOUCH_MIN),
                "Guardar como…",
                "",
                Kind::Normal,
                FONT_BODY,
                0.,
                true,
            )
            .clicked()
            {
                expanded = !expanded;
            }
            if widgets::touch(
                ui,
                Vec2::new(button_w, TOUCH_MIN),
                if selected != app.profile_sel {
                    "Aplicar"
                } else {
                    "Restablecer"
                },
                "",
                Kind::Normal,
                FONT_BODY,
                0.,
                app.profiles.get(selected).is_some(),
            )
            .clicked()
            {
                aplicar = true;
            }
        });
        if expanded {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                let w = (ui.available_width() - 115.).max(160.);
                widgets::text_field(ui, &mut app.profile_name, "Nombre del perfil", w);
                let name = app.profile_name.trim().to_string();
                let ok = !name.is_empty();
                if widgets::touch(
                    ui,
                    Vec2::new(94.0, CONTROL_H_SM),
                    "Guardar",
                    "",
                    Kind::Normal,
                    FONT_LABEL,
                    0.0,
                    ok,
                )
                .clicked()
                {
                    match cometa_core::settings::save_custom_profile(
                        &app.settings,
                        &app.settings_path,
                        &name,
                    ) {
                        Ok(profiles) => {
                            app.profiles = profiles;
                            app.profile_sel = app
                                .profiles
                                .iter()
                                .position(|p| p.name == name)
                                .unwrap_or(0);
                            selected = app.profile_sel;
                            app.profile_name.clear();
                            expanded = false;
                            app.toast(format!("Perfil «{name}» guardado"), Tone::Ok);
                        }
                        Err(e) => app.toast(format!("No se pudo guardar: {e}"), Tone::Danger),
                    }
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(save_id, expanded));
        let sel = app.profiles.get(selected).cloned();
        if let Some(p) = sel {
            if expanded || selected != app.profile_sel {
                let f = &p.fields;
                // El resumen describe el PERFIL elegido, no lo aplicado ahora: sin
                // este aviso parecía que la app se contradecía con los steppers de
                // abajo (perfil 35 % frente a actual 60 %).
                ui.label(
                    egui::RichText::new(crate::i18n::t(
                        "Valores del perfil guardado (no los actuales):",
                    ))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(crate::i18n::text(format!(
                            "ganancia {:.0} % · expo {:.0} % · zona muerta {:.0} % · batería \
                     {} % · geocerca {:.0}/{:.0} m {} · visión {}",
                            f.gain * 100.0,
                            f.expo * 100.0,
                            f.deadzone * 100.0,
                            f.batt_land_soc,
                            f.geofence_alt_m,
                            f.geofence_dist_m,
                            crate::i18n::t(if f.geofence_land {
                                "desciende"
                            } else {
                                "aviso"
                            }),
                            if f.detect {
                                crate::i18n::text(format!("sí ({:.2})", f.detect_conf))
                            } else {
                                crate::i18n::t("no").to_owned()
                            },
                        )))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                    )
                    .wrap(),
                );
            }
            if selected != app.profile_sel
                && widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked()
            {
                selected = app.profile_sel;
                aplicar = false;
            }
            if aplicar {
                app.profile_sel = selected;
                app.edit_settings(|s| s.apply_flight_profile(&p));
                // El perfil puede encender/apagar FAUNA: aplicar al detector real
                // (antes el switch decía ON y no detectaba nada — B5).
                app.reset_detection_tracking();
                app.toast(
                    format!("Perfil «{}» aplicado", crate::i18n::t(&p.name)),
                    Tone::Ok,
                );
            }
        }
        ui.data_mut(|d| {
            if selected == app.profile_sel {
                d.remove::<usize>(preview_id);
            } else {
                d.insert_temp(preview_id, selected);
            }
        });
    });
}

fn settings_sticks(app: &mut CometaApp, ui: &mut Ui) {
    use crate::i18n::t;
    let s = app.settings.clone();
    let spacious = ui.available_width() >= 880.;
    let inner = if spacious { 428. } else { 272. };
    pair(
        app,
        ui,
        |app, ui| {
            ui.set_min_height(inner);
            ui.spacing_mut().item_spacing.y = if spacious { 16. } else { 1. };
            if !spacious {
                ui.spacing_mut().interact_size.y = 18.;
            }
            ui.label(
                egui::RichText::new(t("Respuesta del mando"))
                    .font(head(crate::theme::FONT_LEAD))
                    .color(TXT),
            );
            if !spacious {
                ui.add_space(SPACE_2);
            }
            for (label, hint, mut value, range, step) in [
                (
                    "Ganancia",
                    "Cuánto responde el dron a los sticks",
                    s.gain,
                    0.10..=1.,
                    0.05,
                ),
                (
                    "Expo",
                    "Suaviza el centro del stick (precisión)",
                    s.expo,
                    0.0..=0.6,
                    0.05,
                ),
                (
                    "Zona muerta",
                    "Súbela si el punto se mueve con los sticks sueltos",
                    s.deadzone,
                    0.03..=0.25,
                    0.01,
                ),
                (
                    "Gas al soltar",
                    "ELRS y Betaflight: gas con el stick de gas suelto en el centro. Súbelo si el dron baja al soltarlo, bájalo si sube",
                    s.hover_throttle,
                    cometa_core::settings::HOVER_THROTTLE_MIN..=cometa_core::settings::HOVER_THROTTLE_MAX,
                    0.01,
                ),
            ] {
                ui.push_id(label, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let name = ui
                        .horizontal(|ui| {
                            let name = ui.label(
                                egui::RichText::new(t(label))
                                    .font(head(crate::theme::FONT_FIELD))
                                    .color(TXT),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{:.0} %", value * 100.))
                                            .font(mono_bold(crate::theme::FONT_FIELD))
                                            .color(TXT),
                                    );
                                },
                            );
                            name.id
                        })
                        .inner;
                    ui.spacing_mut().interact_size.y = TOUCH_MIN;
                    ui.spacing_mut().slider_width = ui.available_width();
                    ui.spacing_mut().slider_rail_height = 5.;
                    ui.visuals_mut().widgets.inactive.bg_fill = LINE;
                    ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.5, TXT);
                    ui.visuals_mut().selection.bg_fill = ICE;
                    // Keep egui's keyboard, touch and accessibility logic. Reading
                    // an existing custom profile must never quantize it.
                    let slider = egui::Slider::new(&mut value, range)
                        .clamping(egui::SliderClamping::Edits)
                        .show_value(false)
                        .step_by(step)
                        .trailing_fill(true)
                        .handle_shape(egui::style::HandleShape::Rect { aspect_ratio: 0.32 });
                    let response = ui.add(slider).labelled_by(name).on_hover_text(t(hint));
                    if response.has_focus() {
                        ui.painter().rect_stroke(
                            response.rect,
                            RADIUS,
                            Stroke::new(3., ACCENT),
                            StrokeKind::Inside,
                        );
                    }
                    if response.changed() {
                        app.edit_settings(|s| match label {
                            "Ganancia" => s.gain = value,
                            "Expo" => s.expo = value,
                            "Zona muerta" => s.deadzone = value,
                            _ => s.hover_throttle = value,
                        });
                    }
                });
            }
        },
        |app, ui| {
            ui.set_min_height(inner);
            if !spacious {
                ui.spacing_mut().item_spacing.y = 8.;
            }
            ui.label(
                egui::RichText::new(t("Asignación de ejes"))
                    .font(head(crate::theme::FONT_LEAD))
                    .color(TXT),
            );
            if spacious {
                ui.add_space(6.);
            }
            if let Some(v) = widgets::segmented_sized(
                ui,
                &[("Modo 1".to_string(), 1u8), ("Modo 2".to_string(), 2u8)],
                s.mode,
                (ui.available_width() - ui.spacing().item_spacing.x) / 2.,
                TOUCH_MIN,
            ) {
                app.edit_settings(|s| s.mode = v);
            }
            let mode = live_mode(app);
            if mode != app.settings.mode {
                ui.colored_label(
                    AMB,
                    crate::i18n::text(format!(
                        "ELRS · Sigue el modo {mode} hasta volver a activar el control"
                    )),
                );
            }
            let (left, right) = stick_labels(mode, &app.snapshot.method);
            // Only static labels use the short line height. Restore the full
            // interaction target before the first editable row.
            ui.spacing_mut().interact_size.y = if spacious { 38. } else { 22. };
            for (stick, description) in [("Stick izq.", left), ("Stick der.", right)] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(t(stick))
                            .font(medium(crate::theme::FONT_BODY))
                            .color(TXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(t(description))
                                .font(proportional(crate::theme::FONT_BODY))
                                .color(MUT),
                        );
                    });
                });
            }
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            egui::CollapsingHeader::new(t("Invertir ejes"))
                .default_open(false)
                .show(ui, |ui| {
                    // Cuatro ejes independientes (no es "elige uno"): cada uno es su propio
                    // interruptor, elegido con el componente de switch de la casa.
                    for (label, desc, actual) in [
                        (
                            "Throttle",
                            "El eje de gas hacia arriba empuja hacia abajo",
                            s.invert_throttle,
                        ),
                        ("Yaw", "Gira al revés", s.invert_yaw),
                        ("Pitch", "Cabeceo al revés", s.invert_pitch),
                        ("Roll", "Alabeo al revés", s.invert_roll),
                    ] {
                        if let Some(v) = widgets::switch(ui, label, desc, actual) {
                            app.edit_settings(|st| match label {
                                "Throttle" => st.invert_throttle = v,
                                "Yaw" => st.invert_yaw = v,
                                "Pitch" => st.invert_pitch = v,
                                _ => st.invert_roll = v,
                            });
                        }
                    }
                });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                if widgets::touch_icon(
                    ui,
                    Vec2::new(w, 48.),
                    Some("pad"),
                    "Ver mando",
                    "",
                    Kind::Normal,
                    14.,
                    0.,
                    true,
                )
                .clicked()
                {
                    app.menu_tab = Tab::Pad;
                }
                if widgets::touch_icon(
                    ui,
                    Vec2::new(w, 48.),
                    Some("lock"),
                    "Ver seguridad",
                    "",
                    Kind::Normal,
                    14.,
                    0.,
                    true,
                )
                .clicked()
                {
                    app.show_settings(SettingsPage::Safety);
                }
            });
        },
    );
}

fn settings_safety(app: &mut CometaApp, ui: &mut Ui) {
    let s = app.settings.clone();
    pair(
        app,
        ui,
        |app, ui| {
            ui.set_min_height(314.);
            ui.label(
                egui::RichText::new(crate::i18n::t("Batería y geocerca"))
                    .font(head(crate::theme::FONT_LEAD))
                    .color(TXT),
            );
            if let Some(v) = widgets::stepper(
                ui,
                "Aterrizar con batería por debajo de",
                "Aterrizaje automático al llegar aquí",
                s.batt_land_soc as f64,
                5.0,
                40.0,
                1.0,
                &|v| format!("{v:.0} %"),
            ) {
                app.edit_settings(|s| s.batt_land_soc = v.round() as u8);
            }
            if let Some(v) = widgets::stepper(
                ui,
                "Geocerca · techo de altura",
                "",
                s.geofence_alt_m,
                20.0,
                120.0,
                5.0,
                &|v| format!("{v:.0} m"),
            ) {
                app.edit_settings(|s| s.geofence_alt_m = v);
            }
            if let Some(v) = widgets::stepper(
                ui,
                "Geocerca · distancia máxima",
                "Necesita GPS y home point",
                s.geofence_dist_m,
                10.0,
                200.0,
                5.0,
                &|v| format!("{v:.0} m"),
            ) {
                app.edit_settings(|s| s.geofence_dist_m = v);
            }
            if let Some(v) = widgets::switch(
                ui,
                "Descender fuera de la geocerca",
                "Baja solo si se pasa un 20 % del límite",
                s.geofence_land,
            ) {
                app.edit_settings(|s| s.geofence_land = v);
            }
        },
        |app, ui| {
            ui.set_min_height(314.);
            ui.label(
                egui::RichText::new(crate::i18n::t("GPS y control"))
                    .font(head(crate::theme::FONT_LEAD))
                    .color(TXT),
            );
            if let Some(v) = widgets::stepper(
                ui,
                "Despegue GPS · satélites",
                "Mínimo de satélites para el despegue con GPS",
                s.gps_takeoff_min as f64,
                0.0,
                20.0,
                1.0,
                &|v| format!("{v:.0}"),
            ) {
                app.edit_settings(|s| s.gps_takeoff_min = v.round() as u8);
            }
            if let Some(v) = widgets::stepper(
                ui,
                "Despegue GPS · estabilidad",
                "Tiempo con el mínimo de satélites requerido",
                s.gps_stable_s,
                0.0,
                120.0,
                1.0,
                &|v| format!("{v:.0} s"),
            ) {
                app.edit_settings(|s| s.gps_stable_s = v);
            }
            if app.is_elrs() {
                ui.label(
                    egui::RichText::new(crate::i18n::text(format!(
                        "ELRS · {}. Gestiona el control en Conexión.",
                        crate::i18n::t(app.elrs_control_label())
                    )))
                    .font(medium(FONT_BODY))
                    .color(AMB),
                );
            } else if app.is_mavlink() {
                mavlink_safe_row(app, ui);
            } else if let Some(v) = widgets::switch(
                ui,
                "Modo seguro",
                "Bloquea el despegue. Un descenso activo continúa.",
                app.dry,
            ) {
                app.request_dry(v);
            }
        },
    );
    panel(ui, |ui| {
        widgets::section(ui, "Alertas sonoras", |ui| {
            if let Some(v) = widgets::switch(
                ui,
                "Sonidos de vuelo y avisos",
                "Tonos discretos de despegue, aterrizaje, batería baja y pérdida de enlace.",
                s.alert_sound,
            ) {
                app.edit_settings(|st| st.alert_sound = v);
            }
            let mut vol = s.sound_volume;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if ui
                    .add(
                        egui::Slider::new(&mut vol, 0.0..=1.0)
                            .text(crate::i18n::t("Volumen"))
                            .fixed_decimals(2),
                    )
                    .changed()
                {
                    app.edit_settings(|st| st.sound_volume = vol);
                }
                if widgets::pill_button(ui, "Probar sonido", Kind::Normal, s.alert_sound).clicked()
                {
                    app.alerts
                        .test(std::time::Instant::now(), s.alert_sound, vol);
                }
            });
        });
    });
    panel(ui, |ui| {
        widgets::section(ui, "Diario de baterías", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                widgets::text_field(
                    ui,
                    &mut app.batt_new_name,
                    "Nombre del pack (ej. Neo #1)",
                    220.0,
                );
                let mut cells = app.batt_new_cells as i32;
                ui.add(egui::DragValue::new(&mut cells).range(1..=6).suffix("S"));
                app.batt_new_cells = cells.clamp(1, 6) as u8;
                let mut mah = app.batt_new_mah as i32;
                ui.add(
                    egui::DragValue::new(&mut mah)
                        .range(200..=20000)
                        .suffix(" mAh"),
                );
                app.batt_new_mah = mah.clamp(200, 20000) as u32;
                let can_add = !app.batt_new_name.trim().is_empty();
                if widgets::pill_button(ui, "Añadir pack", Kind::Primary, can_add).clicked() {
                    let name = app.batt_new_name.trim().to_string();
                    app.batteries
                        .add_pack(&name, app.batt_new_cells, app.batt_new_mah);
                    app.batt_new_name.clear();
                    let _ = app.batteries.save(&cometa_core::cred::config_dir());
                }
            });
            let packs = app.batteries.packs.clone();
            let active = app.batteries.active_id.clone();
            for p in packs {
                let is_active = active.as_deref() == Some(p.id.as_str());
                let tone = match p.health() {
                    cometa_core::batteries::BatteryHealth::Good => Tone::Ok,
                    cometa_core::batteries::BatteryHealth::Watch => Tone::Warn,
                    cometa_core::batteries::BatteryHealth::Retire => Tone::Danger,
                };
                widgets::card(ui, G3, G2, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {}S {} mAh · {} {}",
                                p.name,
                                p.cells,
                                p.capacity_mah,
                                crate::i18n::t("Ciclos"),
                                p.cycles
                            ))
                            .font(head(FONT_SMALL))
                            .color(TXT),
                        );
                        widgets::chip(ui, p.health().label(), tone, 20.0, mono(FONT_LABEL));
                        if widgets::pill_button(
                            ui,
                            if is_active { "Activa" } else { "Usar" },
                            if is_active {
                                Kind::Selected
                            } else {
                                Kind::Normal
                            },
                            true,
                        )
                        .clicked()
                        {
                            app.batteries.active_id = Some(p.id.clone());
                            let _ = app.batteries.save(&cometa_core::cred::config_dir());
                        }
                        if widgets::pill_button(ui, "+1 ciclo", Kind::Ghost, true).clicked() {
                            app.batteries.log_cycle(&p.id, None);
                            let _ = app.batteries.save(&cometa_core::cred::config_dir());
                        }
                        if widgets::pill_button(ui, "Quitar", Kind::Ghost, true).clicked() {
                            app.batteries.remove_pack(&p.id);
                            let _ = app.batteries.save(&cometa_core::cred::config_dir());
                        }
                    });
                });
            }
        });
    });
}

fn settings_video(app: &mut CometaApp, ui: &mut Ui) {
    crate::layout::show(app, ui);
    let s = app.settings.clone();
    widgets::section(ui, "Vídeo y grabación", |ui| {
        if widgets::touch_icon(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H_LG),
            Some("expand"),
            "Abrir visor (F8)",
            "F8 · HUD esencial",
            Kind::Normal,
            FONT_BODY,
            0.0,
            app.video_live,
        )
        .clicked()
        {
            app.set_immersive(ui.ctx(), true);
            return;
        }
        if let Some(v) = widgets::switch(
            ui,
            "HUD sobre el vídeo",
            "Horizonte y rumbo · H. Los avisos siguen visibles.",
            s.hud,
        ) {
            app.edit_settings(|s| s.hud = v);
        }
        if let Some(v) = widgets::switch(
            ui,
            "Vídeo a toda la pantalla",
            "Recorta los bordes en vez de dejar franjas",
            s.video_fill,
        ) {
            app.edit_settings(|s| s.video_fill = v);
        }
        if let Some(v) = widgets::switch(
            ui,
            "Render rápido",
            "Menos CPU y batería, pero el vídeo se ve pixelado",
            s.fast_render,
        ) {
            app.edit_settings(|s| s.fast_render = v);
        }
        let external = app.is_elrs() || app.capture.is_some();
        let recording_pair = app.recorder.active();
        let pair_mode = recording_pair
            || (app.demo.is_none() && !app.snapshot.recording && (external || app.layout.dual));
        if pair_mode
            && widgets::switch(
                ui,
                "Grabar",
                "R · Dos MP4 y una pista de datos. HDMI siempre usa este modo.",
                recording_pair,
            )
            .is_some()
        {
            app.toggle_record();
        }
        if external {
            if app.is_elrs() {
                let note = crate::i18n::t("Con ELRS no están disponibles la captura de red, la grabación HEVC ni la exportación CSV.");
                ui.label(
                    egui::RichText::new(note)
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                );
            }
            return;
        }
        if let Some(v) = widgets::switch(
            ui,
            "Registro de red (pcap)",
            "Todo el tráfico con el dron, para Wireshark",
            s.capture_link,
        ) {
            app.edit_settings(|s| s.capture_link = v);
        }
        if !pair_mode
            && widgets::switch(
                ui,
                "Grabar vídeo HEVC",
                "Flujo crudo del dron · tecla R · botón X",
                app.snapshot.recording,
            )
            .is_some()
        {
            app.toggle_record();
        }
        ui.collapsing(crate::i18n::t("Diagnóstico de enlace"), |ui| {
            app.link_diagnostics(ui)
        });
        if let Some(drops) = app.hevc_drops() {
            use crate::i18n::t;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                ui.label(
                    egui::RichText::new(t("Descartes HEVC en esta sesión")).font(head(FONT_SMALL)),
                );
                for (label, value) in [
                    (t("Grabación original"), drops.original),
                    (t("Cola de vídeo"), drops.queue),
                    (t("En espera de referencia"), drops.waiting),
                    (t("Sustituidos antes de mostrar"), drops.replaced),
                ] {
                    ui.label(
                        egui::RichText::new(format!("{label} · {value}"))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    );
                }
            });
        }
        let csv = app.snapshot.csv_active;
        if let Some(_v) = widgets::switch(
            ui,
            "Telemetría CSV",
            "Cinco registros por segundo para el replay",
            csv,
        ) {
            app.toggle_csv();
        }
    });
}

/// Modo demo: vídeo de stock + sesión simulada para comprobar la app de un
/// vistazo sin dron.
fn settings_demo(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Modo demo", |ui| {
        let active = app.demo.is_some();
        if active {
            ui.label(
                egui::RichText::new(crate::i18n::t("Sal de la demo para conectar"))
                    .font(proportional(FONT_BODY))
                    .color(MUT),
            );
        }
        // A running demo already has a persistent F9 action in the session bar.
        if !active && widgets::pill_button(ui, "Probar demo · F9", Kind::Normal, true).clicked() {
            app.toggle_demo(ui.ctx());
            return;
        }
        let Some(demo) = &mut app.demo else { return };
        let fpv = demo.fpv.is_some();
        if demo.builtin && demo.video.is_some() {
            if let Some(v) = widgets::switch(
                ui,
                "Guía de escenas",
                "Anotaciones de ejemplo. Al activar Visión solo se muestran resultados ONNX.",
                demo.guide,
            ) {
                demo.guide = v;
            }
        }
        ui.label(
            egui::RichText::new(crate::i18n::t(if fpv {
                "Vuelo simulado con tu mando o el teclado (WASD y flechas): viento, inercia, batería, geocerca y vuelta a casa como en el dron. Sin radio ni registro de avistamientos."
            } else {
                "Vídeo local en bucle y telemetría simulada. Sin radio ni registro de avistamientos."
            }))
            .font(proportional(FONT_LABEL))
            .color(MUT),
        );
        ui.horizontal(|ui| {
            let actual = app
                .demo
                .as_ref()
                .and_then(|d| d.video.as_ref().map(|v| v.path.clone()))
                .unwrap_or_default();
            let name_width =
                (ui.available_width() - 130.0 - 150.0 - 120.0 - 3.0 * ui.spacing().item_spacing.x)
                    .max(64.0);
            ui.add_sized(
                Vec2::new(name_width, CONTROL_H_SM),
                egui::Label::new(
                    egui::RichText::new(if fpv {
                        crate::i18n::text("Cámara del simulador")
                    } else if app.demo.as_ref().is_some_and(|d| d.builtin) {
                        crate::i18n::text("Bosque · Fauna · Incendio")
                    } else {
                        std::path::Path::new(&actual)
                            .file_name()
                            .map_or(actual.clone(), |n| n.to_string_lossy().into_owned())
                    })
                    .font(mono(FONT_LABEL))
                    .color(MUT),
                )
                .truncate(),
            );
            if widgets::touch(
                ui,
                Vec2::new(130.0, CONTROL_H_SM),
                "SIMULADOR",
                "",
                if fpv { Kind::Selected } else { Kind::Ghost },
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                app.set_demo_fpv();
            }
            if widgets::touch(
                ui,
                Vec2::new(150.0, CONTROL_H_SM),
                "ELEGIR VÍDEO…",
                "",
                Kind::Normal,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("vídeo", &["mp4", "mkv", "mov", "hevc", "webm"])
                    .pick_file()
                {
                    app.set_demo_video(p.display().to_string());
                }
            }
            if widgets::touch(
                ui,
                Vec2::new(120.0, CONTROL_H_SM),
                "ORIGINAL",
                "",
                Kind::Ghost,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                app.set_demo_video(String::new());
            }
        });
        ui.horizontal(|ui| {
            if widgets::pill_button(ui, "Práctica", Kind::Normal, true).clicked() {
                app.show_settings(SettingsPage::Practice);
            }
            ui.label(egui::RichText::new("F7").font(mono(FONT_LABEL)).color(DIM));
        });
    });
}

/// PRÁCTICA: perfil del simulador (Asistido / Meteor75 Pro P1 / HD Angle y Acro),
/// calidad GPU, cámara whoop y botón «Volver al claro». Todo es solo de sesión demo.
fn settings_practice(app: &mut CometaApp, ui: &mut Ui) {
    use cometa_core::demo_sim::SimProfile;

    if app.manual_practice(ui) {
        app.restart_demo(false);
        app.start_manual_practice();
        return;
    }
    widgets::section(ui, "Simulador", |ui| {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Cambios solo en esta sesión de práctica: no modifican tus ajustes reales.",
            ))
            .font(proportional(FONT_LABEL))
            .color(MUT),
        );
        if app.demo.is_none() {
            ui.add_space(SPACE_1);
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Inicia el simulador (F9) para cambiar perfil, cámara y calidad GPU.",
                ))
                .font(proportional(FONT_BODY))
                .color(TXT),
            );
            ui.add_space(SPACE_1);
            if widgets::touch(
                ui,
                Vec2::new(ui.available_width(), CONTROL_H),
                "Volar en simulador",
                "F9",
                Kind::Primary,
                FONT_BODY,
                0.0,
                true,
            )
            .clicked()
            {
                app.toggle_demo(ui.ctx());
            }
            return;
        }

        let (profile, tilt_deg, fov_deg) = {
            let d = app.demo.as_ref().expect("demo checked above");
            (d.sim.profile(), d.sim.whoop_cam_tilt(), d.sim.whoop_fov())
        };

        ui.add_space(SPACE_1);
        ui.label(
            egui::RichText::new(crate::i18n::t("Perfil del simulador"))
                .font(medium(FONT_CAPTION))
                .color(TXT),
        );
        for candidate in SimProfile::ALL {
            let selected = profile == candidate;
            if widgets::touch(
                ui,
                Vec2::new(ui.available_width(), CONTROL_H_SM),
                candidate.label(),
                "",
                if selected {
                    Kind::Selected
                } else {
                    Kind::Normal
                },
                FONT_BODY,
                0.0,
                true,
            )
            .clicked()
            {
                app.set_demo_profile(candidate);
            }
        }
        let desc = match profile {
            SimProfile::Assisted => "Vuelo estabilizado por GPS con cardán nivelado.",
            SimProfile::WhoopAngle => {
                "Gas asistido (centro = estacionario ~35 %), límite 60°. Solo en simulador."
            }
            SimProfile::WhoopAcro => {
                "Tasas ACTUAL de Betaflight 4.5 (720/720/540 °/s), cámara fija sin cardán. Solo en simulador."
            }
        };
        ui.label(
            egui::RichText::new(crate::i18n::t(desc))
                .font(proportional(FONT_LABEL))
                .color(MUT),
        );

        ui.add_space(SPACE_2);
        ui.label(
            egui::RichText::new(crate::i18n::t("Calidad GPU"))
                .font(medium(FONT_CAPTION))
                .color(TXT),
        );
        let q_idx: u8 = if app.gpu_quality_scale <= 0.62 {
            50
        } else if app.gpu_quality_scale <= 0.87 {
            75
        } else {
            100
        };
        if let Some(v) = widgets::segmented(
            ui,
            &[
                ("50 %".to_string(), 50u8),
                ("75 %".to_string(), 75u8),
                ("100 %".to_string(), 100u8),
            ],
            q_idx,
        ) {
            app.gpu_quality_scale = f32::from(v) / 100.0;
        }
        let gpu_note = if let Some((w, h)) = app.gpu_resolution() {
            format!(
                "{} · {w}×{h}",
                crate::i18n::t(
                    "Escala de renderizado del escenario 3D. No se guarda fuera de la demo."
                )
            )
        } else if app.gpu_active() {
            crate::i18n::t("Escala de renderizado del escenario 3D. No se guarda fuera de la demo.")
                .to_string()
        } else {
            crate::i18n::t("Respaldo CPU activo (arranca con COMETA_RENDERER=gpu para 3D en GPU).")
                .to_string()
        };
        ui.label(
            egui::RichText::new(gpu_note)
                .font(proportional(FONT_LABEL))
                .color(MUT),
        );

        // El perfil Asistido usa cardán estable y FOV fijo: estos controles
        // solo existen para los perfiles whoop.
        if profile.is_whoop() {
            ui.add_space(SPACE_2);
            ui.label(
                egui::RichText::new(crate::i18n::t("Cámara whoop"))
                    .font(medium(FONT_CAPTION))
                    .color(TXT),
            );
            if let Some(v) = widgets::stepper(
                ui,
                "Inclinación de cámara",
                "Ángulo fijo hacia arriba de la cámara del whoop (sin cardán)",
                tilt_deg,
                0.0,
                50.0,
                5.0,
                &|v| format!("{v:.0}°"),
            ) {
                app.set_demo_whoop_tilt(v);
            }
            if let Some(v) = widgets::stepper(
                ui,
                "Campo de visión (FOV)",
                "Amplitud horizontal de la lente del whoop",
                fov_deg,
                95.0,
                130.0,
                5.0,
                &|v| format!("{v:.0}°"),
            ) {
                app.set_demo_whoop_fov(v);
            }
        }

        ui.add_space(SPACE_2);
        if widgets::touch(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H),
            "Volver al claro",
            "",
            Kind::Primary,
            FONT_BODY,
            0.0,
            true,
        )
        .clicked()
        {
            app.return_to_clearing();
            app.menu_open = false;
        }
    });
}

/// Versión instalada y actualización desde las releases de GitHub.
fn settings_motion(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Movimiento", |ui| {
        if let Some(v) = widgets::switch(
            ui,
            "Movimiento reducido",
            "Desactiva fundidos y desplazamientos. COMETA_REDUCED_MOTION=1 y el sistema también lo activan.",
            app.settings.reduced_motion,
        ) {
            app.edit_settings(|s| s.reduced_motion = v);
        }
        if motion_environment() && !app.settings.reduced_motion {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "El sistema o COMETA_REDUCED_MOTION ya pide movimiento reducido.",
                ))
                .font(proportional(FONT_SMALL))
                .color(MUT),
            );
        }
    });
}

fn settings_update(app: &mut CometaApp, ui: &mut Ui) {
    use cometa_core::update::UpdateState;
    let state = app.updater.state();
    widgets::section(ui, "Actualizaciones", |ui| {
        let (status, color) = match &state {
            UpdateState::Idle => ("sin comprobar".to_string(), MUT),
            UpdateState::Checking => ("buscando en GitHub…".to_string(), MUT),
            UpdateState::UpToDate => ("es la última".to_string(), GRN),
            UpdateState::Available(r) => (format!("hay una nueva: {}", r.version), AMB),
            UpdateState::Installing(v) => (format!("descargando la {v}…"), MUT),
            UpdateState::Installed(v) => (format!("{v} instalada · reinicia para usarla"), GRN),
            UpdateState::Failed(e) => (format!("no se pudo: {e}"), AMB),
        };
        ui.label(
            egui::RichText::new(crate::i18n::text(format!(
                "Cometa {} · {status}",
                cometa_core::VERSION
            )))
            .font(proportional(FONT_LABEL))
            .color(color),
        );
        if let UpdateState::Available(r) = &state {
            if !r.notes.trim().is_empty() {
                egui::CollapsingHeader::new(crate::i18n::text(format!(
                    "Novedades de la {}",
                    r.version
                )))
                .default_open(true)
                .show(ui, |ui| markdown_lines(ui, &r.notes));
            }
        }
        let busy = matches!(
            state,
            UpdateState::Checking | UpdateState::Installing(_) | UpdateState::Installed(_)
        );
        let blocker = app.update_action_blocker();
        ui.horizontal(|ui| {
            if widgets::touch(
                ui,
                Vec2::new(120.0, CONTROL_H_SM),
                "BUSCAR",
                "",
                Kind::Ghost,
                FONT_LABEL,
                0.0,
                !busy,
            )
            .clicked()
            {
                app.updater.check();
            }
            // Actualizar descarga y coloca el exe; reiniciar arranca el nuevo.
            let action = match &state {
                UpdateState::Available(r) if cfg!(windows) => {
                    Some((format!("ACTUALIZAR A {}", r.version), Some(r.clone())))
                }
                UpdateState::Installed(_) => Some(("REINICIAR AHORA".to_string(), None)),
                _ => None,
            };
            if let Some((label, rel)) = action {
                if widgets::touch(
                    ui,
                    Vec2::new(ui.available_width().min(260.0), CONTROL_H_SM),
                    &label,
                    "",
                    Kind::Primary,
                    FONT_LABEL,
                    0.0,
                    blocker.is_none(),
                )
                .clicked()
                    && app.update_action_blocker().is_none()
                {
                    match rel {
                        Some(r) => app.updater.install(r),
                        None => app.restart_after_update(),
                    }
                }
            }
        });
        #[cfg(target_os = "macos")]
        if let Some(guide) = cometa_core::update::mac_install_guide(&state) {
            if ui
                .link(crate::i18n::t("Cómo actualizar Cometa en Mac"))
                .clicked()
            {
                crate::app::open_url(&guide);
            }
        }
        let note = if !cfg!(windows) && !cfg!(target_os = "macos") {
            Some("En este sistema, compila Cometa desde el código fuente.")
        } else if matches!(state, UpdateState::Available(_) | UpdateState::Installed(_)) {
            blocker
        } else {
            None
        };
        if let Some(note) = note {
            ui.label(
                egui::RichText::new(crate::i18n::text(note))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
            );
        }
        if let Some(v) = widgets::switch(
            ui,
            "Buscar al arrancar",
            "Consulta GitHub al abrir Cometa (GitHub ve tu IP). Apagado, solo con BUSCAR",
            app.settings.check_updates,
        ) {
            app.edit_settings(|s| s.check_updates = v);
        }
    });
}

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
const THIRD_PARTY: &str = include_str!("../../../THIRD-PARTY.md");
const GEIST_OFL: &str = include_str!("../assets/fonts/OFL.txt");

/// CHANGELOG → (título, cuerpo) por versión, la más nueva primero.
/// «## [0.4.1] — 2026-12-11» se muestra como «0.4.1 · 2026-12-11».
fn changelog_sections(md: &str) -> Vec<(String, &str)> {
    let mut out = Vec::new();
    let mut rest = md;
    while let Some(i) = rest.find("\n## [") {
        let block = &rest[i + 1..];
        let end = block[3..].find("\n## ").map_or(block.len(), |j| j + 3);
        let (head, body) = block[..end].split_once('\n').unwrap_or((&block[..end], ""));
        // trim_end: un checkout de Windows con autocrlf deja «\r» al final.
        let title = head
            .trim_end()
            .trim_start_matches("## ")
            .replace(['[', ']'], "")
            .replace(" — ", " · ");
        out.push((title, body.trim()));
        rest = &block[end..];
    }
    out
}

/// Markdown mínimo de CHANGELOG y notas: «###» como subtítulo, sin negritas.
fn markdown_lines(ui: &mut Ui, md: &str) {
    for line in md.lines().filter(|l| !l.trim().is_empty()) {
        let (text, font, color) = match line.strip_prefix("### ") {
            Some(h) => (h.to_string(), medium(FONT_CAPTION), TXT),
            None => (
                line.replace("**", "").replace('`', ""),
                proportional(FONT_SMALL),
                MUT,
            ),
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(crate::i18n::text(text))
                    .font(font)
                    .color(color),
            )
            .wrap(),
        );
    }
}

/// ACERCA DE: versión, entorno, novedades de cada versión y licencias.
fn settings_about(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Acerca de", |ui| {
        // Lee directorios: como mucho cada 5 s, no a 60 fps.
        static ENV: Mutex<Option<(std::time::Instant, Vec<String>)>> = Mutex::new(None);
        let env = {
            let mut cache = lock(&ENV);
            match &*cache {
                Some((t, v)) if t.elapsed() < std::time::Duration::from_secs(5) => v.clone(),
                _ => {
                    let v = crate::app::env_lines();
                    *cache = Some((std::time::Instant::now(), v.clone()));
                    v
                }
            }
        };
        // La cabecera de Sistema ya muestra versión, sistema y arquitectura.
        for line in &env[1..] {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(crate::app::redact_home(line))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                )
                .wrap(),
            );
        }
        if ui.link("github.com/josete734/cometa").clicked() {
            crate::app::open_url("https://github.com/josete734/cometa");
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            if widgets::touch(
                ui,
                Vec2::new(200.0, CONTROL_H_SM),
                "COPIAR DIAGNÓSTICO",
                "",
                Kind::Normal,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                app.copy_log(ui.ctx());
            }
            if widgets::touch(
                ui,
                Vec2::new(160.0, CONTROL_H_SM),
                "CARPETA DE DATOS",
                "",
                Kind::Ghost,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                app.open_config_dir();
            }
        });
        ui.label(
            egui::RichText::new(
                crate::i18n::t("El diagnóstico incluye fases y contadores. El registro completo se queda en tu equipo."),
            )
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            egui::CollapsingHeader::new(crate::i18n::t("Novedades de cada versión"))
                .default_open(false)
                .show(ui, |ui| {
                    static SECS: std::sync::OnceLock<Vec<(String, &'static str)>> =
                        std::sync::OnceLock::new();
                    let secs = SECS.get_or_init(|| changelog_sections(CHANGELOG));
                    for (i, (title, body)) in secs.iter().enumerate() {
                        egui::CollapsingHeader::new(title.as_str())
                            .default_open(i == 0)
                            .show(ui, |ui| markdown_lines(ui, body));
                    }
                });
            egui::CollapsingHeader::new(crate::i18n::t("Licencias"))
                .default_open(false)
                .show(ui, |ui| {
                    markdown_lines(
                        ui,
                        THIRD_PARTY.trim_start_matches("# Licencias de terceros"),
                    );
                    egui::CollapsingHeader::new(crate::i18n::t(
                        "Texto de la SIL Open Font License (Geist)",
                    ))
                    .default_open(false)
                    .show(ui, |ui| markdown_lines(ui, GEIST_OFL));
                    egui::CollapsingHeader::new("Inter · SIL Open Font License").show(ui, |ui| {
                        markdown_lines(ui, include_str!("../assets/fonts/OFL-Inter.txt"))
                    });
                    egui::CollapsingHeader::new("Lucide · ISC / MIT").show(ui, |ui| {
                        markdown_lines(ui, include_str!("../assets/grafito/Lucide.txt"))
                    });
                    egui::CollapsingHeader::new("Noto Sans SC · SIL Open Font License").show(
                        ui,
                        |ui| {
                            markdown_lines(ui, include_str!("../assets/fonts/OFL-SC.txt"));
                        },
                    );
                });
        });
    });
}

type DeviceList = Vec<(String, String)>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceKind {
    Serial,
    Video,
}

#[derive(Default)]
enum DeviceScan {
    #[default]
    Idle,
    Searching(std::thread::JoinHandle<DeviceList>),
    Ready(DeviceList),
    Failed,
}

/// Consultar los puertos o ejecutar FFmpeg puede tardar. Conserva también
/// una lista vacía hasta que el usuario solicite otra búsqueda.
#[derive(Default)]
pub struct DevicePicker {
    scan: DeviceScan,
    selected: String,
    video_label: String,
    manual: String,
    refresh: Option<std::thread::JoinHandle<DeviceList>>,
    last_scan: Option<std::time::Instant>,
    lost: bool,
}

impl DevicePicker {
    fn scanning(&self) -> bool {
        self.refresh.is_some() || matches!(self.scan, DeviceScan::Searching(_))
    }

    fn start(&mut self, probe: fn() -> DeviceList) {
        if self.scanning() {
            return;
        }
        self.last_scan = Some(std::time::Instant::now());
        self.scan = match std::thread::Builder::new()
            .name("cometa-devices".into())
            .spawn(probe)
        {
            Ok(worker) => DeviceScan::Searching(worker),
            Err(_) => DeviceScan::Failed,
        };
    }

    fn poll(&mut self, kind: DeviceKind) {
        if matches!(&self.scan, DeviceScan::Searching(worker) if worker.is_finished()) {
            let DeviceScan::Searching(worker) = std::mem::take(&mut self.scan) else {
                return;
            };
            self.scan = match worker.join() {
                Ok(items) => {
                    self.accept(kind, &items);
                    DeviceScan::Ready(items)
                }
                Err(_) => DeviceScan::Failed,
            };
        }
        if self.refresh.as_ref().is_some_and(|job| job.is_finished()) {
            let job = self.refresh.take().unwrap();
            self.scan = match job.join() {
                Ok(items) => {
                    self.accept(kind, &items);
                    DeviceScan::Ready(items)
                }
                Err(_) => DeviceScan::Failed,
            };
        }
    }

    // Neither a recycled index nor two rows with the same key identify the
    // source chosen by the user. Equal labels with distinct keys are valid.
    fn video_name<'a>(items: &'a [(String, String)], key: &str) -> Option<&'a str> {
        let mut matches = items.iter().filter(|(id, _)| id == key);
        let (_, label) = matches.next()?;
        (!key.is_empty() && matches.next().is_none()).then_some(label.as_str())
    }

    fn video_text(index: usize, key: &str, label: &str) -> String {
        let name = if label.trim().is_empty() || label == key {
            crate::i18n::t("Capturadora HDMI")
        } else {
            label
        };
        format!("{} · {name}", index + 1)
    }

    /// The lab and the closed picker share the same public device label.
    pub(crate) fn selected_video_text(&self) -> Option<String> {
        let id = self.selection()?;
        let items = self.devices();
        if items.is_empty() {
            // A manually entered DirectShow name can include private details.
            return Some(crate::i18n::t("Manual").to_owned());
        }
        let (index, (_, label)) = items.iter().enumerate().find(|(_, (key, _))| key == id)?;
        Some(Self::video_text(index, id, label))
    }

    fn accept(&mut self, kind: DeviceKind, items: &DeviceList) {
        if kind == DeviceKind::Video && !items.is_empty() {
            // A hidden DirectShow fallback must never become active again
            // when a later scan loses the enumerated device.
            if !self.manual.trim().is_empty() {
                self.selected.clear();
                self.video_label.clear();
                self.lost = true;
            }
            self.manual.clear();
        }
        let still_present = match kind {
            DeviceKind::Video => {
                Self::video_name(items, &self.selected) == Some(self.video_label.as_str())
            }
            DeviceKind::Serial => items.iter().any(|(id, _)| id == &self.selected),
        };
        if !self.selected.is_empty() && !still_present {
            self.selected.clear();
            self.video_label.clear();
            self.lost = true;
        }
        if !self.selected.is_empty() || self.lost {
            return;
        }
        let suggestion = match kind {
            DeviceKind::Video => {
                let Some(id) = cometa_core::drivers::capture::suggested_device(items) else {
                    return;
                };
                let Some(name) = Self::video_name(items, id) else {
                    return;
                };
                self.video_label = name.into();
                Some(id)
            }
            DeviceKind::Serial => {
                let mut radios = items.iter().filter(|(_, name)| crate::lab::radio(name));
                let first = radios.next();
                if first.is_some() && radios.next().is_none() {
                    first.map(|p| p.0.as_str())
                } else if items.len() == 1 && !crate::lab::flight_controller(&items[0].1) {
                    Some(items[0].0.as_str())
                } else {
                    None
                }
            }
        };
        self.selected = suggestion.unwrap_or_default().into();
    }

    pub(crate) fn devices(&self) -> &[(String, String)] {
        if let DeviceScan::Ready(items) = &self.scan {
            items
        } else {
            &[]
        }
    }

    pub(crate) fn discover(&mut self, kind: DeviceKind, enabled: bool) {
        self.poll(kind);
        if !enabled
            || self.scanning()
            || self.last_scan.is_some_and(|at| at.elapsed().as_secs() < 4)
        {
            return;
        }
        let probe: fn() -> DeviceList = match kind {
            DeviceKind::Video => cometa_core::drivers::capture::candidates,
            DeviceKind::Serial => cometa_core::drivers::crsf::candidates,
        };
        if !matches!(self.scan, DeviceScan::Ready(_)) {
            self.start(probe);
            return;
        }
        self.last_scan = Some(std::time::Instant::now());
        self.refresh = std::thread::Builder::new()
            .name("cometa-rescan".into())
            .spawn(probe)
            .ok();
    }

    fn selection(&self) -> Option<&str> {
        // DirectShow admite el nombre mostrado por Windows si la enumeración
        // del controlador no devuelve entradas. No se admiten opciones de audio.
        if matches!(&self.scan, DeviceScan::Ready(items) if items.is_empty())
            || matches!(self.scan, DeviceScan::Failed)
        {
            let name = self.manual.trim();
            return (!name.is_empty()
                && !name.contains(':')
                && !name.chars().any(char::is_control))
            .then_some(name);
        }
        (matches!(self.scan, DeviceScan::Ready(_)) && !self.selected.is_empty())
            .then_some(self.selected.as_str())
    }

    fn show(&mut self, ui: &mut Ui, kind: DeviceKind) {
        let serial = kind == DeviceKind::Serial;
        let (id, prompt, empty, probe): (_, _, _, fn() -> DeviceList) = if serial {
            (
                "crsf_port",
                "Elige un puerto",
                "Sin puertos serie",
                cometa_core::drivers::crsf::candidates,
            )
        } else {
            (
                "capture_device",
                "Elige una capturadora",
                "Sin capturadoras",
                cometa_core::drivers::capture::candidates,
            )
        };
        if matches!(self.scan, DeviceScan::Idle) {
            self.start(probe);
        }
        self.poll(kind);
        ui.horizontal(|ui| {
            let width = ui.available_width() - 112.0 - ui.spacing().item_spacing.x;
            let (items, fallback): (&[(String, String)], _) = match &self.scan {
                DeviceScan::Ready(list) if list.is_empty() => (&[], empty),
                DeviceScan::Ready(list) => (list, prompt),
                DeviceScan::Failed => (&[], "Error de búsqueda"),
                _ => (&[], "Buscando…"),
            };
            let name = if serial {
                self.selection().map(str::to_owned)
            } else {
                self.selected_video_text()
            }
            .unwrap_or_else(|| crate::i18n::t(fallback).to_owned());
            ui.add_enabled_ui(!items.is_empty(), |ui| {
                egui::ComboBox::from_id_salt(id)
                    .selected_text(name)
                    .width(width)
                    .truncate()
                    .show_ui(ui, |ui| {
                        for (index, (key, label)) in items.iter().enumerate() {
                            let text = if !serial {
                                Self::video_text(index, key, label)
                            } else if key == label || label.is_empty() {
                                key.clone()
                            } else {
                                format!("{key} · {label}")
                            };
                            let enabled = serial || Self::video_name(items, key).is_some();
                            if widgets::selectable_row(
                                ui,
                                &text,
                                serial,
                                &self.selected == key,
                                enabled,
                            )
                            .clicked()
                            {
                                ui.close();
                                self.selected.clone_from(key);
                                if !serial {
                                    self.video_label.clone_from(label);
                                }
                                self.lost = false;
                            }
                        }
                    });
            });
            if widgets::touch(
                ui,
                Vec2::new(112.0, CONTROL_H_SM),
                "Buscar",
                "",
                Kind::Normal,
                FONT_SMALL,
                0.0,
                !self.scanning(),
            )
            .clicked()
            {
                self.start(probe);
            }
        });
        if cfg!(windows)
            && !serial
            && (matches!(&self.scan, DeviceScan::Ready(items) if items.is_empty())
                || matches!(self.scan, DeviceScan::Failed))
        {
            ui.label(
                egui::RichText::new(crate::i18n::t("Conecta la capturadora y pulsa Buscar. Si no aparece: Configuración de Windows > Privacidad > Cámara > deja que las apps de escritorio usen la cámara."))
                    .font(proportional(FONT_SMALL))
                    .color(AMB),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.manual)
                    .char_limit(256)
                    .hint_text(crate::i18n::t("Nombre de la capturadora en Windows"))
                    .desired_width(ui.available_width()),
            );
        }
    }
}

/// Entrada HDMI-USB para el visor y la detección local.
fn settings_capture(app: &mut CometaApp, ui: &mut Ui) {
    if app.demo.is_some() {
        widgets::section(ui, "Capturadora HDMI", |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::t("Sal de la demo para conectar"))
                    .font(proportional(FONT_BODY))
                    .color(MUT),
            );
        });
        return;
    }
    if !cometa_core::drivers::capture::AVAILABLE {
        widgets::section(ui, "Capturadora HDMI", |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Esta compilación necesita FFmpeg para abrir una capturadora.",
                ))
                .font(proportional(FONT_SMALL))
                .color(AMB),
            );
        });
        return;
    }
    widgets::section(ui, "Capturadora HDMI", |ui| {
        ui.label(
            egui::RichText::new(
                crate::i18n::t("P1 HD VRX Standard · mini HDMI → HDMI → USB. Cam Link 4K y otras fuentes de vídeo del sistema. La captura añade retardo. No uses esta vista para pilotar."),
            )
            .font(proportional(FONT_LABEL))
            .color(MUT),
        );
        ui.add_enabled_ui(app.capture.is_none(), |ui| {
            app.capture_devices.show(ui, DeviceKind::Video)
        });
        let on = app.capture.is_some();
        let (label, sub, kind) = if on {
            ("CERRAR VÍDEO EXTERNO", "vuelve al del dron", Kind::Ghost)
        } else {
            ("ABRIR VÍDEO EXTERNO", "capturadora USB", Kind::Normal)
        };
        if widgets::touch(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H),
            label,
            sub,
            kind,
            FONT_SMALL,
            0.0,
            on || app.capture_devices.selection().is_some(),
        )
        .clicked()
        {
            let dev = app
                .capture_devices
                .selection()
                .unwrap_or_default()
                .to_owned();
            app.toggle_capture(dev, !on);
        }
        if let Some(src) = &app.capture {
            let (detail, live) = crate::capture::status_detail(src, app.video_live, app.fps);
            let detail = format!(
                "{detail} · {} {}",
                src.frames(),
                crate::i18n::t("Fotogramas")
            );
            ui.label(
                egui::RichText::new(crate::i18n::text(&detail))
                    .font(mono(FONT_SMALL))
                    .color(if live { GRN } else { AMB }),
            );
            ui.label(
                egui::RichText::new(format!(
                    "{}: {}",
                    crate::i18n::t("Formato negociado"),
                    if src.negotiated().is_empty() {
                        "—".to_string()
                    } else {
                        src.negotiated()
                    }
                ))
                .font(mono(FONT_SMALL))
                .color(MUT),
            );
            if crate::capture::low_space_warning() {
                ui.label(
                    egui::RichText::new(crate::capture::low_space_text())
                        .font(medium(FONT_SMALL))
                        .color(RED),
                );
            }
            if live {
                ui.horizontal(|ui| {
                    if let Some(texture) = app.video_tex.as_ref() {
                        ui.add(egui::Image::new(texture).max_size(Vec2::new(192.0, 108.0)));
                    }
                    if widgets::touch(
                        ui,
                        Vec2::new(ui.available_width(), CONTROL_H),
                        "Pantalla completa",
                        "F8",
                        Kind::Normal,
                        FONT_BODY,
                        0.0,
                        true,
                    )
                    .clicked()
                    {
                        app.set_immersive(ui.ctx(), true);
                    }
                });
            }
        }
    });
}
/// Cada etiqueta permanece junto a sus opciones, incluso a 960 × 600.
fn elrs_choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    options: &[(&str, T)],
) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(132.0, CONTROL_H_SM),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::text(label))
                        .font(medium(FONT_CAPTION))
                        .color(TXT),
                );
            },
        );
        let gap = ui.spacing().item_spacing.x;
        let width = (ui.available_width() + gap) / options.len() as f32 - gap;
        for &(name, choice) in options {
            let kind = if *value == choice {
                Kind::Selected
            } else {
                Kind::Ghost
            };
            if widgets::touch(
                ui,
                Vec2::new(width, CONTROL_H_SM),
                name,
                "",
                kind,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                *value = choice;
            }
        }
    });
}

fn settings_elrs(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Micro TX ELRS · 2,4 GHz", |ui| {
        if app.demo.is_some() {
            ui.label(
                egui::RichText::new(crate::i18n::t("Sal de la demo para conectar"))
                    .font(proportional(FONT_BODY))
                    .color(MUT),
            );
            return;
        }
        if app.is_elrs() {
            app.elrs_status(ui);
            return;
        }
        ui.label(
            egui::RichText::new(
                crate::i18n::t("Necesitas una interfaz CRSF. El USB de mantenimiento del módulo no garantiza control. El enlace se inicia en SEGURO."),
            )
            .font(proportional(FONT_LABEL))
            .color(MUT),
        );
        app.crsf_ports.show(ui, DeviceKind::Serial);
        elrs_choices(
            ui,
            "Canal ARM",
            &mut app.crsf_arm_channel,
            &[("CH5", 5), ("CH6", 6), ("CH7", 7), ("CH8", 8)],
        );
        elrs_choices(
            ui,
            "Velocidad (baudios)",
            &mut app.crsf_baud,
            &[
                ("921k", cometa_core::crsf::BAUD_DEFAULT),
                ("400k", cometa_core::crsf::BAUD_ALT),
            ],
        );
        let port = app.crsf_ports.selection();
        let enabled = port.is_some() && app.demo.is_none();
        if widgets::touch(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H_LG),
            "CONECTAR ELRS",
            if app.demo.is_some() {
                "sal de la demo para conectar"
            } else if enabled {
                "módulo CRSF por serie"
            } else {
                "selecciona un puerto serie"
            },
            Kind::Normal,
            FONT_SMALL,
            0.0,
            enabled,
        )
        .clicked()
        {
            let port = port.unwrap_or_default().to_owned();
            // Elegir el puerto en la lista es la elección explícita que pide la puerta;
            // aun así una controladora de vuelo no recibe nunca tramas CRSF.
            match cometa_core::ports::puerto_permitido(&port, true) {
                Ok(()) => app.connect(ConnectKind::Crsf {
                    port,
                    baud: app.crsf_baud,
                    arm_channel: app.crsf_arm_channel,
                }),
                Err(reason) => app.toast(format!("{port} · {reason}"), Tone::Warn),
            }
        }
    });
}

/// Hoja de atajos: hasta ahora solo existían como subtítulos sueltos en los
/// botones y en la tira del pie, así que había que memorizarlos. Una tabla
/// consultable, buscable desde el buscador de AJUSTES.
fn settings_shortcuts(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Atajos de teclado", |ui| {
        if app.is_elrs() {
            ui.label(egui::RichText::new(crate::i18n::t("ELRS · L mantiene el gas al mínimo hasta desarmar o hasta que subas el stick de gas por encima de tres cuartos 0,25 s. P guarda una foto si hay vídeo externo.")).font(medium(FONT_SMALL)).color(AMB));
        }
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().item_spacing.y = SPACE_1;
        for (grupo, filas) in [
            (
                "Vuelo",
                [
                    ("T", "Despegar"),
                    ("L", "Aterrizar"),
                    ("F", "Aterrizar ya (mantener 1 s)"),
                    ("R", "Grabar / parar"),
                    ("P", "Foto"),
                    ("K", "Solicitar un fotograma clave"),
                ]
                .as_slice(),
            ),
            (
                "Vista",
                [
                    ("H", "Mostrar / ocultar horizonte y rumbo"),
                    ("M", "Abrir / cerrar el menú"),
                    ("Tab", "SPORT / NORMAL"),
                    ("F8", "Vídeo con HUD esencial"),
                    ("F9", "Entrar o salir de la demo"),
                    ("F10", "Autopilot"),
                    ("Mayús + E", "Emisión"),
                    ("F11", "Pantalla completa"),
                    ("F12", "Preguntar al asistente por voz (mantener)"),
                ]
                .as_slice(),
            ),
            (
                "Menú",
                [
                    ("F1…F7", "Abrir cada pestaña"),
                    ("Esc", "Cerrar menú o diálogo"),
                ]
                .as_slice(),
            ),
            (
                "Teclado sin mando",
                [
                    ("W / S", "Stick izquierdo · vertical"),
                    ("A / D", "Stick izquierdo · horizontal"),
                    ("Flechas", "Stick derecho"),
                    ("Q / E", "Gimbal"),
                ]
                .as_slice(),
            ),
            (
                "Cruceta del mando",
                [
                    ("↑ ↓", "Pestaña anterior / siguiente"),
                    ("←", "Cerrar el menú"),
                ]
                .as_slice(),
            ),
        ] {
            if app.is_elrs() && grupo == "Vuelo" {
                continue;
            }
            ui.label(
                egui::RichText::new(crate::i18n::text(grupo))
                    .font(medium(FONT_CAPTION))
                    .color(TXT),
            );
            for (tecla, accion) in filas {
                if app.is_elrs() && matches!(*tecla, "Tab" | "Q / E") {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(88.0, 20.0),
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::t(tecla))
                                .font(mono_bold(FONT_SMALL))
                                .color(ACCENT),
                        ),
                    );
                    ui.label(
                        egui::RichText::new(crate::i18n::text(*accion))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    );
                });
            }
            ui.add_space(space(1));
        }
    });
    // Sesión fusionada aquí: antes era otra sección con dos botones que
    // alargaba el scroll de AJUSTES sin aportar.
    widgets::section(ui, "Sesión", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            if widgets::touch(
                ui,
                Vec2::new(160.0, CONTROL_H_LG),
                "SALIR DE COMETA",
                "",
                Kind::Danger,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                app.request_exit();
            }
            if widgets::touch(
                ui,
                Vec2::new(160.0, CONTROL_H_LG),
                "CARPETA DE DATOS",
                "ajustes y registro",
                Kind::Normal,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                app.open_config_dir();
            }
        });
    });
}

// ---------------------------------------------------------------------------
// REGISTRO
// ---------------------------------------------------------------------------

fn log(app: &mut CometaApp, ui: &mut Ui) {
    use crate::i18n::t;
    use cometa_core::logbuf::Level;
    let compact = ui.available_width() < 850.;
    let gap = if compact { 8. } else { 12. };
    let compact_title = if compact { 24. } else { 28. };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        ui.spacing_mut().item_spacing.x = gap;
        let action_w = ["Copiar","Guardar","Enviar","Carpeta","Limpiar"].into_iter().map(|label|ui.painter().layout_no_wrap(t(label).into(),medium(FONT_BODY),TXT).size().x+32.).fold(if compact {92.} else {110.},f32::max);
        let title_w = (ui.available_width() - 5. * (action_w + gap)).max(150.);
        ui.allocate_ui_with_layout(
            Vec2::new(title_w, TOUCH_MIN),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(title_w);
                ui.spacing_mut().item_spacing.y = 6.;
                ui.label(
                    egui::RichText::new(t("Registro"))
                        .font(head(compact_title))
                        .color(TXT),
                );
                ui.label(
                    egui::RichText::new(t("Eventos de esta sesión."))
                        .font(proportional(crate::theme::FONT_BODY))
                        .color(MUT),
                );
            },
        );
        // Both actions use the existing redacted diagnostic, never free text
        // or coordinates copied from the raw log.
        for (label, tip) in [
            ("Copiar", "Copia el diagnóstico sin datos personales"),
            ("Guardar", "Guarda el resumen de diagnóstico"),
            ("Enviar", "Revisa el diagnóstico redactado y abre una incidencia en GitHub. El formulario lo envías tú."),
            ("Carpeta", "Abre la carpeta de ajustes y logs"),
            ("Limpiar", "Vacía la vista del registro"),
        ] {
            let kind = if label == "Limpiar" {
                Kind::Ghost
            } else {
                Kind::Normal
            };
            if widgets::touch(
                ui,
                Vec2::new(action_w, TOUCH_MIN),
                label,
                "",
                kind,
                14.,
                0.,
                true,
            )
            .on_hover_text(t(tip))
            .clicked()
            {
                match label {
                    "Copiar" => app.copy_log(ui.ctx()),
                    "Guardar" => app.save_diagnostics(),
                    "Enviar" => app.open_send_diagnostics(),
                    "Carpeta" => app.open_config_dir(),
                    _ => app.clear_log(),
                }
            }
        }
    });
    if app.draw_control_history(ui) {
        return;
    }
    let old = (app.log_filter, app.log_query.clone());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        let item_w = if compact { 100. } else { 116. };
        let w = (ui.available_width() - 4. * (item_w + ui.spacing().item_spacing.x)).max(196.);
        widgets::text_field(ui, &mut app.log_query, "Buscar por hora o mensaje…", w);
        for (title, value) in [
            ("Todos", LogFilter::All),
            ("Info", LogFilter::Info),
            ("Avisos", LogFilter::Warn),
            ("Errores", LogFilter::Error),
        ] {
            let selected = app.log_filter == value;
            if widgets::touch(
                ui,
                Vec2::new(item_w, TOUCH_MIN),
                title,
                "",
                if selected {
                    Kind::Selected
                } else {
                    Kind::Ghost
                },
                FONT_BODY,
                0.,
                true,
            )
            .on_hover_text(t(if value == LogFilter::Warn {
                "Avisos y errores"
            } else {
                title
            }))
            .clicked()
            {
                app.log_filter = value;
            }
        }
    });
    let query = fold(app.log_query.trim());
    let visible = app
        .log_lines
        .iter()
        .rev()
        .filter(|l| {
            l.level >= app.log_filter.min_level()
                && (query.is_empty()
                    || l.stamp.contains(&query)
                    || fold(&crate::app::redact_home(&l.text)).contains(&query))
        })
        .collect::<Vec<_>>();
    let body_h =
        (ui.available_height() - TOUCH_MIN - 2. * ui.spacing().item_spacing.y - 36.).max(156.);
    let mut opened_now = false;
    let selected_id = ui.scope_id().with("selected_event");
    let mut selected = ui.data(|d| d.get_temp::<u64>(selected_id));
    let reset = old.0 != app.log_filter || old.1 != app.log_query;
    if reset {
        selected = None;
    }
    egui::Frame::new()
        .fill(G1)
        .stroke(Stroke::new(1., G2))
        .corner_radius(RADIUS_PANEL)
        .inner_margin(egui::Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            let mut list = ScrollArea::vertical()
                .id_salt("events")
                .auto_shrink([false, false])
                .max_height(body_h);
            if reset {
                list = list.vertical_scroll_offset(0.);
            }
            let h = if compact { 48. } else { 62. };
            if visible.is_empty() {
                ui.set_min_height(body_h);
                ui.add_space(14.);
                ui.label(
                    egui::RichText::new(t(if app.log_lines.is_empty() {
                        "La actividad de la sesión aparecerá aquí."
                    } else {
                        "Ningún mensaje coincide. Prueba otra búsqueda o restablece los filtros."
                    }))
                    .font(proportional(crate::theme::FONT_FIELD))
                    .color(MUT),
                );
            } else {
                list.show_rows(ui, h, visible.len(), |ui, range| {
                    for &line in &visible[range] {
                        let (level, ink, glyph) = match line.level {
                            Level::Debug => ("DEBUG", DIM, "ring"),
                            Level::Info => ("Info", MUT, "info"),
                            Level::Warn => ("Aviso", ICE, "alert"),
                            Level::Error => ("Error", RED_HI, "alert"),
                            Level::Crit => ("CRIT", RED_HI, "alert"),
                        };
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), h),
                            Sense::click(),
                        );
                        let p = ui.painter_at(r);
                        let text = crate::app::redact_home(&line.text);
                        let open = selected == Some(line.seq);
                        let level = t(level);
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::Button,
                                ui.is_enabled(),
                                open,
                                format!("{} · {level} · {text}", line.stamp),
                            )
                        });
                        let reveal = motion_bool(
                            ui.ctx(),
                            egui::Id::unique(("cometa_log_row", line.seq)),
                            open,
                            ui_reduced(ui),
                            MOTION_FAST,
                        );
                        if reveal > 0.0 {
                            p.rect_filled(r, RADIUS, mix(G3, ICE_BG, reveal));
                        } else if resp.hovered() {
                            p.rect_filled(r, RADIUS, G3);
                        }
                        if resp.has_focus() {
                            p.rect_stroke(r, RADIUS, Stroke::new(3., ACCENT), StrokeKind::Inside);
                        }
                        p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1., G2));
                        let left = r.left_center() + Vec2::new(6., 0.);
                        p.text(
                            left,
                            Align2::LEFT_CENTER,
                            &line.stamp,
                            mono(crate::theme::FONT_BADGE),
                            MUT,
                        );
                        widgets::icon(&p, glyph, left + Vec2::new(122., 0.), 18., ink);
                        p.text(
                            left + Vec2::new(140., 0.),
                            Align2::LEFT_CENTER,
                            level,
                            head(crate::theme::FONT_BADGE),
                            ink,
                        );
                        let start = if compact { 274. } else { 288. };
                        let font = proportional(if compact { 14. } else { 15. });
                        let shown = elide(ui, &text, &font, r.width() - start - 48.);
                        p.text(
                            left + Vec2::new(start, 0.),
                            Align2::LEFT_CENTER,
                            shown,
                            font,
                            TXT,
                        );
                        crate::brand::glyph(
                            &p,
                            if open {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            r.right_center() - Vec2::new(18., 0.),
                            18.,
                            MUT,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            selected = (!open).then_some(line.seq);
                            opened_now = !open;
                        }
                    }
                });
            }
        });
    if let Some(line) = visible.iter().find(|line| Some(line.seq) == selected) {
        ui.data_mut(|d| d.insert_temp(selected_id, line.seq));
        let full = crate::app::redact_home(&line.text);
        let detail = ui.add(
            egui::Label::new(
                egui::RichText::new(full)
                    .font(mono(crate::theme::FONT_BADGE))
                    .color(TXT),
            )
            .wrap(),
        );
        if opened_now {
            detail.scroll_to_me(None);
        }
    } else {
        ui.data_mut(|d| d.remove::<u64>(selected_id));
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        let (warns, errs) = app.log_counts;
        ui.label(
            egui::RichText::new(format!(
                "{} {}   /   {} {warns}   /   {} {errs}",
                t("Filas visibles"),
                visible.len(),
                t("Avisos"),
                t("Errores")
            ))
            .font(medium(FONT_BODY))
            .color(MUT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::pill_button(
                ui,
                "Restablecer filtros",
                Kind::Ghost,
                !app.log_query.is_empty() || app.log_filter != LogFilter::All,
            )
            .clicked()
            {
                app.log_filter = LogFilter::All;
                app.log_query.clear();
            }
        });
    });
}

// ---------------------------------------------------------------------------
// MANDO
// ---------------------------------------------------------------------------

/// Stick mode the link uses right now. ELRS keeps the previous one until
/// control is turned on again, while the settings may already hold the new one.
fn live_mode(app: &CometaApp) -> u8 {
    if app.is_elrs() {
        app.controller
            .shared()
            .map(|shared| lock(&shared.controls).control_mode)
            .unwrap_or(app.settings.mode)
    } else {
        app.settings.mode
    }
}

/// Refleja la asignación del enlace: en modo 1 CRSF intercambia los
/// canales verticales y el enlace Wi-Fi intercambia ambos sticks.
fn stick_labels(mode: u8, method: &str) -> (&'static str, &'static str) {
    match (mode, method) {
        (1, "crsf") => ("cabeceo ↕ · guiñada ↔", "gas ↕ · alabeo ↔"),
        (1, _) => ("cabeceo ↕ · alabeo ↔", "gas ↕ · guiñada ↔"),
        _ => ("gas ↕ · guiñada ↔", "cabeceo ↕ · alabeo ↔"),
    }
}

fn pad(app: &mut CometaApp, ui: &mut Ui) {
    heading(ui, "Mando", "Conexión y asignación de botones");
    let current = app.settings.input_source;
    let blocked = app.input_switch_block();
    let hint = blocked.clone().unwrap_or_default();
    widgets::section(ui, "Fuente de control", |ui| {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Se cambia solo en tierra, con SEGURO activo y 0,25 s de neutro. \
                 Con Teclado, Y/B/Vista del mando no despegan ni aterrizan.",
            ))
            .font(proportional(FONT_LABEL))
            .color(MUT),
        );
        let enabled = !app.is_elrs() && blocked.is_none();
        let gap = ui.spacing().item_spacing.x;
        let width = ((ui.available_width() - gap) * 0.5).max(90.);
        let options = [
            (
                "MANDO".to_string(),
                cometa_core::settings::InputSource::Gamepad,
            ),
            (
                "TECLADO".to_string(),
                cometa_core::settings::InputSource::Keyboard,
            ),
        ];
        let picked = ui
            .add_enabled_ui(enabled, |ui| {
                widgets::segmented_sized(ui, &options, current, width, TOUCH_MIN)
            })
            .inner;
        if let Some(source) = picked.filter(|source| *source != current) {
            app.set_input_source(source);
        }
        ui.label(
            egui::RichText::new(crate::i18n::text(format!(
                "Activa ahora: {}",
                current.label_es()
            )))
            .font(crate::theme::mono(FONT_LABEL))
            .color(if app.is_elrs() { MUT } else { TXT }),
        );
        if !enabled && !hint.is_empty() {
            ui.label(
                egui::RichText::new(crate::i18n::text(hint))
                    .font(proportional(FONT_LABEL))
                    .color(AMB),
            );
        }
    });
    if app.at_start() && app.pad_reading.is_some() && app.pad_wizard.is_none() {
        use crate::i18n::t;
        if let Some(check) = &app.pad_check {
            let remaining = cometa_core::sticks::BUTTON_NAMES
                .into_iter()
                .filter_map(|(mask, label)| (check.buttons & mask == 0).then_some(label))
                .collect::<Vec<_>>()
                .join(" ");
            ui.label(t(
                "Centra los sticks, recorre los extremos, pulsa los botones y suelta todo.",
            ));
            ui.label(format!("{} / 10 · {remaining}", check.axes.count_ones()));
            if check.complete() {
                ui.colored_label(GRN, t("Comprobación completada"));
            }
            if widgets::pill_button(ui, "Cerrar", Kind::Normal, true).clicked() {
                app.pad_check = None;
            }
            return;
        }
        if widgets::pill_button(ui, "Comprobar mando", Kind::Normal, true).clicked() {
            app.pad_check = Some(Default::default());
            return;
        }
    }
    let reading = app.pad_reading;
    let slot = reading.and_then(|p| p.slot);
    let other_slots: Vec<u8> = app
        .controller
        .gamepad
        .other_slots()
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    let pads = app.controller.gamepad.pads();
    if app.pad_wizard.is_some() {
        crate::pad_wizard::show(app, ui);
        return;
    }
    if app
        .controller
        .snapshot()
        .is_some_and(|snap| snap.awaiting_neutral)
    {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "NEUTRO REQUERIDO: devuelve los sticks al centro.",
            ))
            .font(head(crate::theme::FONT_FIELD))
            .color(RED),
        );
    }
    pair(
        app,
        ui,
        |app, ui| {
            let active = pads.iter().find(|p| p.active);
            ui.label(
                egui::RichText::new(crate::i18n::text(match (reading, active, slot) {
                    (Some(_), Some(p), _) => format!("Mando conectado · {}", p.name),
                    (Some(_), None, Some(slot)) => format!("Mando conectado · XInput {slot}"),
                    (Some(_), None, None) => "Mando conectado".to_string(),
                    // A radio's throttle without a spring gives no reading until it moves.
                    (None, Some(p), _) => {
                        format!("Mueve los sticks: aún no se sabe dónde están · {}", p.name)
                    }
                    (None, None, _) => "Sin mando".to_string(),
                }))
                .font(head(FONT_BODY))
                .color(if reading.is_some() { GRN } else { MUT }),
            );
            pad_profiles(app, ui, &pads);

            if let Some(p) = reading {
                instruments::controls(ui, p, app.settings.deadzone as f32);
                if widgets::touch(
                    ui,
                    Vec2::new(ui.available_width(), CONTROL_H_LG),
                    "PROBAR VIBRACIÓN",
                    "",
                    Kind::Ghost,
                    FONT_LABEL,
                    0.,
                    true,
                )
                .clicked()
                {
                    app.controller.gamepad.rumble(0.8, 300);
                }
            } else {
                instruments::unlinked(ui);
                ui.label(
                    egui::RichText::new(crate::i18n::t("Cómo conectar el mando"))
                        .font(head(crate::theme::FONT_BAR))
                        .color(TXT),
                );
                for line in [
                    "Conecta el mando por USB o enlázalo por Bluetooth en el sistema.",
                    "Mientras tanto: teclado (W/S A/D, flechas).",
                ] {
                    ui.label(
                        egui::RichText::new(crate::i18n::t(line))
                            .font(proportional(crate::theme::FONT_BODY))
                            .color(MUT),
                    );
                }
                if cfg!(windows) {
                    ui.collapsing("Legion Go", |ui| {
                        for line in [
                            "Mandos acoplados o encendidos (Legion L/R, 3 s); luz en verde fijo.",
                            "Modo X-input: mantén Legion L + RB 1 s; interruptor FPS del mando derecho en OFF.",
                        ] {
                            ui.label(egui::RichText::new(crate::i18n::t(line)).font(proportional(crate::theme::FONT_BODY)).color(MUT));
                        }
                    });
                }
                if widgets::touch(
                    ui,
                    Vec2::new(ui.available_width(), TOUCH_MIN),
                    "Atajos de teclado",
                    "",
                    Kind::Normal,
                    14.,
                    0.,
                    true,
                )
                .clicked()
                {
                    app.show_settings(SettingsPage::Keys);
                }
            }

            if cfg!(windows)
                || reading.is_some()
                || !other_slots.is_empty()
                || app.controller.snapshot().is_some()
            {
                ui.collapsing(crate::i18n::t("Diagnóstico"), |ui| {
                    widgets::dense(ui, |ui| pad_diagnostics(app, ui, &other_slots));
                });
            }
        },
        |app, ui| pad_map(app, ui, &pads),
    );
    if cfg!(windows) {
        let hogs = app.pad_hogs.clone();
        if !hogs.is_empty() {
            ui.add_space(space(1));
            egui::Frame::new()
                .fill(AMB_BG)
                .stroke(Stroke::new(1.0, AMB_LINE))
                .corner_radius(CornerRadius::same(RADIUS))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::text(format!(
                            "{} está abierto y puede quedarse el mando (Steam Input). \
                             Ciérralo para que XInput llegue a Cometa.",
                            hogs.join(", ")
                        )))
                        .font(proportional(FONT_SMALL))
                        .color(AMB),
                    );
                    if widgets::touch(
                        ui,
                        Vec2::new(170.0, CONTROL_H_LG),
                        "CERRAR STEAM",
                        "devuelve el mando",
                        Kind::Warn,
                        FONT_SMALL,
                        0.0,
                        true,
                    )
                    .clicked()
                    {
                        app.confirm_steam();
                    }
                });
        }
    }
}

fn pad_diagnostics(app: &CometaApp, ui: &mut Ui, other_slots: &[u8]) {
    let reading = app.pad_reading;
    let slot = reading.and_then(|p| p.slot);
    if !other_slots.is_empty() {
        ui.label(
            egui::RichText::new(format::pad_diagnostics(slot, other_slots, &app.pad_hogs))
                .font(mono(FONT_LABEL))
                .color(MUT),
        );
    }
    if cfg!(windows) {
        ui.label(
            egui::RichText::new(crate::i18n::text(format!(
                "Legion HID: {} · movimiento reciente: {}",
                cometa_core::legion_hid::status_text(),
                if cometa_core::legion_hid::moved_recently(1.0) {
                    "sí"
                } else {
                    "no"
                }
            )))
            .font(mono(FONT_LABEL))
            .color(MUT),
        );
    }
    if let Some(p) = reading {
        ui.label(
            egui::RichText::new(crate::i18n::text(format!(
                "paquete {} · LT {:.2} · RT {:.2} · botones {:#06x}",
                p.packet, p.lt, p.rt, p.buttons
            )))
            .font(mono(FONT_LABEL))
            .color(MUT),
        );
    }
    if let Some(snap) = app.controller.snapshot() {
        let [r, pch, t, y] = snap.last_sticks;
        ui.label(
                egui::RichText::new(crate::i18n::text(format!(
                    "SALIDA · roll {r} · pitch {pch} · gas {t} · yaw {y}\n{} {:.0} % · expo {:.0} % · MODO {} · {}",
                    if snap.sport_mode { "SPORT" } else { "NORMAL" },
                    snap.gain * 100.0,
                    app.settings.expo * 100.0,
                    app.settings.mode,
                    if snap.awaiting_neutral {
                        "NEUTRO REQUERIDO"
                    } else {
                        "NEUTRO CORRECTO"
                    }
                )))
                .font(mono(FONT_LABEL))
                .color(MUT),
            );
    }
}

fn pad_map(app: &CometaApp, ui: &mut Ui, pads: &[cometa_core::padmap::PadInfo]) {
    let mode = live_mode(app);
    let (left, right) = stick_labels(mode, &app.snapshot.method);
    widgets::section(ui, &format!("Asignación · Modo {mode}"), |ui| {
        let entries = [
            ("Stick izq.", left),
            ("Stick der.", right),
            ("LT / LB", "gimbal abajo"),
            ("RT / RB", "gimbal arriba"),
            ("Y", "despegar"),
            ("B", "aterrizar"),
            ("Botón Vista", "aterrizar ya (mantener 1 s)"),
            ("Botón Menú", "modo sport"),
            ("A", "foto"),
            ("X", "grabar vídeo"),
            ("Cruceta ↑/↓", "cambiar de pestaña"),
        ];
        let entries = if app.is_elrs() {
            &entries[..2]
        } else {
            &entries[..]
        };
        let compact = ui.available_width() < 400.;
        ui.spacing_mut().item_spacing.y = 0.;
        let key_width = (ui.available_width() * 0.32).min(146.);
        for (key, action) in entries {
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = if compact { 28. } else { 36. };
                let label = crate::i18n::t(key);
                let key_font = mono_bold(if compact { 12. } else { 13. });
                let galley = ui
                    .painter()
                    .layout_no_wrap(label.to_string(), key_font.clone(), TXT);
                let (r, resp) = ui.allocate_exact_size(
                    Vec2::new(key_width, ui.spacing().interact_size.y),
                    Sense::hover(),
                );
                let w = (galley.size().x + 14.).clamp(23., r.width());
                let cap = Rect::from_center_size(
                    r.left_center() + Vec2::new(w / 2., 0.),
                    Vec2::new(w, if compact { 22. } else { 26. }),
                );
                let shown = elide(ui, label, &key_font, w - 6.);
                if shown != label {
                    resp.on_hover_text(label);
                }
                ui.painter()
                    .rect(cap, 5, G3, Stroke::new(1., EDGE), StrokeKind::Inside);
                ui.painter()
                    .text(cap.center(), Align2::CENTER_CENTER, shown, key_font, TXT);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(crate::i18n::text(*action))
                            .font(proportional(if compact { 13. } else { 14. }))
                            .color(MUT),
                    )
                    .wrap(),
                );
            });
        }
        ui.spacing_mut().item_spacing.y = 8.;
        ui.add_space(12.);
        if pads.iter().any(|p| p.active && p.custom) {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Con perfil propio, cada acción va en el control que elegiste en el asistente.",
                ))
                .font(proportional(FONT_LABEL))
                .color(MUT),
            );
        }
        ui.label(
            egui::RichText::new(crate::i18n::t(if cfg!(windows) {
                "En SEGURO los sticks no se envían al dron. Botones traseros de la Legion \
                 (Y1–Y3, M2, M3) y la rueda no llegan por XInput: asígnalos a teclas en \
                 Legion Space."
            } else {
                "En SEGURO los sticks no se envían al dron."
            }))
            .font(proportional(FONT_LABEL))
            .color(MUT),
        );
    });
}

/// Which controller flies, and its map: a known layout, one made with the wizard, or
/// none (an RC radio or an unknown pad: the wizard maps it).
fn pad_profiles(app: &mut CometaApp, ui: &mut Ui, pads: &[cometa_core::padmap::PadInfo]) {
    let linked = app.demo.is_none() && format::in_link(app.snapshot.stage);
    let wizard = app.pad_wizard.is_some();
    if pads.len() > 1 {
        for p in pads {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                ui.label(
                    egui::RichText::new(&p.name)
                        .font(proportional(FONT_BODY))
                        .color(if p.active { TXT } else { MUT }),
                );
                if p.active {
                    widgets::chip(ui, "ACTIVO", Tone::Ok, 22.0, mono_bold(FONT_LABEL));
                } else if widgets::touch(
                    ui,
                    Vec2::new(170.0, CONTROL_H),
                    "USAR ESTE",
                    if linked { "desconecta el dron" } else { "" },
                    Kind::Normal,
                    FONT_LABEL,
                    0.0,
                    // Switching pads mid-flight would hand the sticks over without neutral.
                    !wizard && !linked,
                )
                .clicked()
                {
                    app.controller.gamepad.select(p.slot);
                }
            });
        }
    }
    let Some(active) = pads.iter().find(|p| p.active) else {
        return;
    };
    if wizard {
        return;
    }
    let (text, color) = if active.custom {
        ("Perfil propio, hecho con el asistente.", GRN)
    } else if active.known {
        ("Asignación estándar reconocida.", MUT)
    } else {
        (
            "Mando sin perfil conocido: los sticks pueden no corresponder. \
             Configúralo con el asistente.",
            AMB,
        )
    };
    ui.label(
        egui::RichText::new(crate::i18n::t(text))
            .font(proportional(FONT_SMALL))
            .color(color),
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        if widgets::touch(
            ui,
            Vec2::new(170.0, CONTROL_H_LG),
            if active.custom {
                "RECONFIGURAR"
            } else {
                "CONFIGURAR"
            },
            if linked {
                "desconecta el dron"
            } else {
                "asistente de mando"
            },
            if active.known || active.custom {
                Kind::Normal
            } else {
                Kind::Primary
            },
            FONT_LABEL,
            0.0,
            !linked,
        )
        .clicked()
        {
            app.pad_wizard = Some(crate::pad_wizard::Wizard::new(
                active.key.clone(),
                active.name.clone(),
            ));
        }
        // A map never changes under a drone on the link: the sticks would jump.
        if active.custom
            && widgets::touch(
                ui,
                Vec2::new(170.0, CONTROL_H_LG),
                "BORRAR PERFIL",
                "",
                Kind::Ghost,
                FONT_LABEL,
                0.0,
                !linked,
            )
            .clicked()
        {
            match app.controller.gamepad.set_map(&active.key, None) {
                Ok(()) => app.toast("Perfil borrado: vuelve la asignación estándar", Tone::Ok),
                Err(e) => app.toast(format!("No se pudo borrar el perfil: {e}"), Tone::Danger),
            }
        }
    });
}

/// La foto de la sesión, si la hay, para el fallback del botón FOTO.
pub fn _photo_fallback(frame: Option<&RgbFrame>) -> Option<RgbFrame> {
    frame.cloned()
}

/// FAUNA: detección YOLO experimental y avistamientos guardados en la sesión.
fn fauna(app: &mut CometaApp, ui: &mut Ui) {
    if app.library.open {
        crate::models::store(app, ui);
        return;
    }
    if app.library.examples_open {
        crate::models::gallery(app, ui);
        return;
    }
    heading(
        ui,
        "Visión",
        "Detección local sobre el vídeo. El análisis es independiente de los controles de vuelo.",
    );
    let cat = app.library.catalog.clone();
    let activos = crate::models::active(app);
    pair(
        app,
        ui,
        |app, ui| {
            let width = ui.available_width();
            let size = Vec2::new(width, width * 9. / 16.);
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter_at(r);
            p.rect_filled(r, RADIUS, G0);
            if let Some((id, dims)) = app.video_image().filter(|(_, s)| s.x > 0. && s.y > 0.) {
                let frame = Rect::from_center_size(
                    r.center(),
                    dims * (size.x / dims.x).min(size.y / dims.y),
                );
                p.image(
                    id,
                    frame,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                    egui::Color32::WHITE,
                );
            } else {
                widgets::icon(&p, "camera", r.center() - Vec2::new(0., 18.), 26., DIM);
                p.text(
                    r.center() + Vec2::new(0., 18.),
                    Align2::CENTER_CENTER,
                    crate::i18n::t("Sin vídeo"),
                    medium(crate::theme::FONT_FIELD),
                    MUT,
                );
            }
            if let Some(on) = widgets::switch(
                ui,
                "Activar detección",
                "Analiza hasta 12 imágenes por segundo",
                app.settings.detect,
            ) {
                app.request_vision(on);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                if widgets::touch(
                    ui,
                    Vec2::new(w, TOUCH_MIN),
                    "Ver ejemplos",
                    "",
                    Kind::Normal,
                    FONT_BODY,
                    0.,
                    true,
                )
                .clicked()
                {
                    app.library.examples_open = true;
                }
                if widgets::touch(
                    ui,
                    Vec2::new(w, TOUCH_MIN),
                    "Tienda de modelos",
                    "",
                    Kind::Primary,
                    FONT_BODY,
                    0.,
                    true,
                )
                .clicked()
                {
                    app.library.browse_task(app.settings.detect_mode);
                }
            });
            let has_engine = cat.models.iter().any(|d| {
                activos.contains(&d.spec.id) && crate::models::supports(d, app.settings.detect_mode)
            });
            if !has_engine {
                ui.colored_label(
                    if app.settings.detect { AMB } else { ICE },
                    crate::i18n::t("No hay un modelo activo compatible con este modo."),
                );
            }
            if let Some(service) = &app.detection {
                for (model, (provider, reason)) in cat
                    .models
                    .iter()
                    .filter(|d| {
                        activos.contains(&d.spec.id)
                            && crate::models::supports(d, app.settings.detect_mode)
                    })
                    .zip(service.status())
                {
                    let ready = !provider.is_empty() && reason.is_empty();
                    let detail = if ready {
                        provider
                    } else if reason.is_empty() {
                        "Cargando…".into()
                    } else {
                        reason
                    };
                    ui.label(
                        egui::RichText::new(crate::i18n::text(format!(
                            "{} · {detail}",
                            model.spec.display_name
                        )))
                        .font(proportional(FONT_SMALL))
                        .color(if ready { GRN } else { AMB }),
                    );
                }
            }
            ui.add_space(space(1));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                if let Some(det) = &app.detection {
                    if app.current_detection().is_some() {
                        if let Ok(tracks) = det.tracker.try_lock() {
                            ui.label(format!(
                                "{} · {}/{}",
                                crate::i18n::t("Seguimientos confirmados"),
                                tracks.confirmed_tracks(),
                                tracks.live_tracks()
                            ));
                        }
                    }
                    if det.late_frames() > 0 {
                        ui.colored_label(
                            AMB,
                            format!(
                                "{} · {}",
                                crate::i18n::t("Descartados por antigüedad (>500 ms)"),
                                det.late_frames()
                            ),
                        );
                    }
                    let reason = det.unavailable_reason();
                    let current = app.current_detection().is_some();
                    let estado = if !app.settings.detect {
                        "apagada".to_string()
                    } else if !has_engine {
                        "sin modelo".into()
                    } else if !reason.is_empty() {
                        format!("no disponible: {reason}")
                    } else if current {
                        let (_, _, fps) = det.latest();
                        format!("activa · {fps:.1} por segundo")
                    } else if app.video_live {
                        "Sin datos".into()
                    } else {
                        "activa · esperando vídeo".into()
                    };
                    let nombres: Vec<&str> = cat
                        .models
                        .iter()
                        .filter(|d| activos.contains(&d.spec.id))
                        .map(|d| d.spec.display_name.as_str())
                        .collect();
                    let modelos = if nombres.is_empty() {
                        String::new()
                    } else {
                        format!("{} · ", nombres.join(" + "))
                    };
                    widgets::chip(
                        ui,
                        &format!(
                            "{} · {modelos}{} {:.2}",
                            crate::i18n::text(estado),
                            crate::i18n::t("Umbral"),
                            app.settings.detect_conf
                        ),
                        if has_engine && current {
                            Tone::Ok
                        } else {
                            Tone::Quiet
                        },
                        24.0,
                        mono(FONT_SMALL),
                    );
                }
                if app.settings.detect {
                    widgets::chip(ui, "experimental", Tone::Warn, 24.0, mono(FONT_SMALL));
                }
                if widgets::touch(
                    ui,
                    Vec2::new(200.0, CONTROL_H),
                    "MARCAR AVISTAMIENTO",
                    "foto del frame actual",
                    Kind::Normal,
                    FONT_SMALL,
                    0.0,
                    app.camera_frame().is_some(),
                )
                .on_disabled_hover_text(crate::i18n::t("Requiere vídeo real"))
                .clicked()
                {
                    app.mark_sighting();
                }
            });
            ui.add_space(space(1));
        },
        |app, ui| {
            // MODO primero (qué busca), motor detrás.
            ui.label(
                egui::RichText::new(crate::i18n::t("Qué debe detectar"))
                    .font(head(FONT_TITLE))
                    .color(TXT),
            );
            let modos: Vec<(String, cometa_core::detect::DetectMode)> =
                cometa_core::detect::DetectMode::ALL
                    .into_iter()
                    .map(|m| (m.label().to_string(), m))
                    .collect();
            if let Some(m) = widgets::segmented_sized(
                ui,
                &modos,
                app.settings.detect_mode,
                ((ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0).floor(),
                CONTROL_H,
            ) {
                app.edit_settings(|st| st.detect_mode = m);
                // El modo elige el motor por defecto, pero solo si el suyo está.
                if let Some(d) = cat
                    .by_id(m.default_model())
                    .filter(|d| crate::models::supports(d, m))
                    .or_else(|| cat.models.iter().find(|d| crate::models::supports(d, m)))
                {
                    app.set_vision_models(std::slice::from_ref(&d.spec.id));
                } else {
                    app.reload_vision();
                }
                return;
            }
            ui.label(
                egui::RichText::new(crate::i18n::text(app.settings.detect_mode.hint()))
                    .font(proportional(FONT_LABEL))
                    .color(MUT),
            );
            ui.add_space(space(1));

            ui.label(
                egui::RichText::new(crate::i18n::t("Motor de detección"))
                    .font(head(FONT_TITLE))
                    .color(TXT),
            );
            let mut elegidos = activos.clone();
            let mut cambio = false;
            // Último modelo pulsado: su detalle va en una línea bajo las tarjetas.
            let detail_id = ui.make_persistent_id("vision_detail_model");
            let mut detalle: String = ui
                .data(|d| d.get_temp(detail_id))
                .unwrap_or_else(|| activos.first().cloned().unwrap_or_default());
            let cols = if ui.available_width() >= 610.0 {
                3.0
            } else {
                2.0
            };
            let model_w = (ui.available_width() - (cols - 1.0) * SPACE_2) / cols;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H;
                for d in cat
                    .models
                    .iter()
                    .filter(|d| crate::models::matches_mode(d, app.settings.detect_mode))
                {
                    let sel = d.is_available() && activos.contains(&d.spec.id);
                    let kind = if sel { Kind::Selected } else { Kind::Normal };
                    let sub = crate::models::status(d);
                    // Marca visible de selección, no solo el color.
                    let name = crate::i18n::t(&d.spec.display_name);
                    let titulo = if sel {
                        format!("● {name}")
                    } else {
                        name.to_string()
                    };
                    let resp = widgets::touch(
                        ui,
                        Vec2::new(model_w, CONTROL_H),
                        &titulo,
                        &sub,
                        kind,
                        FONT_SMALL,
                        0.0,
                        d.is_available(),
                    );
                    if resp.hovered() || resp.clicked() {
                        detalle = d.spec.id.clone();
                    }
                    if resp.clicked() && d.is_available() {
                        if sel {
                            elegidos.retain(|id| *id != d.spec.id);
                        } else {
                            elegidos.push(d.spec.id.clone());
                        }
                        cambio = true;
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(detail_id, detalle.clone()));
            if let Some(d) = cat.models.iter().find(|d| d.spec.id == detalle) {
                let texto = if d.is_available() {
                    format!(
                        "{} · {} · {}",
                        d.spec
                            .classes
                            .iter()
                            .map(|name| crate::i18n::t(name))
                            .collect::<Vec<_>>()
                            .join(", "),
                        crate::i18n::t(d.spec.license.as_deref().unwrap_or("sin licencia")),
                        d.spec.file
                    )
                } else {
                    crate::i18n::text(d.available.reason())
                };
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(texto)
                            .font(proportional(FONT_LABEL))
                            .color(MUT),
                    )
                    .truncate(),
                );
            }
            if cambio {
                if !elegidos
                    .iter()
                    .any(|id| cat.by_id(id).is_some_and(|d| d.is_available()))
                {
                    app.toast(
                        "Mantén al menos un modelo seleccionado o apaga Visión",
                        Tone::Info,
                    );
                } else {
                    elegidos.retain(|id| cat.by_id(id).is_some_and(|d| d.is_available()));
                    app.set_vision_models(&elegidos);
                }
            }
            // Coste explícito: dos motores en una GPU no suman FPS.
            let disponibles = cat
                .models
                .iter()
                .filter(|d| crate::models::supports(d, app.settings.detect_mode))
                .count();
            if disponibles == 0 {
                ui.label(egui::RichText::new(crate::i18n::text(if app.demo.is_some() {
                "La demo usa el vídeo local y no guarda avistamientos. Para detectar, descarga un modelo."
            } else {
                "Cometa no incluye modelos de visión. Descarga uno: se baja la última versión publicada y se verifica en este equipo."
            })).font(proportional(FONT_SMALL)).color(MUT));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H;
                    if ui
                        .link(crate::i18n::t("Guía de instalación de modelos"))
                        .clicked()
                    {
                        crate::app::open_url(
                            "https://github.com/josete734/cometa/blob/main/docs/vision.md",
                        );
                    }
                });
            } else if activos.len() > 1 {
                let disponibles = activos.len();
                ui.label(
                    egui::RichText::new(crate::i18n::text(format!(
                        "Con {disponibles} motores el análisis se reparte: en esta GPU no \
                     hay más análisis por segundo, solo menos de cada uno."
                    )))
                    .font(proportional(FONT_LABEL))
                    .color(MUT),
                );
            }
            egui::CollapsingHeader::new(crate::i18n::t("Avanzado · umbral"))
                .default_open(false)
                .show(ui, |ui| {
                    if !cat.warning.is_empty() {
                        ui.label(
                            egui::RichText::new(crate::i18n::text(&cat.warning))
                                .font(proportional(FONT_LABEL))
                                .color(AMB),
                        );
                    }
                    if let Some(conf) = widgets::stepper(
                        ui,
                        "Umbral",
                        "Confianza mínima para mostrar una caja",
                        app.settings.detect_conf,
                        0.05,
                        0.95,
                        0.05,
                        &|v| format!("{v:.2}"),
                    ) {
                        app.edit_settings(|s| s.detect_conf = conf);
                        if let Some(det) = &app.detection {
                            det.apply(app.settings.detect, conf);
                        }
                    }
                });
            if let Some(v) = widgets::switch(
                ui,
                "Vibración al avistar",
                "El mando vibra cuando se confirma un avistamiento",
                app.settings.detect_vibration,
            ) {
                app.edit_settings(|s| s.detect_vibration = v);
            }
            // Leyenda por clase: el mismo color que el overlay del vídeo.
            let clases = cometa_core::detect::DetectorClasses::current();
            if app.settings.detect && !clases.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Detecciones"))
                            .font(proportional(FONT_LABEL))
                            .color(MUT),
                    );
                    for c in clases.iter() {
                        if !app.settings.detect_mode.shows(c) {
                            continue;
                        }
                        let (color, nombre) = match c.to_lowercase().as_str() {
                            "persona" | "person" => (ACCENT, c.as_str()),
                            "animal" | "copa" => (GRN, c.as_str()),
                            "fuego" | "fire" => (RED_HI, c.as_str()),
                            "humo" | "smoke" => (AMB, c.as_str()),
                            "vehiculo" | "vehicle" | "car" | "coche" => (MUT, "vehículo"),
                            _ => (MUT, c.as_str()),
                        };
                        ui.label(
                            egui::RichText::new(crate::i18n::text(format!("● {nombre}")))
                                .font(mono(FONT_LABEL))
                                .color(color),
                        );
                    }
                });
                let ocultas: Vec<&String> = clases
                    .iter()
                    .filter(|c| !app.settings.detect_mode.shows(c))
                    .collect();
                if !ocultas.is_empty() {
                    ui.label(
                        egui::RichText::new(crate::i18n::text(format!(
                            "El modelo también detecta {}: no se muestran en este modo",
                            ocultas
                                .iter()
                                .map(|c| c.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )))
                        .font(proportional(FONT_LABEL))
                        .color(DIM),
                    );
                }
            }
        },
    );
    panel(ui, |ui| {
        crate::models::controls(app, ui);
    });
}

fn settings_assistant(app: &mut CometaApp, ui: &mut Ui) {
    let s = app.settings.clone();
    widgets::section(ui, "Proveedor y modelo", |ui| {
        use cometa_core::settings::LlmProvider;
        let mut pick = None;
        let local = [(LlmProvider::Ollama.label().to_string(), LlmProvider::Ollama)];
        let remote: Vec<_> = LlmProvider::ALL
            .into_iter()
            .filter(|p| p.uses_network())
            .map(|p| (p.label().to_string(), p))
            .collect();
        if s.llm_provider == LlmProvider::None {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Ollama funciona sin clave. Los servicios externos requieren una clave de API.",
                ))
                .font(proportional(crate::theme::FONT_FIELD))
                .color(MUT),
            );
        }
        let mut options = |ui: &mut Ui, is_local: bool| {
            let (title, glyph, help, buttons) = if is_local {
                (
                    "En este equipo",
                    "shield",
                    "Ollama corre en localhost:11434; sin clave.",
                    local.as_slice(),
                )
            } else {
                ("Servicios externos","external","El proveedor recibe tu pregunta y el contexto que elijas en Datos para el proveedor.",remote.as_slice())
            };
            ui.spacing_mut().item_spacing.y = 12.;
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 26.;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                widgets::icon(ui.painter(), glyph, r.center(), 20., ICE);
                ui.label(
                    egui::RichText::new(crate::i18n::t(title))
                        .font(head(crate::theme::FONT_LEAD))
                        .color(TXT),
                );
            });
            let note = egui::RichText::new(crate::i18n::t(help))
                .font(proportional(crate::theme::FONT_BODY))
                .color(MUT);
            let height = if ui.available_width() >= 410. {
                60.
            } else {
                72.
            };
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_height(height);
                    ui.add(egui::Label::new(note).wrap());
                },
            );
            let item_width = if is_local {
                ui.available_width()
            } else {
                (ui.available_width() - ui.spacing().item_spacing.x - 1.) / 2.
            };
            if let Some(provider) =
                widgets::segmented_sized(ui, buttons, s.llm_provider, item_width, TOUCH_MIN)
            {
                pick = Some(provider);
            }
        };
        if ui.available_width() >= 620. {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 36.;
                ui.columns(2, |cols| {
                    options(&mut cols[0], true);
                    options(&mut cols[1], false);
                });
            });
        } else {
            options(ui, true);
            options(ui, false);
        }
        if let Some(provider) = pick {
            if provider != s.llm_provider {
                if provider.uses_network() && !s.llm_provider.uses_network() {
                    app.chat.scrub_precise();
                }
                app.edit_settings(|st| {
                    st.llm_provider = provider;
                    st.llm_model.clear(); // modelo de otro proveedor no vale
                });
                app.llm_model_input.clear();
                app.llm_model_synced_for = Some(provider);
                app.llm_key_input.clear();
                app.llm_key_saved_flash = None;
                // A request from the previous provider may still be running.
                // Its owned handles must never populate the newly chosen list.
                app.llm_models = LlmModelsState::default();
                return;
            }
        }
        if s.llm_provider == LlmProvider::None {
            return;
        }
        // Modelo: dropdown con el listado remoto (GET /models) + fallback
        // manual. Si el listado falla, el input libre sigue funcionando.
        let models = lock(&app.llm_models.models).clone();
        let models_err = lock(&app.llm_models.error).clone();
        let models_loading = app
            .llm_models
            .loading
            .load(std::sync::atomic::Ordering::Relaxed);
        // Al entrar a la pestaña o cambiar de proveedor: listar en un hilo.
        app.llm_models
            .ensure_fetched(s.llm_provider, &s.llm_api_key_env);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            ui.label(
                egui::RichText::new(crate::i18n::t("MODELO"))
                    .font(proportional(FONT_LABEL))
                    .color(MUT),
            );
            if models_loading {
                ui.label(
                    egui::RichText::new(crate::i18n::t("· listando modelos…"))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                );
            } else if !models.is_empty() {
                let current = s.llm_model.clone();
                let mut sel = models.iter().position(|m| *m == current);
                egui::ComboBox::from_id_salt("llm_model_remote")
                    .selected_text(if current.is_empty() {
                        crate::i18n::t("elige un modelo…").to_owned()
                    } else {
                        current.clone()
                    })
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for (index, m) in models.iter().enumerate() {
                            ui.selectable_value(&mut sel, Some(index), m);
                        }
                    });
                if let Some(i) = sel {
                    if let Some(m) = models.get(i) {
                        if *m != s.llm_model {
                            let m = m.clone();
                            app.llm_model_input.clone_from(&m);
                            app.edit_settings(|st| st.llm_model = m);
                        }
                    }
                }
            }
            if widgets::touch(
                ui,
                Vec2::new(120.0, CONTROL_H_SM),
                "RECARGAR",
                "",
                Kind::Ghost,
                FONT_CAPTION,
                0.0,
                !models_loading,
            )
            .clicked()
            {
                app.llm_models.refetch(s.llm_provider, &s.llm_api_key_env);
            }
        });
        if let Some(e) = &models_err {
            ui.label(
                egui::RichText::new(crate::i18n::text(format!(
                    "No se pudo listar ({e}). Escribe el modelo a mano."
                )))
                .font(proportional(FONT_SMALL))
                .color(AMB),
            );
        }
        // Fallback manual: sigue operativo siempre (p. ej. modelo nuevo aún
        // no listado, o listado caído).
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::t("MANUAL"))
                    .font(proportional(FONT_LABEL))
                    .color(MUT),
            );
            // Buffer en app state: un `settings.clone()` por frame reseteaba el
            // texto en cada frame y el usuario no podía escribir (bug raíz).
            // Sincroniza el buffer SOLO al entrar o cambiar de proveedor: con
            // `if is_empty()` el texto viejo reaparecía en cada frame al borrar.
            if app.llm_model_synced_for != Some(s.llm_provider) {
                app.llm_model_input = s.llm_model.clone();
                app.llm_model_synced_for = Some(s.llm_provider);
            }
            let hint = match s.llm_provider {
                cometa_core::settings::LlmProvider::Openai => "gpt-5.5",
                cometa_core::settings::LlmProvider::Anthropic => "claude-sonnet-4-5",
                cometa_core::settings::LlmProvider::Ollama => "llama4",
                _ => "escribe el id del modelo",
            };
            let resp =
                widgets::text_field_ex(ui, &mut app.llm_model_input, hint, 260.0, true, false);
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (resp.lost_focus() || (enter && resp.has_focus()))
                && app.llm_model_input.trim() != s.llm_model
            {
                let m = app.llm_model_input.trim().to_string();
                app.edit_settings(|st| st.llm_model = m);
            }
        });
        // API KEY del proveedor: campo password → fichero 0600 en la carpeta
        // local (pegas una vez; la app la usa desde ahí). La env var queda como
        // override para scripting. Nada de la clave va a settings.json ni al repo.
        if cometa_core::llm::provider_needs_key(s.llm_provider) {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::t("CLAVE API"))
                        .font(proportional(FONT_LABEL))
                        .color(MUT),
                );
                // El buffer vive en el App state: escribir el TextEdit sobre una
                // copia local lo reseteaba cada frame (misma clase de bug que el
                // modelo). Aquí se edita app.llm_key_input directamente.
                let key_hint = match s.llm_provider {
                    cometa_core::settings::LlmProvider::Qdiv0 => "pega tu API key de QDivZero",
                    cometa_core::settings::LlmProvider::Nan => "pega tu API key de NaN builders",
                    _ => "pega tu API key",
                };
                let resp = widgets::text_field_ex(
                    ui,
                    &mut app.llm_key_input,
                    key_hint,
                    (ui.available_width() - 118.0).max(100.0),
                    true,
                    true,
                );
                // NUNCA guardar en `changed()`: eso borraba el campo en cada
                // tecla y el usuario no podía escribir (bug real 8-dic). Se
                // guarda al pulsar Enter, al salir del campo con texto, o con
                // el botón GUARDAR.
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let quiere_guardar = (!app.llm_key_input.trim().is_empty())
                    && (resp.lost_focus() || (enter && resp.has_focus()));
                let boton = widgets::touch(
                    ui,
                    Vec2::new(110.0, CONTROL_H_SM),
                    "GUARDAR",
                    "",
                    Kind::Primary,
                    FONT_CAPTION,
                    0.0,
                    !app.llm_key_input.trim().is_empty(),
                )
                .clicked();
                if quiere_guardar || boton {
                    let provider = s.llm_provider;
                    let k = app.llm_key_input.trim().to_string();
                    match cometa_core::llm::save_key_file(provider, &k) {
                        Ok(()) => {
                            app.llm_key_input.clear();
                            app.llm_key_saved_flash = Some(true);
                            app.llm_models.refetch(provider, &s.llm_api_key_env);
                        }
                        Err(e) => {
                            app.llm_key_saved_flash = Some(false);
                            app.toast(
                                format!("no se pudo guardar la clave: {e}"),
                                crate::theme::Tone::Danger,
                            );
                        }
                    }
                }
            });
            let ok = cometa_core::llm::has_key_file(s.llm_provider)
                || cometa_core::llm::provider_ready(s.llm_provider, &s.llm_api_key_env);
            // Solo se afirma que el campo está «más abajo» si de verdad lo está:
            // en el proveedor equivocado no hay campo y el texto mentía.
            let tiene_clave = ok || app.llm_key_saved_flash == Some(true);
            let msg = match (app.llm_key_saved_flash, ok) {
                (Some(true), _) => "Clave guardada. Elige el modelo para terminar.",
                (Some(false), _) => "No se pudo guardar la clave. Inténtalo otra vez.",
                (_, true) => "Clave lista (fichero local o variable de entorno).",
                (_, false) => "Pega la clave en el campo de arriba y pulsa GUARDAR.",
            };
            ui.label(
                egui::RichText::new(crate::i18n::text(msg))
                    .font(proportional(FONT_SMALL))
                    .color(if tiene_clave { GRN } else { AMB }),
            );
            if tiene_clave && s.llm_model.trim().is_empty() {
                ui.label(
                    egui::RichText::new(crate::i18n::t(
                        "Falta elegir el modelo: es el último paso.",
                    ))
                    .font(proportional(FONT_LABEL))
                    .color(AMB),
                );
            }
        } else if s.llm_provider == cometa_core::settings::LlmProvider::Ollama {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Ollama corre en localhost:11434; sin clave.",
                ))
                .font(proportional(FONT_LABEL))
                .color(MUT),
            );
            if s.llm_model.trim().is_empty() {
                ui.label(
                    egui::RichText::new(crate::i18n::t(
                        "Falta el modelo: escribe el que tengas descargado.",
                    ))
                    .font(proportional(FONT_LABEL))
                    .color(AMB),
                );
            }
        }
    });
}

/// Un fichero de un vuelo guardado: nombre, bytes y si es CSV de telemetría.
#[derive(Debug, Clone, PartialEq)]
pub struct FlightFile {
    pub name: String,
    pub bytes: u64,
    pub is_csv: bool,
    /// Fecha de modificación: es el único orden fiable. Los CSV llevan la fecha
    /// en el nombre, pero los vídeos DJI_* no, así que ordenar por nombre los
    /// mandaba al fondo aunque fueran de hoy.
    pub modified: Option<std::time::SystemTime>,
}

/// Lista los ficheros de vuelo de una carpeta, del más reciente al más viejo.
/// Separado de la UI para poder probarlo sin abrir una ventana: es lógica de
/// disco (qué cuenta como vuelo) y ahí es donde se cuelan los errores.
/// (Los vuelos listados ahora viven en el Historial; el listado en crudo sigue
/// aquí porque su test valida el filtrado de la carpeta de vuelos.)
#[cfg_attr(not(test), allow(dead_code))]
pub fn list_flights(dir: &std::path::Path) -> Vec<FlightFile> {
    let mut out: Vec<FlightFile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            if !md.is_file() {
                return None;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let is_csv = name.starts_with("telemetria-") && name.ends_with(".csv");
            let is_video = name.starts_with("DJI_") || name.ends_with(".mp4");
            (is_csv || is_video).then_some(FlightFile {
                name,
                bytes: md.len(),
                is_csv,
                modified: md.modified().ok(),
            })
        })
        .collect();
    // Más reciente primero por fecha del fichero; el nombre desempata.
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
    out
}

/// Aviso de voz, consentimiento y motivo si el vuelo real la tiene apagada.
fn voice_bar(app: &mut CometaApp, ui: &mut Ui) {
    if let Some(on) = widgets::switch(
        ui,
        "Voz local con F12",
        "Mantén F12 en el asistente. El audio no se guarda y no controla el vuelo.",
        app.settings.voice_enabled,
    ) {
        app.edit_settings(|st| st.voice_enabled = on);
    }
    if app.maybe_flying() {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "La voz está desactivada en vuelo. En tierra y en la demo sí puedes usarla.",
            ))
            .font(proportional(FONT_SMALL))
            .color(AMB),
        );
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Para usarla en vuelo hace falta una medición de rendimiento en la Legion. Todavía no está hecha.",
            ))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
    }
    let status = app.voice.status();
    let line = crate::voice::status_text(status);
    if !line.is_empty() {
        ui.label(
            egui::RichText::new(line)
                .font(head(FONT_CAPTION))
                .color(match status {
                    crate::voice::Status::Listening | crate::voice::Status::Transcribing => ICE,
                    crate::voice::Status::Consent
                    | crate::voice::Status::Idle
                    | crate::voice::Status::NotCompiled => MUT,
                    crate::voice::Status::BadModel
                    | crate::voice::Status::MicFailed
                    | crate::voice::Status::Failed => RED,
                    _ => AMB,
                }),
        );
    }
    if matches!(
        status,
        crate::voice::Status::NoModel | crate::voice::Status::BadModel
    ) {
        let path = cometa_core::voice::model_path(&app.settings.whisper_model);
        ui.label(
            egui::RichText::new(path.display().to_string())
                .font(mono(FONT_SMALL))
                .color(MUT),
        );
    }
    if app.voice.holding() {
        ui.label(
            egui::RichText::new(crate::i18n::t("Suelta F12 para terminar. Esc cancela."))
                .font(proportional(FONT_SMALL))
                .color(TXT),
        );
    }
}

/// Sugerencias del chat vacío. Cada una resuelve con las consultas locales del
/// asistente en los siete idiomas.
const ASSISTANT_PROMPTS: [&str; 4] = [
    "¿Qué tiempo hace?",
    "¿Hay espacio aéreo restringido?",
    "¿Hay tráfico cerca?",
    "¿Cuál fue el último vuelo?",
];

/// ASISTENTE: copiloto LLM (contexto de sesión + chat con streaming).
/// Restrictivo: solo informa y explica; nunca toca el vuelo.
fn assistant(app: &mut CometaApp, ui: &mut Ui) {
    heading(ui, "Asistente", "Consulta la sesión sin controlar el vuelo");
    panel(ui, |ui| {
        voice_bar(app, ui);
        ui.add_space(SPACE_1);
        let env = app.settings.llm_api_key_env.clone();
        if !crate::chat::ChatState::configured(app.settings.llm_provider, &env) {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Sin proveedor de lenguaje: F12 y el texto usan solo consultas locales.",
                ))
                .font(proportional(FONT_SMALL))
                .color(MUT),
            );
            egui::CollapsingHeader::new(crate::i18n::t("Configurar proveedor, clave o modelo"))
                .show(ui, |ui| settings_assistant(app, ui));
        } else {
            // Estado y privacidad en una sola línea: el piloto tiene que saber qué sale
            // del equipo (la posición se redondea a ~100 m).
            ui.label(
                egui::RichText::new(crate::i18n::text(format!(
                    "{} · {} · {}",
                    app.settings.llm_provider.label(),
                    if app.settings.llm_model.is_empty() {
                        "modelo sin configurar"
                    } else {
                        &app.settings.llm_model
                    },
                    if app.settings.llm_provider.uses_network() {
                        "proveedor externo"
                    } else {
                        "local, no sale nada"
                    }
                )))
                .font(head(FONT_CAPTION))
                .color(TXT),
            );
            // Cambiar de proveedor o de modelo sin salir del chat.
            ui.collapsing(crate::i18n::t("Cambiar proveedor, clave o modelo"), |ui| {
                settings_assistant(app, ui);
            });
        }
    });
    ui.add_space(space(1));
    // Sharing controls stay reachable even when the conversation follows
    // the most recent response at the bottom of its own scroll area.
    if app.settings.llm_provider.uses_network()
        && crate::chat::ChatState::configured(
            app.settings.llm_provider,
            &app.settings.llm_api_key_env,
        )
    {
        use crate::i18n::t;
        let count = [
            app.chat.share_archive,
            app.chat.share_history,
            app.chat.share_telemetry,
        ]
        .into_iter()
        .filter(|v| *v)
        .count();
        let label = format!("{} · {count}/3", t("Datos para el proveedor"));
        egui::CollapsingHeader::new(egui::RichText::new(label).color(if count > 0 {
            ICE
        } else {
            MUT
        }))
        .id_salt("assistant-sharing")
        .show(ui, |ui| {
            let changed = ui
                .horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    let telemetry = ui
                        .checkbox(
                            &mut app.chat.share_telemetry,
                            t("Telemetría y posición aproximada"),
                        )
                        .changed();
                    let archive = ui
                        .checkbox(
                            &mut app.chat.share_archive,
                            t("Último informe y avistamientos"),
                        )
                        .changed();
                    let history = ui
                        .checkbox(&mut app.chat.share_history, t("Historial del chat"))
                        .changed();
                    telemetry || archive || history
                })
                .inner;
            if changed {
                app.chat.preview = None;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if widgets::pill_button(
                    ui,
                    "Vista previa",
                    Kind::Normal,
                    !app.chat.streaming() && !app.chat.draft.trim().is_empty(),
                )
                .clicked()
                {
                    let system = app.build_assistant_system_prompt();
                    app.chat.preview_request(system);
                }
                if count > 0 && widgets::pill_button(ui, "Restablecer", Kind::Ghost, true).clicked()
                {
                    app.chat.reset_sharing();
                }
                if app.chat.preview.is_some()
                    && widgets::pill_button(ui, "Cerrar", Kind::Ghost, true).clicked()
                {
                    app.chat.preview = None;
                }
            });
            if let Some((_, preview)) = &app.chat.preview {
                ScrollArea::vertical()
                    .id_salt("outgoing-preview")
                    .max_height(168.)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(preview).font(proportional(FONT_SMALL)));
                    });
            }
        });
    }
    // Historial + parcial de streaming.
    // Cuenta el margen del historial, el compositor y la fila de acciones.
    let empty =
        app.chat.history.is_empty() && !app.chat.streaming() && app.chat.last_error.is_none();
    let body_h =
        (ui.available_height() - 2.0 * CONTROL_H - 3.0 * ui.spacing().item_spacing.y - 52.0)
            .clamp(if empty { 110. } else { 96. }, 1400.0);
    egui::Frame::new()
        .fill(G1)
        .stroke(Stroke::new(1., G2))
        .corner_radius(CornerRadius::same(RADIUS_PANEL))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(body_h);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(!empty)
                .max_height(body_h)
                .show(ui, |ui| {
                    if app.chat.history.is_empty() && !app.chat.streaming() {
                        let mut pick: Option<&'static str> = None;
                        let columns = if ui.available_width() >= 490. { 2 } else { 1 };
                        let width = ((ui.available_width() - SPACE_2 * (columns - 1) as f32)
                            / columns as f32)
                            .floor();
                        ui.spacing_mut().item_spacing = Vec2::splat(SPACE_2);
                        for prompts in ASSISTANT_PROMPTS.chunks(columns) {
                            ui.horizontal(|ui| {
                                for &prompt in prompts {
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(width, TOUCH_MIN),
                                        prompt,
                                        "",
                                        Kind::Normal,
                                        FONT_BODY,
                                        0.,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        pick = Some(prompt);
                                    }
                                }
                            });
                        }
                        if let Some(prompt) = pick {
                            app.chat.preview = None;
                            app.chat.draft = crate::i18n::t(prompt).to_owned();
                            app.submit_assistant();
                        }
                    }
                    for line in &app.chat.history {
                        chat_bubble(ui, line.role, &line.text);
                    }
                    if app.chat.streaming() {
                        let p = app.chat.partial();
                        if !p.is_empty() {
                            chat_bubble(ui, ChatRole::Assistant, &p);
                        } else {
                            ui.label(
                                egui::RichText::new(crate::i18n::t("● Pensando…"))
                                    .font(mono(FONT_SMALL))
                                    .color(MUT),
                            );
                        }
                    }
                    if let Some(err) = &app.chat.last_error {
                        ui.label(
                            egui::RichText::new(crate::i18n::text(format!("Aviso: {err}")))
                                .font(mono(FONT_SMALL))
                                .color(AMB),
                        );
                    }
                });
        });
    // Entrada.
    ui.add_space(space(1));
    let busy = app.chat.streaming();
    let no_model = app.settings.llm_model.trim().is_empty()
        && crate::chat::ChatState::configured(
            app.settings.llm_provider,
            &app.settings.llm_api_key_env,
        );
    ui.horizontal(|ui| {
        let resp = widgets::text_field(
            ui,
            &mut app.chat.draft,
            "Pregunta sobre esta sesión…",
            (ui.available_width() - if busy { 208.0 } else { 104.0 }).max(120.0),
        );
        if resp.changed() {
            app.chat.preview = None;
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let can_send = !busy && !app.chat.draft.trim().is_empty();
        if widgets::touch(
            ui,
            Vec2::new(96.0, CONTROL_H),
            "ENVIAR",
            "",
            Kind::Primary,
            FONT_CAPTION,
            0.0,
            can_send,
        )
        .clicked()
            || (enter && (resp.has_focus() || resp.lost_focus()) && can_send)
        {
            app.submit_assistant();
        }
        // PARAR: sin él, un proveedor colgado no tenía salida.
        if busy
            && widgets::touch(
                ui,
                Vec2::new(96.0, CONTROL_H),
                "PARAR",
                "",
                Kind::Danger,
                FONT_CAPTION,
                0.0,
                true,
            )
            .clicked()
        {
            app.chat.stop();
        }
    });
    if empty && !no_model {
        return;
    }
    ui.horizontal(|ui| {
        if widgets::touch(
            ui,
            Vec2::new(160.0, CONTROL_H_SM),
            "LIMPIAR CHAT",
            "",
            Kind::Ghost,
            FONT_LABEL,
            0.0,
            // Mientras el asistente escribe, limpiar dejaría la respuesta
            // huérfana: se deshabilita (y `clear` también corta el stream).
            !app.chat.streaming()
                && (!app.chat.history.is_empty() || app.chat.last_error.is_some()),
        )
        .clicked()
        {
            app.chat.clear();
            app.voice.reset();
        }
        let (hint, color) = if no_model {
            (
                "Elige un modelo en «Cambiar proveedor, clave o modelo».",
                AMB,
            )
        } else if busy {
            ("Recibiendo la respuesta…", MUT)
        } else {
            ("Enter para enviar", MUT)
        };
        ui.label(
            egui::RichText::new(crate::i18n::text(hint))
                .font(proportional(FONT_SMALL))
                .color(color),
        );
    });
}

/// Cada intervención conserva el nombre de quien habla.
fn chat_bubble(ui: &mut Ui, role: ChatRole, text: &str) {
    // User and provider text is content. Sending it through the translation
    // table could rewrite an entire message that happened to match a UI label.
    let prose = egui::RichText::new(text)
        .font(proportional(crate::theme::FONT_FIELD))
        .color(TXT);
    match role {
        ChatRole::User => {
            let width = (ui.available_width() * 0.62).max(120.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                egui::Frame::new()
                    .fill(G4)
                    .corner_radius(RADIUS)
                    .inner_margin(16)
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            ui.spacing_mut().item_spacing.y = 6.;
                            ui.label(
                                egui::RichText::new(crate::i18n::t("TÚ"))
                                    .font(head(crate::theme::FONT_LABEL))
                                    .color(MUT),
                            );
                            ui.add(egui::Label::new(prose).wrap());
                        });
                    });
            });
        }
        ChatRole::Assistant => {
            ui.label(
                egui::RichText::new("Cometa")
                    .font(head(crate::theme::FONT_H1))
                    .color(TXT),
            );
            ui.add(egui::Label::new(prose).wrap());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tapping_each_tab_selects_the_same_panel_as_its_shortcut() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut current = Tab::Assistant;
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(154.0, 400.0))),
                events,
                ..Default::default()
            };
            let mut rows = [Rect::NOTHING; Tab::NAV.len()];
            let mut output = ctx.run_ui(input, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, tab) in Tab::NAV.into_iter().enumerate() {
                    rows[i] = tab_button(ui, &mut current, tab).rect;
                }
            });
            output.textures_delta.clear();
            (current, rows)
        };
        let (_, rows) = frame(vec![]);
        for (i, row) in rows.into_iter().enumerate() {
            assert!(row.height() >= TOUCH_MIN);
            let pos = row.center();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), button(true)]);
            let (selected, _) = frame(vec![button(false)]);
            assert_eq!(selected, Tab::from_fkey(i as u8 + 1));
        }
    }

    #[test]
    fn directshow_name_only_applies_when_the_driver_has_no_list() {
        let mut picker = DevicePicker {
            scan: DeviceScan::Ready(vec![]),
            manual: "  USB Video  ".into(),
            ..Default::default()
        };
        assert_eq!(picker.selection(), Some("USB Video"));
        picker.manual = "USB Video:audio=Microphone".into();
        assert_eq!(picker.selection(), None);
        picker.manual = "Cam Link 4K".into();
        picker.scan = DeviceScan::Ready(vec![("dev".into(), "USB Video".into())]);
        assert_eq!(picker.selection(), None);
        picker.selected = "dev".into();
        assert_eq!(picker.selection(), Some("dev"));
    }

    fn finish_video_scan(picker: &mut DevicePicker) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while picker.scanning() {
            picker.poll(DeviceKind::Video);
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(matches!(picker.scan, DeviceScan::Ready(_)));
    }

    #[test]
    fn video_search_and_refresh_never_reuse_a_reassigned_index() {
        let mut picker = DevicePicker::default();
        let hdmi = || vec![("1".into(), "USB Video".into())];
        picker.start(hdmi);
        picker.start(Vec::new); // An in-flight scan cannot be replaced.
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("1"));
        picker.start(hdmi);
        assert_eq!(picker.selection(), None);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("1"));

        picker.refresh = Some(std::thread::spawn(|| vec![("1".into(), "FaceTime".into())]));
        picker.start(hdmi); // Manual search cannot supersede the refresh.
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
        picker.start(hdmi);
        finish_video_scan(&mut picker);
        assert_eq!(
            picker.selection(),
            None,
            "require an explicit choice after loss"
        );
    }

    #[test]
    fn video_fallback_survives_empty_refreshes_but_never_returns_after_discovery() {
        let mut picker = DevicePicker {
            manual: "USB Video".into(),
            ..Default::default()
        };
        picker.start(Vec::new);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("USB Video"));
        assert_eq!(
            picker.selected_video_text().as_deref(),
            Some(crate::i18n::t("Manual"))
        );
        picker.start(|| vec![("adapter".into(), "Cam Link 4K".into())]);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
        picker.start(Vec::new);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
        assert!(picker.manual.is_empty());
    }

    #[test]
    fn lab_and_picker_report_the_chosen_video_even_when_another_is_suggested() {
        let mut picker = DevicePicker {
            selected: "private-selected".into(),
            video_label: "HD Pro".into(),
            ..Default::default()
        };
        picker.start(|| {
            vec![
                ("private-suggested".into(), "USB Video".into()),
                ("private-selected".into(), "HD Pro".into()),
            ]
        });
        finish_video_scan(&mut picker);
        assert_eq!(picker.selected_video_text().as_deref(), Some("2 · HD Pro"));
        picker.start(|| vec![("private-suggested".into(), "USB Video".into())]);
        finish_video_scan(&mut picker);
        assert_eq!(picker.selected_video_text(), None);
    }

    #[test]
    fn duplicate_video_labels_have_private_distinct_choices_but_keys_must_be_unique() {
        let mut picker = DevicePicker::default();
        picker.start(|| vec![("private-a".into(), "USB Video".into())]);
        finish_video_scan(&mut picker);
        picker.start(|| {
            vec![
                ("private-b".into(), "USB Video".into()),
                ("private-a".into(), "USB Video".into()),
            ]
        });
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), Some("private-a"));
        let labels = picker
            .devices()
            .iter()
            .enumerate()
            .map(|(i, (id, name))| DevicePicker::video_text(i, id, name))
            .collect::<Vec<_>>();
        assert_eq!(labels, ["1 · USB Video", "2 · USB Video"]);
        for label in ["", "private-a"] {
            assert!(!DevicePicker::video_text(0, "private-a", label).contains("private-a"));
        }
        picker.start(|| {
            vec![
                ("private-a".into(), "USB Video".into()),
                ("private-a".into(), "Other camera".into()),
            ]
        });
        finish_video_scan(&mut picker);
        assert_eq!(picker.selection(), None);
    }

    #[test]
    fn never_auto_select_a_flight_controller_or_a_swapped_port() {
        let mut picker = DevicePicker::default();
        picker.accept(
            DeviceKind::Serial,
            &vec![("A".into(), "Betaflight STM32".into())],
        );
        assert!(picker.selected.is_empty());
        // AT32 sin nombre de firmware: la puerta lo reconoce por su VID:PID.
        picker.accept(
            DeviceKind::Serial,
            &vec![("A".into(), "USB 2e3c:5740".into())],
        );
        assert!(picker.selected.is_empty());
        picker.accept(
            DeviceKind::Serial,
            &vec![
                ("A".into(), "Betaflight".into()),
                ("B".into(), "ELRS TX".into()),
            ],
        );
        assert_eq!(picker.selected, "B");
        for _ in 0..2 {
            picker.accept(DeviceKind::Serial, &vec![("C".into(), "ELRS TX".into())]);
        }
        assert!(picker.selected.is_empty());
    }
    #[test]
    fn device_picker_caches_empty_results_and_drops_stale_selections() {
        let mut picker = DevicePicker::default();
        let scan = |picker: &mut DevicePicker, probe| {
            picker.start(probe);
            assert!(picker.selection().is_none());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while matches!(picker.scan, DeviceScan::Searching(_)) {
                picker.poll(DeviceKind::Serial);
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        };
        scan(&mut picker, || {
            vec![
                ("A".into(), "módulo".into()),
                ("B".into(), "sistema".into()),
            ]
        });
        assert_eq!(picker.selection(), None);
        scan(&mut picker, || vec![("A".into(), "módulo".into())]);
        assert_eq!(picker.selection(), Some("A"));
        scan(&mut picker, || vec![("B".into(), "otro".into())]);
        assert_eq!(picker.selection(), None);
        scan(&mut picker, Vec::new);
        picker.poll(DeviceKind::Serial);
        assert!(matches!(picker.scan, DeviceScan::Ready(ref list) if list.is_empty()));
    }

    #[test]
    fn settings_search_accepts_words_in_any_order_and_without_accents() {
        let matches = |query: &str| {
            SETTINGS
                .iter()
                .filter(|(_, keys, _)| matches_keys(&fold(query), keys))
                .map(|(page, _, _)| *page)
                .collect::<Vec<_>>()
        };
        assert_eq!(matches("idioma"), [SettingsPage::System]);
        assert!(matches("movimiento reducido").contains(&SettingsPage::System));
        assert!(matches("reduced motion").contains(&SettingsPage::System));
        assert_eq!(matches("SATELITES  batería"), [SettingsPage::Safety]);
        assert_eq!(matches("version diagnostico"), [SettingsPage::System]);
        assert_eq!(matches("CSV  vídeo"), [SettingsPage::Video]);
        assert_eq!(matches("mp4 recuperar"), [SettingsPage::Video]);
        assert_eq!(matches("whoop meteor75"), [SettingsPage::Practice]);
        assert_eq!(matches("calidad gpu"), [SettingsPage::Practice]);
        assert!(matches("csv batería").is_empty());
        // Búsqueda en otros idiomas vía catálogo traducido y sinónimos.
        assert!(matches("battery").contains(&SettingsPage::Safety));
        assert!(matches("video").contains(&SettingsPage::Video));
        assert!(matches("keyboard").contains(&SettingsPage::Keys));
        assert!(matches("flugzeug ort").is_empty());
    }

    #[test]
    fn stick_labels_follow_the_active_link() {
        let (left, right) = stick_labels(2, "wifi");
        assert_eq!(stick_labels(1, "ble"), (right, left));
        assert_eq!(stick_labels(2, "crsf"), (left, right));
        assert_eq!(
            stick_labels(1, "crsf"),
            ("cabeceo ↕ · guiñada ↔", "gas ↕ · alabeo ↔")
        );
    }

    #[test]
    fn changelog_starts_with_this_version() {
        fn version(title: &str) -> &str {
            title.split_once(" · ").map_or(title, |(v, _)| v)
        }
        let secs = changelog_sections(CHANGELOG);
        assert!(secs.len() >= 5, "una sección por versión");
        assert_eq!(
            version(&secs[0].0),
            cometa_core::VERSION,
            "falta la entrada de {} en CHANGELOG.md: {}",
            cometa_core::VERSION,
            secs[0].0
        );
        assert_eq!(
            secs.iter()
                .filter(|(title, _)| version(title) == cometa_core::VERSION)
                .count(),
            1
        );
        let preview = changelog_sections("# C\n\n## [1.1.0-alpha.10] — Unreleased\r\n- a\r\n");
        assert_eq!(version(&preview[0].0), "1.1.0-alpha.10");
        assert_ne!(version(&preview[0].0), "1.1.0-alpha.1");
        assert_ne!(version(&preview[0].0), "1.1.0");
        assert!(secs.iter().all(|(t, b)| !t.contains('[') && !b.is_empty()));
        let two = changelog_sections("# C\n\n## [0.2.0] — hoy\n- b\n\n## [0.1.0]\n- a\n");
        assert_eq!(
            two,
            vec![
                ("0.2.0 · hoy".to_string(), "- b"),
                ("0.1.0".to_string(), "- a")
            ]
        );
    }

    #[test]
    fn fold_ignores_accents_and_case() {
        assert_eq!(fold("Batería vídeo"), "bateria video");
        assert_eq!(fold("Vi\u{301}deo Łódź Œil"), "video lodz oeil");
        assert_eq!(fold("Straße Öl Çağrı"), "strasse ol cagri");
        assert!(fold("vídeo captura").contains(&fold("video")));
    }

    /// La tecla F de cada pestaña es su POSICIÓN EN LA NAV. Este test existe
    /// porque antes la nav se pintaba con NAV y las teclas salían de ALL:
    /// F5 abría REPLAY mientras el botón de F5 decía MANDO.
    #[test]
    fn fkeys_follow_the_visual_nav() {
        for (n, tab) in Tab::NAV.iter().enumerate() {
            assert_eq!(
                Tab::from_fkey((n + 1) as u8),
                *tab,
                "la posición {} de la nav debe ser F{}",
                n + 1,
                n + 1
            );
            assert_eq!(tab.fkey(), Some((n + 1) as u8));
        }
        assert_eq!(Tab::from_fkey(0), Tab::Connection);
        assert_eq!(Tab::from_fkey(42), Tab::Settings);
        // Y ninguna pestaña se queda sin tecla.
        assert!(Tab::ALL.iter().all(|t| t.fkey().is_some()));
    }

    /// La nav agrupa por momento de vuelo y las F-keys la siguen: lo que el
    /// piloto ve y lo que pulsa no pueden discrepar.
    #[test]
    fn nav_and_fkeys_agree() {
        // Misma lista, otro orden: nada puede perderse ni duplicarse.
        let mut a = Tab::ALL.to_vec();
        let mut n = Tab::NAV.to_vec();
        a.sort_by_key(|t| format!("{t:?}"));
        n.sort_by_key(|t| format!("{t:?}"));
        assert_eq!(a, n, "NAV y ALL deben tener las mismas pestañas");
        // Las F-keys siguen el orden VISUAL de la nav: CONEXIÓN, FAUNA,
        // REGISTRO, REPLAY, MANDO, ASISTENTE, AJUSTES.
        assert_eq!(Tab::from_fkey(1), Tab::Connection);
        assert_eq!(Tab::from_fkey(2), Tab::Fauna);
        assert_eq!(Tab::from_fkey(3), Tab::Log);
        assert_eq!(Tab::from_fkey(4), Tab::Replay);
        assert_eq!(Tab::from_fkey(5), Tab::Pad);
        assert_eq!(Tab::from_fkey(6), Tab::Assistant);
        assert_eq!(Tab::from_fkey(7), Tab::Settings);
        // Y los grupos aparecen en bloques contiguos en NAV (sin repetir cabecera).
        let mut last = "";
        let mut seen = Vec::new();
        for t in Tab::NAV {
            if t.group() != last {
                last = t.group();
                seen.push(last);
            }
        }
        let mut sorted = seen.clone();
        sorted.dedup();
        assert_eq!(seen, sorted, "un grupo no puede reaparecer: {seen:?}");
    }

    /// Todo atajo que `handle_keys` implementa debe estar en la hoja ATAJOS:
    /// si no, el piloto no tiene dónde consultarlo (era el hallazgo de IA).
    /// VUELOS: qué cuenta como vuelo y en qué orden. Es la lógica que decide
    /// si el piloto encuentra sus ficheros, así que se prueba con disco real.
    #[test]
    fn flights_list_filters_and_sorts() {
        let dir = std::env::temp_dir().join(format!("cometa-vuelos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body) in [
            ("telemetria-20260101-090000.csv", "a"),
            ("telemetria-20261209-180000.csv", "bb"),
            ("DJI_0001.mp4", "ccc"),
            ("notas.txt", "x"),      // no es un vuelo: fuera
            ("settings.json", "{}"), // tampoco
        ] {
            std::fs::write(dir.join(name), body).unwrap();
        }
        std::fs::create_dir_all(dir.join("subcarpeta")).unwrap(); // no es fichero

        let items = list_flights(&dir);
        let nombres: Vec<&str> = items.iter().map(|f| f.name.as_str()).collect();
        // Solo los ficheros de vuelo, y ninguno que no lo sea.
        assert_eq!(items.len(), 3, "{nombres:?}");
        assert!(!nombres.contains(&"notas.txt"));
        assert!(!nombres.contains(&"settings.json"));
        assert!(!nombres.contains(&"subcarpeta"));
        // Ordenado por fecha del fichero, no por nombre: el vídeo DJI_* se
        // escribió después, así que va delante de la telemetría vieja aunque
        // alfabéticamente «DJI» < «telemetria».
        let dji = nombres.iter().position(|n| *n == "DJI_0001.mp4").unwrap();
        let viejo = nombres
            .iter()
            .position(|n| *n == "telemetria-20260101-090000.csv")
            .unwrap();
        assert!(
            dji < viejo,
            "el vídeo de hoy debe ir antes que el vuelo viejo: {nombres:?}"
        );
        // Solo los CSV se pueden abrir en REPLAY.
        let csv = items
            .iter()
            .find(|f| f.name == "telemetria-20261209-180000.csv")
            .unwrap();
        assert!(csv.is_csv);
        assert!(
            !items
                .iter()
                .find(|f| f.name == "DJI_0001.mp4")
                .unwrap()
                .is_csv
        );
        // El tamaño se lee del disco.
        assert_eq!(
            items
                .iter()
                .find(|f| f.name == "DJI_0001.mp4")
                .unwrap()
                .bytes,
            3
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_shortcut_is_documented() {
        let hoja = include_str!("menu.rs");
        // Teclas físicas que la app atiende de verdad.
        // Las F1…F7 se documentan como rango («F1…F7»), no una por una.
        let reales = [
            "T", "L", "F", "R", "P", "K", "H", "M", "F1…F7", "F11", "F12", "Tab", "↑ ↓", "←", "Esc",
        ];
        for tecla in reales {
            assert!(
                hoja.contains(&format!("(\"{tecla}\",")),
                "el atajo «{tecla}» no aparece en la hoja ATAJOS"
            );
        }
    }

    #[test]
    fn assistant_suggestions_answer_with_local_tools_in_every_language() {
        let raw = include_str!("../assets/i18n/menu.tsv");
        let facts = cometa_core::voice::Facts::default();
        for prompt in ASSISTANT_PROMPTS {
            let row = raw
                .lines()
                .find(|line| line.split('\t').next() == Some(prompt))
                .unwrap_or_else(|| panic!("falta {prompt:?} en menu.tsv"));
            let cells: Vec<&str> = row.split('\t').collect();
            assert_eq!(cells.len(), 7);
            for (lang, text) in cells.iter().enumerate() {
                let ok = matches!(
                    cometa_core::voice::interpret(text, &facts),
                    cometa_core::voice::Turn::Answered { .. }
                );
                assert!(
                    ok,
                    "idioma {lang}: {text:?} no resuelve con herramientas locales"
                );
            }
        }
    }

    #[test]
    fn hints_follow_the_nav_order() {
        // Orden de NAV: CONEXIÓN, FAUNA, REGISTRO, REPLAY, MANDO, ASISTENTE, AJUSTES
        assert_eq!(Tab::Connection.hint_fkey(), "F1");
        assert_eq!(Tab::Fauna.hint_fkey(), "F2");
        assert_eq!(Tab::Log.hint_fkey(), "F3");
        assert_eq!(Tab::Replay.hint_fkey(), "F4");
        assert_eq!(Tab::Pad.hint_fkey(), "F5");
        assert_eq!(Tab::Settings.hint_fkey(), "F7");
        assert_eq!(Tab::Assistant.hint_fkey(), "F6");
    }
}
