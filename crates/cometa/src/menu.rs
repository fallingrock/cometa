//! Menú de la cabina. Navegación y cabecera fijas, contenido por pestaña.
//! La navegación ocupa todo el ancho. En vuelo se conserva la barra de acciones.

use cometa_core::llm::ChatRole;
use cometa_core::replay::{self, ReplaySample};
use cometa_core::sticks::BUTTON_NAMES;
use cometa_core::video::RgbFrame;
use egui::{Align2, CornerRadius, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2};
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
        let key_env = key_env.to_string();
        // Copias para el camino de error del spawn (las originales se mueven
        // al hilo). Sin esto `loading` se quedaba true para siempre.
        let loading_err = self.loading.clone();
        let error_err = self.error.clone();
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
                *lock(&fetched_for) = Some(provider);
                loading.store(false, std::sync::atomic::Ordering::Relaxed);
            })
            .map_err(|e| {
                // Sin esto, `loading` se quedaba true y RECARGAR deshabilitado
                // para siempre ("listando modelos…" eterno).
                loading_err.store(false, std::sync::atomic::Ordering::Relaxed);
                *lock(&error_err) = Some(format!("No pude arrancar el listado: {e}"));
            })
            .ok();
    }

    /// Fuerza otra pasada (botón "recargar lista").
    pub fn refetch(&self, provider: cometa_core::settings::LlmProvider, key_env: &str) {
        *lock(&self.fetched_for) = None;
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

    fn label(self) -> &'static str {
        match self {
            Tab::Connection => "Conexión",
            Tab::Settings => "Ajustes",
            Tab::Log => "Registro",
            Tab::Replay => "Misiones",
            Tab::Pad => "Mando",
            Tab::Fauna => "Visión",
            Tab::Assistant => "Asistente",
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
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Connection => "Elige cómo enlazar el dron",
            Self::Fauna => "Detección local sobre el vídeo",
            Self::Log => "Actividad de la sesión",
            Self::Replay => "Telemetría y avistamientos",
            Self::Pad => "Conexión y asignación de botones",
            Self::Assistant => "Consulta la sesión sin controlar el vuelo",
            Self::Settings => "",
        }
    }

    pub fn group(self) -> &'static str {
        match self {
            Tab::Connection | Tab::Fauna => "Operar",
            Tab::Log | Tab::Replay => "Revisar",
            Tab::Pad | Tab::Settings | Tab::Assistant => "Controles",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::NAV.iter().position(|&t| t == self).unwrap_or(0);
        Self::NAV[(i + 1) % Self::NAV.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::NAV.iter().position(|&t| t == self).unwrap_or(0);
        Self::NAV[(i + Self::NAV.len() - 1) % Self::NAV.len()]
    }

    /// Tecla de función que abre esta pestaña (1..7); None = pestaña sin F-key.
    /// Tecla F de la pestaña = su POSICIÓN EN LA NAV VISUAL (`NAV`), no el
    /// orden del enum. Antes la nav se pintaba con `NAV` y las teclas salían
    /// de `ALL`: F5 abría REPLAY pero el botón de F5 era MANDO.
    pub fn fkey(self) -> Option<u8> {
        let i = Self::NAV.iter().position(|&t| t == self)?;
        Some((i + 1) as u8)
    }

    /// Pestaña que abre la tecla Fn (1..7), en el orden de la nav.
    pub fn from_fkey(n: u8) -> Self {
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
    Video,
    Practice,
    Links,
    System,
    Keys,
}

impl SettingsPage {
    const PAGES: [(Self, &'static str); 7] = [
        (Self::Flight, "Vuelo"),
        (Self::Safety, "Seguridad"),
        (Self::Video, "Vídeo"),
        (Self::Practice, "Práctica"),
        (Self::Links, "Enlaces"),
        (Self::Keys, "Atajos"),
        (Self::System, "Sistema"),
    ];
}

type SettingsGroup = (SettingsPage, &'static str, fn(&mut CometaApp, &mut Ui));

/// El degradado desaparece al llegar al final, también si se llega arrastrando.
fn has_hidden_content(content_h: f32, view_h: f32, offset: f32) -> bool {
    content_h - offset > view_h + SPACE_1
}

#[cfg(test)]
mod scroll_tests {
    use super::has_hidden_content;

    #[test]
    fn hint_only_when_something_is_actually_hidden() {
        assert!(!has_hidden_content(500.0, 500.0, 0.0));
        assert!(has_hidden_content(900.0, 500.0, 0.0));
        assert!(has_hidden_content(900.0, 500.0, 370.0));
        assert!(!has_hidden_content(900.0, 500.0, 399.5));
        assert!(!has_hidden_content(900.0, 500.0, 400.0));
    }
}

fn tab_button(ui: &mut Ui, current: &mut Tab, tab: Tab) -> egui::Response {
    let resp = widgets::nav_item(
        ui,
        tab.icon(),
        tab.label(),
        &tab.hint_fkey(),
        *current == tab,
    );
    if resp.clicked() {
        *current = tab;
    }
    resp
}

pub fn show(app: &mut CometaApp, ui: &mut Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, G0);
    let title_width = Tab::NAV
        .iter()
        .map(|tab| {
            painter
                .layout_no_wrap(crate::i18n::t(tab.label()).into(), head(FONT_BODY), TXT)
                .size()
                .x
        })
        .fold(0., f32::max);
    let nav_w = (rect.width() * 0.145)
        .max(title_width.ceil() + 104.)
        .clamp(168., 212.);
    let nav = Rect::from_min_size(rect.min, Vec2::new(nav_w, rect.height()));
    let body = Rect::from_min_max(Pos2::new(nav.right(), rect.top()), rect.max);
    painter.rect_filled(body, CornerRadius::ZERO, G1);
    let inset = if rect.width() >= 1200.0 {
        SPACE_4
    } else {
        SPACE_3
    };
    let nav = nav.shrink2(Vec2::new(SPACE_3, SPACE_2));
    // Mást compacto cuando la ventana no da para el grande (CLIP-6).
    let mast = if nav.height() > 425.0 {
        62.0
    } else if nav.height() > 360.0 {
        36.0
    } else {
        0.0
    };
    if mast > 0.0 {
        let c = nav.min + Vec2::new(mast * 0.35, mast * 0.4);
        let (draw_logo, title_font) = if mast > 50.0 {
            (true, head(FONT_H1))
        } else {
            (false, head(FONT_SUB))
        };
        if draw_logo {
            widgets::logo(&painter, c, 32.0);
        }
        painter.text(
            c + Vec2::new(if draw_logo { 27.0 } else { 0.0 }, -8.0),
            Align2::LEFT_CENTER,
            "Cometa",
            title_font,
            TXT,
        );
        if draw_logo {
            // The compact sidebar has room for either a version or a
            // source label. Keep the active source visible at every width.
            let (label, color) = if app.demo.is_some() {
                ("DEMO".to_owned(), AMB)
            } else if app.is_elrs() {
                ("ELRS".to_owned(), MUT)
            } else if app.capture.is_some() {
                ("HDMI".to_owned(), MUT)
            } else {
                (format!("v{}", cometa_core::VERSION), MUT)
            };
            let galley = painter.layout_no_wrap(label, mono(FONT_LABEL), color);
            let start = (c.x + 27.)
                .min(nav.right() - galley.size().x)
                .max(nav.left());
            let top = c.y + 12. - 0.5 * galley.size().y;
            painter
                .with_clip_rect(nav)
                .galley(Pos2::new(start, top), galley, color);
        }
        painter.hline(
            nav.x_range(),
            nav.top() + mast - SPACE_2,
            Stroke::new(1.0, G2),
        );
    }
    // The full-width session bar already provides Exit demo / F9 for
    // every menu tab. The sidebar action only closes the menu.
    let foot_h = TAB_ITEM_H;
    let close_rect = Rect::from_min_max(Pos2::new(nav.left(), nav.bottom() - foot_h), nav.max);
    let lang_rect = Rect::from_min_max(
        Pos2::new(nav.left(), close_rect.top() - CONTROL_H - SPACE_3),
        Pos2::new(nav.right(), close_rect.top() - SPACE_2),
    );
    let tabs_rect = Rect::from_min_max(
        nav.min + Vec2::new(0.0, mast),
        Pos2::new(nav.right(), lang_rect.top() - SPACE_2),
    );
    painter.vline(body.left(), body.y_range(), Stroke::new(1., G2));
    let body = body.shrink2(Vec2::new(inset, SPACE_2));
    let compact = tabs_rect.height() < 450.0;
    let show_groups = tabs_rect.height() >= 380.0;
    let prev_id = ui.scope_id().with("menu_prev_tab");
    let prev_tab: Option<Tab> = ui.data(|d| d.get_temp(prev_id));
    let tab_changed = prev_tab != Some(app.menu_tab);
    ui.data_mut(|d| d.insert_temp(prev_id, app.menu_tab));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(tabs_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let nav_out = ScrollArea::vertical()
                .id_salt("menu_nav")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut group = "";
                    for tab in Tab::NAV {
                        if tab.group() != group {
                            if !group.is_empty() && !compact {
                                ui.add_space(SPACE_3);
                            }
                            group = tab.group();
                            if show_groups {
                                let (r, _) = ui.allocate_exact_size(
                                    Vec2::new(
                                        ui.available_width(),
                                        if compact { 22.0 } else { 28.0 },
                                    ),
                                    Sense::hover(),
                                );
                                ui.painter().text(
                                    r.left_center() + Vec2::new(SPACE_3, 0.0),
                                    Align2::LEFT_CENTER,
                                    crate::i18n::t(group).to_uppercase(),
                                    medium(FONT_LABEL),
                                    DIM,
                                );
                            }
                        }
                        let resp = tab_button(ui, &mut app.menu_tab, tab);
                        if tab_changed && app.menu_tab == tab {
                            resp.scroll_to_me(None);
                        }
                    }
                });
            // Mismo indicador de contenido oculto que el cuerpo (CLIP-6).
            if has_hidden_content(
                nav_out.content_size.y,
                nav_out.inner_rect.height(),
                nav_out.state.clamped_offset().y,
            ) {
                let r = nav_out.inner_rect;
                let band =
                    Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 14.0), r.right_bottom());
                let mut mesh = egui::Mesh::default();
                let (top, bot) = (G0.gamma_multiply(0.0), G0);
                let uv = egui::epaint::WHITE_UV;
                for (p, c) in [
                    (band.left_top(), top),
                    (band.right_top(), top),
                    (band.right_bottom(), bot),
                    (band.left_bottom(), bot),
                ] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: p,
                        uv,
                        color: c,
                    });
                }
                mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                ui.painter_at(r).add(egui::Shape::mesh(mesh));
            }
        },
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(lang_rect), |ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        crate::i18n::picker(ui);
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(close_rect), |ui| {
        ui.painter().hline(
            close_rect.x_range(),
            close_rect.top() - SPACE_1,
            Stroke::new(1.0, G2),
        );
        ui.spacing_mut().item_spacing.y = 0.0;
        if widgets::nav_item(ui, "close", "Cerrar", "Esc", false).clicked() {
            app.menu_open = false;
        }
    });
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(body)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            // Ancho fijo al hueco: sin esto el ScrollArea hereda un ancho
            // infinito y aparecía una barra horizontal que cortaba el contenido.
            ui.set_width(body.width());
            ui.set_height(body.height());
            ui.scope(|ui| {
                let reset = menu_header(app, ui);
                let content_id = match app.menu_tab {
                    Tab::Replay => app.missions.page as u8,
                    Tab::Settings => app.settings_page as u8,
                    Tab::Fauna => u8::from(app.library.open),
                    _ => 0,
                };
                let mut scroll =
                    ScrollArea::vertical().id_salt(("tab_body", app.menu_tab, content_id));
                if reset || tab_changed {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                let out = scroll
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .show(ui, |ui| {
                        // Reserva el hueco de la barra de scroll: sin esto los
                        // controles alineados a la derecha (stepper +) se cortan.
                        let reserve = ui.spacing().scroll.bar_width + SPACE_1;
                        ui.set_max_width((ui.available_width() - reserve).max(240.0));
                        ui.spacing_mut().item_spacing.y = SPACE_3;
                        match app.menu_tab {
                            Tab::Connection => connection(app, ui),
                            Tab::Settings => settings(app, ui),
                            Tab::Log => log(app, ui),
                            Tab::Replay => replay(app, ui),
                            Tab::Pad => pad(app, ui),
                            Tab::Fauna => fauna(app, ui),
                            Tab::Assistant => assistant(app, ui),
                        }
                    });
                if has_hidden_content(
                    out.content_size.y,
                    out.inner_rect.height(),
                    out.state.clamped_offset().y,
                ) {
                    let r = out.inner_rect;
                    let band = Rect::from_min_max(
                        Pos2::new(r.left(), r.bottom() - 16.0),
                        r.right_bottom(),
                    );
                    let mut mesh = egui::Mesh::default();
                    let (top, bot) = (G1.gamma_multiply(0.0), G1);
                    let uv = egui::epaint::WHITE_UV;
                    for (p, c) in [
                        (band.left_top(), top),
                        (band.right_top(), top),
                        (band.right_bottom(), bot),
                        (band.left_bottom(), bot),
                    ] {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p,
                            uv,
                            color: c,
                        });
                    }
                    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                    ui.painter_at(r).add(egui::Shape::mesh(mesh));
                }
            });
        },
    );
}

/// Cabecera fija. Devuelve si se ha cambiado de categoría o de búsqueda.
fn menu_header(app: &mut CometaApp, ui: &mut Ui) -> bool {
    let tab = app.menu_tab;
    let mut reset = false;
    // The active sidebar row is already the title of a review or vision workspace.
    if !matches!(tab, Tab::Replay | Tab::Fauna) {
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            ui.label(
                egui::RichText::new(crate::i18n::text(tab.label()))
                    .font(head(FONT_TITLE))
                    .color(TXT),
            );
            ui.add_space(SPACE_1);
            match tab {
                Tab::Settings => {
                    let clear = !app.settings_query.is_empty();
                    let width = (ui.available_width() - if clear { 90. } else { 0. } - 172.)
                        .clamp(170., 460.);
                    reset = widgets::text_field(
                        ui,
                        &mut app.settings_query,
                        "Buscar en todos los ajustes…",
                        width,
                    )
                    .changed();
                    if clear
                        && widgets::touch(
                            ui,
                            Vec2::new(78.0, CONTROL_H),
                            "Limpiar",
                            "",
                            Kind::Normal,
                            FONT_SMALL,
                            0.0,
                            true,
                        )
                        .clicked()
                    {
                        app.settings_query.clear();
                        reset = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        manual_link(ui);
                    });
                }
                Tab::Log => {
                    let (warns, errs) = app.log_counts;
                    let filters = [
                        ("Todos".to_string(), LogFilter::All),
                        ("Info".to_string(), LogFilter::Info),
                        (format!("Avisos {warns}"), LogFilter::Warn),
                        (format!("Errores {errs}"), LogFilter::Error),
                    ];
                    let w = (ui.available_width() - 3.0 * SPACE_2) / 4.0;
                    for (title, value) in filters {
                        if widgets::touch(
                            ui,
                            Vec2::new(w, CONTROL_H),
                            &title,
                            "",
                            if app.log_filter == value {
                                Kind::Selected
                            } else {
                                Kind::Normal
                            },
                            FONT_SMALL,
                            0.0,
                            true,
                        )
                        .clicked()
                        {
                            app.log_filter = value;
                        }
                    }
                }
                _ => {
                    ui.label(
                        egui::RichText::new(crate::i18n::text(tab.detail()))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    );
                }
            }
        });
    }
    // Sub-pestañas unificadas de la cabecera, todas con el mismo estilo
    // subrayado (CLIP-1: miden y se reparten; nunca se recortan ni colisionan).
    match tab {
        Tab::Settings => {
            let pages: Vec<(&str, SettingsPage)> = SettingsPage::PAGES
                .iter()
                .map(|(p, label)| (*label, *p))
                .collect();
            if let Some(page) = widgets::sub_tabs(ui, &pages, app.settings_page) {
                app.settings_page = page;
                app.settings_query.clear();
                reset = true;
            }
        }
        Tab::Fauna => {
            if let Some(open) = widgets::sub_tabs(
                ui,
                &[("En directo", false), ("Tienda de modelos", true)],
                app.library.open,
            ) {
                reset |= app.library.open != open;
                app.library.open = open;
            }
        }
        Tab::Replay => {
            let pages: Vec<(&str, crate::atlas_ui::Page)> = vec![
                ("Historial", crate::atlas_ui::Page::History),
                ("Mapa", crate::atlas_ui::Page::Map),
                ("Reproductor", crate::atlas_ui::Page::Player),
                ("Gráficas", crate::atlas_ui::Page::Charts),
            ];
            if let Some(page) = widgets::sub_tabs(ui, &pages, app.missions.page) {
                reset |= app.missions.page != page;
                app.missions.page = page;
            }
        }
        _ => {}
    }
    ui.add_space(SPACE_1);
    reset
}

// ---------------------------------------------------------------------------
// CONEXIÓN
// ---------------------------------------------------------------------------

fn connection(app: &mut CometaApp, ui: &mut Ui) {
    // In the demo there is nothing to connect: its own controls, the way out first.
    if app.demo.is_some() {
        settings_demo(app, ui);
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
    // Selector de enlace: cada marca lleva a SU panel. Cambiar de marca no
    // reconecta: solo cambia el panel visible. `scope` para que el
    // `item_spacing` de esta fila no contamine el resto de la pestaña.
    ui.scope(|ui| {
        // Cuatro enlaces en una fila o dos, sin cortar el estado del driver.
        let total = ui.available_width();
        let gap = SPACE_2;
        let cols = if (total - 3.0 * gap) / 4.0 >= 158.0 {
            4.0
        } else {
            2.0
        };
        let w = ((total - (cols - 1.0) * gap) / cols).max(96.0);
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 60.0;
            for (key, label, sub) in [
                ("dji", "DJI Neo", "Bluetooth y Wi-Fi"),
                ("betafpv", "BETAFPV", "ELRS + HDMI"),
                ("betaflight", "Betaflight", "Banco USB"),
                ("mavlink", "MAVLink", "Telemetría y misiones"),
            ] {
                let sel = app.connect_brand == key;
                let kind = if sel { Kind::Selected } else { Kind::Ghost };
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 60.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), sel, label)
                });
                let (mut fill, line, fg) = widgets::kind_colors(kind);
                if !sel && (resp.hovered() || resp.has_focus() || resp.is_pointer_button_down_on())
                {
                    fill = G4;
                }
                let p = ui.painter_at(rect);
                p.rect(
                    rect,
                    CornerRadius::same(RADIUS),
                    fill,
                    Stroke::new(1.0, line),
                    StrokeKind::Inside,
                );
                widgets::brand(
                    &p,
                    key,
                    Pos2::new(rect.left() + 23.0, rect.center().y),
                    22.0,
                    fg,
                );
                p.text(
                    Pos2::new(rect.left() + 43.0, rect.center().y - 9.0),
                    Align2::LEFT_CENTER,
                    elide(ui, label, &head(FONT_CAPTION), rect.width() - 49.0),
                    head(FONT_CAPTION),
                    fg,
                );
                p.text(
                    Pos2::new(rect.left() + 43.0, rect.center().y + 9.0),
                    Align2::LEFT_CENTER,
                    elide(
                        ui,
                        crate::i18n::t(sub),
                        &proportional(FONT_LABEL),
                        rect.width() - 49.0,
                    ),
                    proportional(FONT_LABEL),
                    MUT,
                );
                if resp.clicked() && !sel {
                    app.connect_brand = key.to_string();
                }
            }
        });
    });
    ui.add_space(SPACE_3);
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
        ui.label(
            egui::RichText::new(crate::i18n::t("Meteor75 Pro P1"))
                .font(head(FONT_TITLE))
                .color(TXT),
        );
        ui.label(egui::RichText::new(crate::i18n::t("Perfil experimental · Vídeo y mando independientes. Pendiente de validación física.")).font(proportional(FONT_SMALL)).color(AMB));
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
        settings_capture(app, ui);
        ui.add_space(SPACE_3);
        settings_elrs(app, ui);
        return;
    }
    if app.connect_brand == "betaflight" {
        crate::banco::show(app, ui);
        return;
    }
    if app.connect_brand == "mavlink" {
        widgets::section(ui, "MAVLink", |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::text(
                    "El controlador MAVLink se ha probado en simulación. La conexión con ArduPilot y PX4 aún está en desarrollo.",
                ))
                .font(proportional(FONT_BODY))
                .color(MUT),
            );
            if ui
                .link(crate::i18n::t("Ver compatibilidad y pruebas"))
                .clicked()
            {
                crate::app::open_url(
                    "https://github.com/josete734/cometa/blob/main/docs/COMPATIBILITY.md",
                );
            }
            ui.add_space(SPACE_2);
            widgets::text_field(
                ui,
                &mut app.mavlink_endpoint,
                "udpin:0.0.0.0:14550",
                ui.available_width(),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if widgets::pill_button(ui, "SITL UDP · 14550", Kind::Normal, true).clicked() {
                    app.mavlink_endpoint = "udpin:0.0.0.0:14550".into();
                }
            });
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
        return;
    }
    let busy = app.controller.busy();
    // Wi-Fi: la acción principal va primero, luego el estado y lo manual.
    widgets::section(ui, "Conectar", |ui| {
        if widgets::touch(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H_LG),
            if busy {
                "CONECTANDO"
            } else {
                "CONECTAR POR BLUETOOTH"
            },
            if busy {
                "Esperando…"
            } else {
                "empareja y lee la Wi-Fi del dron"
            },
            Kind::Primary,
            FONT_BODY,
            0.0,
            !busy,
        )
        .clicked()
        {
            app.connect(ConnectKind::Ble);
        }
        // Solo tienen sentido con un enlace abierto o intentándolo: en «SIN
        // ENLACE» se pintaban apagados pero se podían pulsar (parecía roto).
        let linked = !matches!(
            app.snapshot.stage,
            Stage::Idle | Stage::Disconnected | Stage::Error
        );
        ui.horizontal(|ui| {
            let w = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            if widgets::touch(
                ui,
                Vec2::new(w, CONTROL_H_LG),
                if busy { "CANCELAR" } else { "DESCONECTAR" },
                "cierra el enlace con el dron",
                Kind::Ghost,
                FONT_SMALL,
                0.0,
                linked || busy,
            )
            .clicked()
            {
                app.disconnect();
            }
            if widgets::touch(
                ui,
                Vec2::new(w, CONTROL_H_LG),
                "REEMPAREJAR",
                "vuelve a pedir el botón del Neo",
                Kind::Ghost,
                FONT_SMALL,
                0.0,
                linked && !busy,
            )
            .clicked()
            {
                app.repair_ble();
            }
        });
    });
    ui.add_space(SPACE_3);
    ui.label(
        egui::RichText::new(crate::i18n::text(title))
            .font(head(FONT_TITLE))
            .color(tone.fg()),
    );
    ui.label(
        egui::RichText::new(crate::i18n::text(text))
            .font(proportional(FONT_SMALL))
            .color(MUT),
    );
    ui.add_space(space(1));
    widgets::checklist(
        ui,
        &format::checklist_items(Some(&app.snapshot), &app.banner_stage),
    );
    ui.add_space(SPACE_3);
    widgets::dense(ui, |ui| {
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
    if app.is_elrs()
        && (matches!(
            app.settings_page,
            SettingsPage::Flight | SettingsPage::Safety
        ) || !app.settings_query.trim().is_empty())
    {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "ELRS · Ganancia, expo y zona muerta se aplican al momento; modo de sticks e inversiones, al volver a activar el control. Aterrizaje por batería, geocerca y despegue GPS no actúan con ELRS.",
            ))
            .font(medium(FONT_SMALL))
            .color(AMB),
        );
    }
    let q = fold(app.settings_query.trim());
    let mut shown = 0;
    for &(page, keys, draw) in SETTINGS.iter().chain([&DEMO_SETTINGS]) {
        let matches = if q.is_empty() {
            app.settings_page == page
        } else {
            matches_keys(&q, keys)
        };
        if !matches {
            continue;
        }
        shown += 1;
        ui.push_id((page, keys), |ui| {
            widgets::card(ui, G0, G2, |ui| {
                ui.spacing_mut().item_spacing.y = SPACE_2;
                draw(app, ui);
            });
        });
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
    if ui.link(crate::i18n::t("Manual de Cometa")).clicked() {
        crate::app::open_url(url);
    }
}

fn matches_keys(query: &str, keys: &str) -> bool {
    let keys = fold(&format!("{keys} {}", crate::i18n::t(keys)));
    query.split_whitespace().all(|word| keys.contains(word))
}

const DEMO_SETTINGS: SettingsGroup = (
    SettingsPage::Video,
    "demo vídeo stock prueba simulada comprobar banco",
    settings_demo,
);
const SETTINGS: &[SettingsGroup] = &[
    (
        SettingsPage::Flight,
        "perfil perfiles vuelo presets primeros vuelos fauna visión bosque guardar perfil",
        settings_profiles,
    ),
    (
        SettingsPage::Flight,
        "sticks respuesta mando ganancia expo zona muerta modo invertir ejes throttle yaw pitch roll",
        settings_sticks,
    ),
    (
        SettingsPage::Safety,
        "seguridad batería geocerca seguro descenso aterrizar gps despegar rth volver casa satélites altura distancia estabilidad seguro solo vídeo",
        settings_safety,
    ),
    (
        SettingsPage::Safety,
        "posición piloto gps gnss receptor rtk ubicación windows minimapa mapa última posición dron perdido coordenadas",
        crate::minimap::settings,
    ),
    (
        SettingsPage::Video,
        "vídeo captura hud pcap telemetría csv grabar grabación render hevc fill pantalla completa pixelado rápido",
        settings_video,
    ),
    (SettingsPage::Video, "Recuperar MP4", crate::recovery::settings),
    (
        SettingsPage::Practice,
        "práctica simulador whoop meteor75 angle acro fov cámara inclinación calidad gpu claro",
        settings_practice,
    ),
    (
        SettingsPage::Links,
        "elrs crsf crossfire módulo enlace serie puerto arm betafpv externo canal baudios 400k 921k",
        settings_elrs,
    ),
    (
        SettingsPage::Links,
        "vídeo externo capturadora hdmi usb vrx p1 artlynk cámara tarjeta captura",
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
        "actualizar actualización actualizaciones versión nueva release github descargar instalar reiniciar sistema",
        settings_update,
    ),
    (
        SettingsPage::System,
        "acerca de versión novedades cambios changelog licencias créditos diagnóstico entorno dll modelos commit repo sistema",
        settings_about,
    ),
    (
        SettingsPage::Keys,
        "sesión administrar salir logs carpeta atajos teclado shortcuts teclas t l f r p k h m f11 tab despegar aterrizar foto keyframe sport hud menu pantalla completa",
        settings_shortcuts,
    ),
];

/// Minúsculas sin tildes, para buscar «video» y encontrar «vídeo».
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// PERFIL: presets y guardado del ajuste actual como perfil custom.
fn settings_profiles(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Perfiles de vuelo", |ui| {
        // Selector y APLICAR en la MISMA línea: el botón debajo dejaba un hueco
        // muerto enorme y obligaba a recorrer la pantalla para usarlo.
        let mut aplicar = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("perfil_actual")
                .selected_text(
                    app.profiles
                        .get(app.profile_sel)
                        .map(|p| crate::i18n::t(&p.name))
                        .unwrap_or("—"),
                )
                .width(180.0_f32.min(ui.available_width() * 0.28))
                .truncate()
                .show_ui(ui, |ui| {
                    for (i, p) in app.profiles.iter().enumerate() {
                        // Elegir y aplicar en el mismo gesto: dos pasos para algo
                        // reversible sobraba.
                        if ui
                            .selectable_value(&mut app.profile_sel, i, crate::i18n::t(&p.name))
                            .clicked()
                        {
                            aplicar = true;
                        }
                    }
                });
            let name = app
                .profiles
                .get(app.profile_sel)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            if widgets::touch(
                ui,
                Vec2::new(90.0, CONTROL_H),
                "Aplicar",
                "",
                Kind::Primary,
                FONT_LABEL,
                0.0,
                !name.is_empty(),
            )
            .clicked()
            {
                aplicar = true;
            }
            let w = (ui.available_width() - 102.0).max(100.0);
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
                        app.profile_name.clear();
                        app.toast(format!("Perfil «{name}» guardado"), Tone::Ok);
                    }
                    Err(e) => app.toast(format!("No se pudo guardar: {e}"), Tone::Danger),
                }
            }
        });
        let sel = app.profiles.get(app.profile_sel).cloned();
        if let Some(p) = sel {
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
            if aplicar {
                app.edit_settings(|s| s.apply_flight_profile(&p));
                // El perfil puede encender/apagar FAUNA: aplicar al detector real
                // (antes el switch decía ON y no detectaba nada — B5).
                if let Some(det) = &app.detection {
                    det.apply(app.settings.detect, app.settings.detect_conf);
                }
                app.toast(
                    format!("Perfil «{}» aplicado", crate::i18n::t(&p.name)),
                    Tone::Ok,
                );
            }
        }
    });
}

fn settings_sticks(app: &mut CometaApp, ui: &mut Ui) {
    let s = app.settings.clone();
    let response = |app: &mut CometaApp, ui: &mut Ui| {
        widgets::section(ui, "Respuesta de los sticks", |ui| {
            if let Some(v) = widgets::stepper(
                ui,
                "Ganancia",
                "Cuánto responde el dron a los sticks",
                s.gain,
                0.1,
                1.0,
                0.05,
                &|v| format!("{:.0} %", v * 100.0),
            ) {
                app.edit_settings(|s| s.gain = v);
            }
            if let Some(v) = widgets::stepper(
                ui,
                "Expo",
                "Suaviza el centro del stick (precisión)",
                s.expo,
                0.0,
                0.6,
                0.05,
                &|v| format!("{:.0} %", v * 100.0),
            ) {
                app.edit_settings(|s| s.expo = v);
            }
            if let Some(v) = widgets::stepper(
                ui,
                "Zona muerta",
                "Súbela si el punto se mueve con los sticks sueltos",
                s.deadzone,
                0.03,
                0.25,
                0.01,
                &|v| format!("{:.0} %", v * 100.0),
            ) {
                app.edit_settings(|s| s.deadzone = v);
            }
            ui.label(
                egui::RichText::new(crate::i18n::t("Modo de sticks"))
                    .font(medium(FONT_CAPTION))
                    .color(TXT),
            );
            if let Some(v) = widgets::segmented(
                ui,
                &[("Modo 2".to_string(), 2u8), ("Modo 1".to_string(), 1u8)],
                s.mode,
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
            ui.label(
                egui::RichText::new(crate::i18n::text(format!(
                    "Izq.  {}     Der.  {}",
                    crate::i18n::text(left),
                    crate::i18n::text(right)
                )))
                .font(mono(FONT_SMALL))
                .color(MUT),
            );
        });
    };
    let axes = |app: &mut CometaApp, ui: &mut Ui| {
        widgets::section(ui, "Invertir ejes", |ui| {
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
    };
    if ui.available_width() >= 880. {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_5;
            ui.columns(2, |cols| {
                cols[0].spacing_mut().item_spacing.x = SPACE_2;
                cols[1].spacing_mut().item_spacing.x = SPACE_2;
                response(app, &mut cols[0]);
                axes(app, &mut cols[1]);
            });
        });
    } else {
        response(app, ui);
        ui.add_space(SPACE_2);
        axes(app, ui);
    }
}

fn settings_safety(app: &mut CometaApp, ui: &mut Ui) {
    let s = app.settings.clone();
    widgets::section(ui, "Seguridad", |ui| {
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
            130.0,
            200.0,
            5.0,
            &|v| format!("{v:.0} m"),
        ) {
            app.edit_settings(|s| s.geofence_dist_m = v);
        }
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
        if let Some(v) = widgets::switch(
            ui,
            "Descender fuera de la geocerca",
            "Baja solo si se pasa un 20 % del límite",
            s.geofence_land,
        ) {
            app.edit_settings(|s| s.geofence_land = v);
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
            ui.label(format!("MAVLink · {}", crate::i18n::t("SEGURO")));
        } else if let Some(v) = widgets::switch(
            ui,
            "Modo seguro (solo vídeo)",
            "Solo vídeo y telemetría. Activo al arrancar salvo en la demo.",
            app.dry,
        ) {
            app.request_dry(v);
        }
    });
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
            if widgets::pill_button(ui, "Probar sonido", Kind::Normal, s.alert_sound).clicked() {
                cometa_core::audio::play(cometa_core::audio::AlertCue::Fauna, vol);
            }
        });
    });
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
                            "{} · {}S {} mAh · {} ciclos",
                            p.name, p.cells, p.capacity_mah, p.cycles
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
}

fn settings_video(app: &mut CometaApp, ui: &mut Ui) {
    crate::layout::show(app, ui);
    let s = app.settings.clone();
    widgets::section(ui, "Vídeo y grabación", |ui| {
        if widgets::touch_icon(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H_LG),
            Some("expand"),
            "Vídeo a pantalla completa",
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
                egui::RichText::new(crate::i18n::t(
                    "Sesión simulada, sin dron real. Sal de la demo para conectar un dron.",
                ))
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

    widgets::section(ui, "Práctica", |ui| {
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
        let blocked = app.update_blocked();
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
                    !blocked,
                )
                .clicked()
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
            Some("Las releases traen el exe de Windows; aquí se compila desde el repo.")
        } else if blocked && matches!(state, UpdateState::Available(_) | UpdateState::Installed(_))
        {
            Some("Desconecta el dron para actualizar: el reinicio corta el enlace.")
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
        ui.label(
            egui::RichText::new(&env[0])
                .font(medium(FONT_CAPTION))
                .color(TXT),
        );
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
        widgets::dense(ui, |ui| {
            egui::CollapsingHeader::new(crate::i18n::t("Novedades de cada versión"))
                .default_open(true)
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
        ui.label(crate::i18n::t("Sal de la demo para conectar"));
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
            let err = src.last_error();
            let live = app.video_live && src.frames() > 0 && err.is_empty();
            let txt = if live {
                let (w, h) = app.video_src.unwrap_or_default();
                format!(
                    "{w} × {h}  ·  {:.0} fps  ·  {} frames",
                    app.fps,
                    src.frames()
                )
            } else if !err.is_empty() {
                format!(
                    "{} · {}",
                    crate::i18n::t("Sin señal"),
                    crate::i18n::text(err)
                )
            } else if src.frames() > 0 {
                "Señal interrumpida".into()
            } else {
                "Esperando el primer fotograma…".into()
            };
            ui.label(
                egui::RichText::new(crate::i18n::text(txt))
                    .font(mono(FONT_SMALL))
                    .color(if live { GRN } else { AMB }),
            );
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
    if app.demo.is_some() {
        ui.label(crate::i18n::t("Sal de la demo para conectar"));
        return;
    }
    widgets::section(ui, "Micro TX ELRS · 2,4 GHz", |ui| {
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
                ("400k", cometa_core::crsf::BAUD_DEFAULT),
                ("921k", cometa_core::crsf::BAUD_FAST),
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
            ui.label(egui::RichText::new(crate::i18n::t("ELRS · L mantiene el gas al mínimo hasta cerrar la sesión. P guarda una foto si hay vídeo externo.")).font(medium(FONT_SMALL)).color(AMB));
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
                    ("F11", "Pantalla completa"),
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
                "CARPETA DE LOGS",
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
    ui.horizontal(|ui| {
        let width = ui.available_width() - 100.0;
        widgets::text_field(ui, &mut app.log_query, "Buscar por hora o mensaje…", width);
        if widgets::touch(
            ui,
            Vec2::new(92.0, CONTROL_H),
            "Restablecer",
            "",
            Kind::Ghost,
            FONT_SMALL,
            0.0,
            !app.log_query.is_empty() || app.log_filter != LogFilter::All,
        )
        .clicked()
        {
            app.log_query.clear();
            app.log_filter = LogFilter::All;
        }
    });
    let query = fold(app.log_query.trim());
    // Fila de acciones (CONTROL_H) + 2 separaciones + margen del marco (2 × 6).
    let body_h = (ui.available_height()
        - (CONTROL_H + 2.0 * space(1) + 12.0 + 2.0 * ui.spacing().item_spacing.y))
        .max(120.0);
    let body = egui::Frame::new()
        .fill(G0)
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(6));
    body.show(ui, |ui| {
        ui.set_min_height(body_h);
        ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .max_height(body_h)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut lines = app
                    .log_lines
                    .iter()
                    .filter(|l| {
                        l.level >= app.log_filter.min_level()
                            && (query.is_empty()
                                || l.stamp.contains(&query)
                                || fold(&l.text).contains(&query))
                    })
                    .peekable();
                if lines.peek().is_none() {
                    ui.label(egui::RichText::new(crate::i18n::text(if app.log_lines.is_empty() {
                        "La actividad de la sesión aparecerá aquí."
                    } else {
                        "Ningún mensaje coincide. Prueba otra búsqueda o restablece los filtros."
                    })).font(proportional(FONT_SMALL)).color(MUT));
                }
                for line in lines {
                    let color = match line.level {
                        cometa_core::logbuf::Level::Debug => MUT,
                        cometa_core::logbuf::Level::Info => TXT,
                        cometa_core::logbuf::Level::Warn => AMB,
                        _ => RED_HI,
                    };
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = ui.available_width();
                    job.append(
                        &format!("{}  ", line.stamp),
                        0.0,
                        egui::TextFormat::simple(mono(FONT_LABEL), MUT),
                    );
                    if line.level >= cometa_core::logbuf::Level::Warn {
                        job.append(
                            &format!("[{}] ", line.level.name()),
                            0.0,
                            egui::TextFormat::simple(mono_bold(FONT_LABEL), color),
                        );
                    }
                    job.append(
                        &crate::app::redact_home(&line.text),
                        0.0,
                        egui::TextFormat::simple(mono(FONT_SMALL), color),
                    );
                    ui.label(job);
                }
            });
    });
    ui.add_space(space(1));
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 3.0 * ui.spacing().item_spacing.x) * 0.25;
        for (label, tip) in [
            ("COPIAR", "Copia el diagnóstico sin datos personales"),
            ("GUARDAR", "Guarda el resumen de diagnóstico"),
            ("CARPETA", "Abre la carpeta de ajustes y logs"),
            ("LIMPIAR", "Vacía la vista del registro"),
        ] {
            if widgets::touch(
                ui,
                Vec2::new(width, CONTROL_H),
                label,
                "",
                if label == "LIMPIAR" {
                    Kind::Ghost
                } else {
                    Kind::Normal
                },
                FONT_LABEL,
                0.0,
                true,
            )
            .on_hover_text(tip)
            .clicked()
            {
                match label {
                    "COPIAR" => app.copy_log(ui.ctx()),
                    "GUARDAR" => app.save_diagnostics(),
                    "CARPETA" => app.open_config_dir(),
                    _ => app.clear_log(),
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// REPLAY
// ---------------------------------------------------------------------------

fn replay(app: &mut CometaApp, ui: &mut Ui) {
    use crate::i18n::{t, text};
    if crate::atlas_ui::show(app, ui) {
        return;
    }
    ui.spacing_mut().item_spacing.y = SPACE_1;
    let center = &mut app.missions;
    let active = if center.following {
        app.journal.live.as_ref()
    } else {
        center.chosen.as_deref()
    };
    let mut open = false;
    let mut close = false;
    ui.horizontal(|ui| {
        open = widgets::pill_button(
            ui,
            "Abrir CSV…",
            if active.is_some() {
                Kind::Normal
            } else {
                Kind::Primary
            },
            true,
        )
        .clicked();
        if let Some(m) = active {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if m.csv_path.is_some() {
                    close = widgets::pill_button(ui, "Cerrar CSV", Kind::Ghost, true).clicked();
                }
                if widgets::pill_button(ui, "Reproductor", Kind::Normal, true).clicked() {
                    center.page = crate::atlas_ui::Page::Player;
                }
                ui.add(
                    egui::Label::new(egui::RichText::new(m.title()).font(head(FONT_BODY)))
                        .truncate(),
                )
                .on_hover_text(m.title());
            });
        }
    });
    if open {
        app.pick_replay();
        return;
    }
    if close {
        center.clear_selection();
        return;
    }
    let Some(m) = active else {
        if center.is_loading() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("Cargando misión…"));
            });
        } else if center.import_error {
            ui.colored_label(AMB, t("El CSV está vacío o no tiene el formato esperado"));
        } else {
            ui.colored_label(
                MUT,
                t("Abre la telemetría de un vuelo para ver las gráficas."),
            );
        }
        return;
    };
    let duration = m.playback_duration();
    let at = &mut center.cursor_s;
    *at = (*at).clamp(0., duration);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 20.;
        ui.label(
            egui::RichText::new(format!(
                "{} / {}",
                crate::mission::dt_text(*at),
                m.duration()
            ))
            .font(mono(FONT_BODY))
            .color(ACCENT),
        );
        ui.label(text(format!("{} muestras", m.samples.len())));
        if m.skipped > 0 {
            ui.colored_label(AMB, text(format!("Filas omitidas: {}", m.skipped)));
        }
        if center.following {
            ui.colored_label(GRN, t("En directo"));
        }
    });
    let room = ui.clip_rect().bottom() - ui.next_widget_position().y;
    if let Some(time) = center
        .charts
        .show(ui, m, center.selection, *at, room - SPACE_3)
    {
        *at = time;
        ui.ctx().request_repaint();
    }
}

type Field = fn(&ReplaySample) -> Option<f64>;
const SERIES: [(&str, Field); 3] = [
    ("Altitud (m)", |s| s.altitude),
    ("Batería (%)", |s| s.battery),
    ("Antigüedad de telemetría (ms)", |s| s.link_age_ms),
];

#[derive(Default)]
pub struct Charts {
    key: Option<(String, usize, u64)>,
    series: [Series; 3],
}
impl Charts {
    /// One clock and one set of gap-aware traces for both review views.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        m: &crate::mission::Mission,
        revision: u64,
        at: f64,
        room: f32,
    ) -> Option<f64> {
        self.update(m, revision);
        let cursor = m.reading_at(at);
        ui.spacing_mut().interact_size.y = 20.;
        let height = (room / SERIES.len() as f32 - 20. - 2. * ui.spacing().item_spacing.y)
            .floor()
            .clamp(48., 260.);
        let mut seek = None;
        for (i, (title, field)) in SERIES.iter().enumerate() {
            let value = cursor.as_ref().and_then(*field);
            let range = (m.playback_duration(), at);
            if let Some(time) =
                self.series[i].show(ui, i, crate::i18n::t(title), range, value, height)
            {
                seek = Some(time);
            }
        }
        seek
    }

    fn update(&mut self, m: &crate::mission::Mission, revision: u64) {
        let key = (m.id.clone(), m.samples.len(), revision);
        if self.key.as_ref() != Some(&key) {
            self.series = SERIES
                .map(|(_, field)| Series::new(&m.samples, m.first(), field, m.frame_breaks()));
            self.key = Some(key);
        }
    }
}

// A base-10-only grid jumps straight from 10 to 100 and can leave
// a whole trace unlabelled in a short player. Use 1/2/5 steps, and
// favour whole minutes on the shared playback axis.
fn chart_ticks(base: f64, clock: bool) -> [f64; 3] {
    let minimum = (base * if clock { 4.5 } else { 1.15 }).max(0.001);
    let scale = 10_f64.powf(minimum.log10().floor());
    let step = (clock.then_some([
        1., 2., 5., 10., 15., 30., 60., 120., 300., 600., 900., 1800., 3600.,
    ]))
    .filter(|_| minimum >= 1.)
    .and_then(|ticks| ticks.into_iter().find(|t| *t >= minimum))
    .unwrap_or_else(|| {
        [scale, 2. * scale, 5. * scale]
            .into_iter()
            .find(|t| *t >= minimum)
            .unwrap_or(10. * scale)
    });
    [step, 2. * step, 4. * step]
}

#[derive(Default)]
struct Series {
    runs: Vec<Vec<egui_plot::PlotPoint>>,
    range: Option<(f64, f64)>,
}
impl Series {
    fn new(samples: &[ReplaySample], origin: f64, field: Field, breaks: &[bool]) -> Self {
        let mut series = Self::default();
        let Some(first) = samples.first() else {
            return series;
        };
        let mut run = Vec::new();
        let mut prev = first.time;
        for (i, s) in samples.iter().enumerate() {
            let value = field(&s.for_review()).filter(|v| v.is_finite());
            if (value.is_none()
                || breaks.get(i) == Some(&true)
                || s.time - prev > replay::MAX_GAP_S)
                && !run.is_empty()
            {
                series.runs.push(std::mem::take(&mut run));
            }
            if let Some(y) = value {
                let (lo, hi) = series.range.unwrap_or((y, y));
                series.range = Some((lo.min(y), hi.max(y)));
                run.push(egui_plot::PlotPoint::new(s.time - origin, y));
            }
            prev = s.time;
        }
        if !run.is_empty() {
            series.runs.push(run);
        }
        series
    }

    fn show(
        &self,
        ui: &mut Ui,
        index: usize,
        title: &str,
        (duration, at): (f64, f64),
        value: Option<f64>,
        height: f32,
    ) -> Option<f64> {
        use crate::i18n::{t, text};
        use egui_plot::{Line, Plot, PlotPoints, Points, VLine};
        let trace = [GRN, TXT, AMB][index];
        let Some((lo, hi)) = self.range else {
            ui.colored_label(MUT, format!("{title} · {}", t("Sin datos")));
            return None;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 20.;
            let (mark, _) = ui.allocate_exact_size(Vec2::new(14., 18.), Sense::hover());
            ui.painter()
                .hline(mark.x_range(), mark.center().y, Stroke::new(2., trace));
            ui.label(
                egui::RichText::new(title)
                    .font(medium(FONT_BODY))
                    .color(TXT),
            );
            ui.label(
                egui::RichText::new(value.map_or_else(|| "—".into(), |y| format!("{y:.1}")))
                    .font(mono_bold(FONT_SUB))
                    .color(trace),
            );
            if ui.available_width() < 182. {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(text(format!("máx {hi:.1} · mín {lo:.1}")))
                        .font(mono(FONT_LABEL))
                        .color(MUT),
                );
            });
        });
        // Use the same horizontal scale and time cursor across all three traces.
        // Gaps remain separate, even when a missing sample spans just one tick.
        Plot::new(("replay", index))
            .height(height)
            .include_x(0.)
            .include_x(duration.max(0.1))
            .show_background(false)
            .show_grid([false, true])
            .grid_color(G2)
            .grid_spacing(18.0..=64.0)
            .show_axes([index + 1 == SERIES.len(), true])
            .set_margin_fraction(Vec2::new(0.012, 0.10))
            .custom_y_axes(vec![egui_plot::AxisHints::new_y()
                .min_thickness(46.)
                .tick_label_font(mono(FONT_CAPTION))
                .tick_label_color(MUT)
                .label_spacing(15.0..=20.0)])
            .y_grid_spacer(egui_plot::uniform_grid_spacer(|g| {
                chart_ticks(g.base_step_size, false)
            }))
            .x_grid_spacer(egui_plot::uniform_grid_spacer(|g| {
                chart_ticks(g.base_step_size, true)
            }))
            .link_cursor(ui.scope_id().with("replay_time"), [true, false])
            .x_axis_formatter(|tick, _| {
                if tick.value >= 0. {
                    crate::mission::dt_text(tick.value)
                } else {
                    String::new()
                }
            })
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .show(ui, |plot| {
                for run in &self.runs {
                    let points = PlotPoints::Borrowed(run);
                    if run.len() == 1 {
                        plot.points(Points::new(title, points).color(trace).radius(3.));
                    } else {
                        plot.line(
                            Line::new(title, points)
                                .color(trace)
                                .width(1.8)
                                .fill(lo as f32)
                                .fill_alpha(0.085),
                        );
                    }
                }
                plot.vline(VLine::new("", at).color(MUT).width(1.));
                if let Some(y) = value.filter(|y| y.is_finite()) {
                    plot.points(Points::new(title, vec![[at, y]]).color(trace).radius(4.));
                }
                if plot.response().clicked() || plot.response().dragged() {
                    plot.pointer_coordinate().map(|p| p.x.clamp(0., duration))
                } else {
                    None
                }
            })
            .inner
    }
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
        .color(if reading.is_some() { GRN } else { AMB }),
    );
    pad_profiles(app, ui, &pads);
    widgets::dense(ui, |ui| {
        egui::CollapsingHeader::new(crate::i18n::t("Diagnóstico"))
        .default_open(false)
        .show(ui, |ui| {
        if !other_slots.is_empty() {
            ui.label(
                egui::RichText::new(format::pad_diagnostics(slot, &other_slots, &app.pad_hogs))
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
        });
    });
    if app
        .controller
        .snapshot()
        .is_some_and(|snap| snap.awaiting_neutral)
    {
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "NEUTRO REQUERIDO: devuelve los sticks al centro.",
            ))
            .font(mono(FONT_LABEL))
            .color(AMB),
        );
    }
    // Sin mando no hay rejilla que dibujar: se muestra la guía como lista. Antes
    // se reservaba una caja de 185 px con cuatro renglones centrados dentro, y
    // en 960x600 se comía media pantalla para no decir nada más.
    if reading.is_none() {
        widgets::dense(ui, |ui| {
            egui::CollapsingHeader::new(crate::i18n::t("Cómo conectar el mando"))
            .default_open(true)
            .show(ui, |ui| {
                for line in [
                    "Mandos acoplados o encendidos (Legion L/R, 3 s); luz en verde fijo.",
                    "Modo X-input: mantén Legion L + RB 1 s; interruptor FPS del mando derecho en OFF.",
                    "Mientras tanto: teclado (W/S A/D, flechas).",
                ] {
                    widgets::dense(ui, |ui| {
                        ui.label(
                            egui::RichText::new(crate::i18n::t(line))
                                .font(proportional(FONT_CAPTION))
                                .color(MUT),
                        );
                    });
                }
            });
        });
    }
    // The wizard takes the place of the live test while it runs.
    let reading = if app.pad_wizard.is_some() {
        crate::pad_wizard::show(app, ui);
        None
    } else {
        reading
    };
    // Rejilla de prueba en vivo (solo con mando leído).
    let w = ui.available_width();
    // El contenido de la rejilla escala con k (hasta 1.4): el alto debe escalar
    // igual o los botones se salen del recuadro en panel ancho.
    let k_pre = (w / 440.0).min(1.4);
    let h = 290.0 * k_pre;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(w, if reading.is_some() { h } else { 0.0 }),
        Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    if reading.is_some() {
        painter.rect(
            rect,
            CornerRadius::same(RADIUS),
            G0,
            Stroke::new(1.0, G2),
            StrokeKind::Inside,
        );
    }
    let k = k_pre;
    if let Some(p) = reading {
        let dz = app.settings.deadzone as f32;
        let r = 70.0 * k;
        for (i, (sx, sy, name)) in [
            (p.lx as f32, p.ly as f32, "IZQ."),
            (p.rx as f32, p.ry as f32, "DER."),
        ]
        .into_iter()
        .enumerate()
        {
            let cx = rect.left() + (95.0 + i as f32 * 190.0) * k;
            let cy = rect.top() + 105.0 * k;
            painter.circle_stroke(Pos2::new(cx, cy), r, Stroke::new(2.0, G2));
            painter.line_segment(
                [Pos2::new(cx - r, cy), Pos2::new(cx + r, cy)],
                Stroke::new(1.0, G2),
            );
            painter.line_segment(
                [Pos2::new(cx, cy - r), Pos2::new(cx, cy + r)],
                Stroke::new(1.0, G2),
            );
            painter.rect_stroke(
                Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(2.0 * dz * r)),
                CornerRadius::ZERO,
                Stroke::new(1.0, DIM),
                StrokeKind::Inside,
            );
            let live = sx.abs() > dz || sy.abs() > dz;
            let px = cx + sx * r;
            let py = cy - sy * r;
            painter.circle_filled(Pos2::new(px, py), 9.0, if live { ACCENT } else { MUT });
            painter.text(
                Pos2::new(cx, cy + r + 14.0),
                Align2::CENTER_CENTER,
                format!("{}  x {sx:+.2}  y {sy:+.2}", crate::i18n::t(name)),
                mono(FONT_LABEL),
                TXT,
            );
        }
        for (i, (val, name)) in [(p.lt, "LT"), (p.rt, "RT")].into_iter().enumerate() {
            let x0 = rect.left() + (392.0 + i as f32 * 26.0) * k;
            let top = rect.top() + 35.0 * k;
            let bottom = rect.top() + 175.0 * k;
            painter.rect_stroke(
                Rect::from_min_max(Pos2::new(x0, top), Pos2::new(x0 + 16.0 * k, bottom)),
                CornerRadius::ZERO,
                Stroke::new(1.0, G2),
                StrokeKind::Inside,
            );
            let filled = (bottom - top) * val as f32;
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(x0, bottom - filled),
                    Pos2::new(x0 + 16.0 * k, bottom),
                ),
                CornerRadius::ZERO,
                ACCENT,
            );
            painter.text(
                Pos2::new(x0 + 8.0 * k, bottom + 12.0 * k),
                Align2::CENTER_CENTER,
                name,
                mono(FONT_LABEL),
                TXT,
            );
        }
        for (i, (mask, name)) in BUTTON_NAMES.iter().enumerate() {
            let on = p.buttons & mask != 0;
            let x = rect.left() + (10.0 + (i % 7) as f32 * 60.0) * k;
            let y = rect.top() + (206.0 + (i / 7) as f32 * 24.0) * k;
            let br = Rect::from_min_size(Pos2::new(x, y), Vec2::new(54.0 * k, 18.0 * k));
            painter.rect(
                br,
                CornerRadius::same(RADIUS_SM), // tecla del mando, compacta a propósito
                if on { ACCENT_BG } else { G1 },
                Stroke::new(1.0, if on { ACCENT } else { G2 }),
                StrokeKind::Inside,
            );
            painter.text(
                br.center(),
                Align2::CENTER_CENTER,
                crate::i18n::t(name),
                mono_bold(FONT_LABEL),
                if on { ACCENT } else { MUT },
            );
        }
        ui.add_space(SPACE_3);
        ui.horizontal(|ui| {
            if widgets::touch(
                ui,
                Vec2::new(170.0, CONTROL_H_LG),
                "PROBAR VIBRACIÓN",
                "",
                Kind::Ghost,
                FONT_LABEL,
                0.0,
                true,
            )
            .clicked()
            {
                app.controller.gamepad.rumble(0.8, 300);
            }
        });
    }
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
    ui.add_space(SPACE_3);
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
        let cols = if ui.available_width() > 560.0 { 4 } else { 2 };
        ui.spacing_mut().interact_size.y = 18.0;
        egui::Grid::new("mando_map")
            .num_columns(cols)
            .spacing([12.0, 3.0])
            .show(ui, |ui| {
                for (i, (key, action)) in entries.iter().enumerate() {
                    ui.label(
                        egui::RichText::new(crate::i18n::t(key))
                            .font(mono_bold(FONT_LABEL))
                            .color(TXT),
                    );
                    ui.label(
                        egui::RichText::new(crate::i18n::text(*action))
                            .font(proportional(FONT_LABEL))
                            .color(MUT),
                    );
                    if (i + 1) % (cols / 2) == 0 {
                        ui.end_row();
                    }
                }
            });
        ui.add_space(space(1));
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
            egui::RichText::new(crate::i18n::t(
                "En SEGURO los sticks no se envían al dron. Botones traseros de la Legion \
                 (Y1–Y3, M2, M3) y la rueda no llegan por XInput: asígnalos a teclas en \
                 Legion Space.",
            ))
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
            ui.horizontal(|ui| {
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
    ui.horizontal(|ui| {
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
    widgets::section(ui, "Detección", |ui| {
        if let Some(on) = widgets::switch(
            ui,
            "Activar detección",
            "Analiza cada frame del vídeo con los modelos elegidos",
            app.settings.detect,
        ) {
            app.request_vision(on);
        }
        if let Some(v) = widgets::switch(
            ui,
            "Vibración al avistar",
            "El mando vibra cuando se confirma un avistamiento",
            app.settings.detect_vibration,
        ) {
            app.edit_settings(|s| s.detect_vibration = v);
        }
        crate::models::controls(app, ui);
        let cat = app.library.catalog.clone();
        let activos = crate::models::active(app);
        let has_engine = cat.models.iter().any(|d| {
            activos.contains(&d.spec.id) && crate::models::supports(d, app.settings.detect_mode)
        });
        if !has_engine {
            ui.colored_label(
                AMB,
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
                let reason = det.unavailable_reason();
                let estado = if !app.settings.detect {
                    "apagada".to_string()
                } else if !has_engine {
                    "sin modelo".into()
                } else if !reason.is_empty() {
                    format!("no disponible: {reason}")
                } else {
                    let (_, ts, fps) = det.latest();
                    if ts > 0.0 {
                        format!("activa · {fps:.1} por segundo")
                    } else {
                        "activa · esperando vídeo".into()
                    }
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
                    if app.settings.detect
                        && has_engine
                        && reason.is_empty()
                        && det.latest().1 > 0.0
                    {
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
        // MODO primero (qué busca), motor detrás.
        ui.label(
            egui::RichText::new(crate::i18n::t("Qué debe detectar"))
                .font(medium(FONT_CAPTION))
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
            (ui.available_width() - 2.0 * SPACE_2) / 3.0,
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
                .font(medium(FONT_CAPTION))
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
                if widgets::pill_button(ui, "Abrir la Tienda de modelos", Kind::Primary, true)
                    .clicked()
                {
                    app.library.open = true;
                }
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
                    "Confianza mínima para contar una detección",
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
                        "vehiculo" | "vehicle" | "car" | "coche" => (LOGO_SHADE_1, "vehículo"),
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
    });
}

fn settings_assistant(app: &mut CometaApp, ui: &mut Ui) {
    let s = app.settings.clone();
    widgets::section(ui, "Proveedor y modelo", |ui| {
        use cometa_core::settings::LlmProvider;
        // Con el asistente sin estrenar, la pantalla eran solo botones y la
        // explicación caía al final, debajo. Ahora se dice primero qué hay que
        // hacer y cuál es la opción sin clave.
        if let LlmProvider::None = s.llm_provider {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Elige dónde piensa el asistente. Ollama corre en este equipo y no pide clave; los servicios externos necesitan una clave de API.",
                ))
                .font(proportional(FONT_BODY))
                .color(TXT),
            );
            ui.add_space(SPACE_1);
        }
        ui.label(
            egui::RichText::new(crate::i18n::t("En este equipo"))
                .font(medium(FONT_BODY))
                .color(TXT),
        );
        let local = [(LlmProvider::Ollama.label().to_string(), LlmProvider::Ollama)];
        let width = (ui.available_width() - SPACE_2) * 0.5;
        let mut pick = widgets::segmented_sized(ui, &local, s.llm_provider, width, CONTROL_H);
        ui.label(
            egui::RichText::new(crate::i18n::t("Servicios externos"))
                .font(medium(FONT_BODY))
                .color(TXT),
        );
        ui.label(egui::RichText::new(crate::i18n::t("Al enviar una pregunta compartes telemetría, ubicación aproximada, avistamientos y datos del último informe con el proveedor.")).font(proportional(FONT_SMALL)).color(MUT));
        let remote: Vec<_> = LlmProvider::ALL
            .into_iter()
            .filter(|p| p.uses_network())
            .map(|p| (p.label().to_string(), p))
            .collect();
        let remote_width = if ui.available_width() >= 624.0 {
            (ui.available_width() - 3.0 * SPACE_2) * 0.25
        } else {
            width
        };
        if let Some(provider) =
            widgets::segmented_sized(ui, &remote, s.llm_provider, remote_width, CONTROL_H)
        {
            pick = Some(provider);
        }
        if let Some(provider) = pick {
            if provider != s.llm_provider {
                app.edit_settings(|st| {
                    st.llm_provider = provider;
                    st.llm_model.clear(); // modelo de otro proveedor no vale
                });
                app.llm_model_input.clear();
                app.llm_model_synced_for = Some(provider);
                app.llm_key_input.clear();
                app.llm_key_saved_flash = None;
                *lock(&app.llm_models.error) = None;
                // La lista del proveedor anterior no puede seguir ofreciéndose.
                lock(&app.llm_models.models).clear();
                *lock(&app.llm_models.fetched_for) = None;
            }
        }
        if let cometa_core::settings::LlmProvider::None = s.llm_provider {
            // La explicación ya va arriba, antes de los botones: aquí no se
            // repite (decía lo mismo dos veces en la misma pantalla).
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
            ui.spacing_mut().interact_size.y = 18.0;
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
                        for m in &models {
                            ui.selectable_value(&mut sel, models.iter().position(|x| x == m), m);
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
                    egui::RichText::new(crate::i18n::t("API KEY"))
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

/// ASISTENTE: copiloto LLM (contexto de sesión + chat con streaming).
/// Restrictivo: solo informa y explica; nunca toca el vuelo.
fn assistant(app: &mut CometaApp, ui: &mut Ui) {
    let env = app.settings.llm_api_key_env.clone();
    let listo = crate::chat::ChatState::configured(app.settings.llm_provider, &env);
    // La configuración vive AQUÍ, no en AJUSTES: era una pantalla partida en dos
    // ("ve a AJUSTES → ASISTENTE"), con el estado en una pestaña y el ajuste en
    // otra. Ahora todo el copiloto está en una casa.
    if !listo {
        ui.add_space(space(1));
        settings_assistant(app, ui);
        return;
    }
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
                "envía telemetría, posición a ~100 m"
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
    ui.add_space(space(1));
    // Historial + parcial de streaming.
    // Cuenta el margen del historial, el compositor y la fila de acciones.
    let body_h =
        (ui.available_height() - 2.0 * CONTROL_H - 2.0 * SPACE_3 - 22.0).clamp(96.0, 1400.0);
    egui::Frame::new()
        .fill(G0)
        .stroke(Stroke::new(1.0, G2))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_height(body_h);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .max_height(body_h)
                .show(ui, |ui| {
                    if app.chat.history.is_empty() && !app.chat.streaming() {
                        ui.label(
                            egui::RichText::new(crate::i18n::t(
                                "Pregunta por la telemetría, el último informe o los \
                                 avistamientos de la sesión.",
                            ))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                        );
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
    let no_model = app.settings.llm_model.trim().is_empty();
    let can_send = !busy && !no_model && !app.chat.draft.trim().is_empty();
    ui.horizontal(|ui| {
        let resp = widgets::text_field(
            ui,
            &mut app.chat.draft,
            "Pregunta sobre esta sesión…",
            (ui.available_width() - if busy { 208.0 } else { 104.0 }).max(120.0),
        );
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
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
            || (enter && resp.has_focus() && can_send)
        {
            let prompt = app.build_assistant_system_prompt();
            app.chat.send(
                prompt,
                app.settings.llm_provider,
                &app.settings.llm_model,
                &app.settings.llm_api_key_env,
            );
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
    ui.add_space(space(1));
    let (label, color) = match role {
        ChatRole::User => ("TÚ", ACCENT),
        ChatRole::Assistant => ("ASISTENTE", GRN),
    };
    ui.label(
        egui::RichText::new(crate::i18n::text(label))
            .font(mono_bold(FONT_LABEL))
            .color(color),
    );
    ui.label(
        egui::RichText::new(crate::i18n::text(text))
            .font(proportional(FONT_CAPTION))
            .color(TXT),
    );
    ui.add_space(space(1));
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
        assert_eq!(matches("SATELITES  batería"), [SettingsPage::Safety]);
        assert_eq!(matches("version diagnostico"), [SettingsPage::System]);
        assert_eq!(matches("CSV  vídeo"), [SettingsPage::Video]);
        assert_eq!(matches("mp4 recuperar"), [SettingsPage::Video]);
        assert_eq!(matches("whoop meteor75"), [SettingsPage::Practice]);
        assert_eq!(matches("calidad gpu"), [SettingsPage::Practice]);
        assert!(matches("csv batería").is_empty());
    }

    #[test]
    fn trace_grid_has_labels_at_small_heights_and_whole_minute_intervals() {
        assert_eq!(chart_ticks(12., false)[0], 20.);
        assert_eq!(chart_ticks(6., false)[0], 10.);
        assert_eq!(chart_ticks(4.5, true)[0], 30.);
        assert_eq!(chart_ticks(8., true)[0], 60.);
        for base in [0., 0.0001, 0.1, 1., 3., 90., 10_000.] {
            for axis in [false, true] {
                let [a, b, c] = chart_ticks(base, axis);
                assert!(a > base && b > a && c > b);
            }
        }
    }

    #[test]
    fn chart_displays_stale_age_but_breaks_the_measurement_line() {
        let rows = [1000., 1001., 20.]
            .into_iter()
            .enumerate()
            .map(|(i, age)| ReplaySample {
                time: i as f64,
                altitude: Some(if i == 1 { 999. } else { 5. }),
                link_age_ms: Some(age),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let alt = Series::new(&rows, 0., |s| s.altitude, &[]);
        assert_eq!(alt.range, Some((5., 5.)));
        assert_eq!(alt.runs.len(), 2);
        let ages = Series::new(&rows, 0., |s| s.link_age_ms, &[]);
        assert_eq!(ages.range, Some((20., 1001.)));
        assert_eq!(ages.runs.len(), 1);
    }

    #[test]
    fn chart_range_ignores_missing_samples_and_preserves_a_flat_series() {
        let series = |values: &[f64]| {
            Series::new(
                &values
                    .iter()
                    .enumerate()
                    .map(|(i, &y)| ReplaySample {
                        time: 1791794520. + i as f64,
                        battery: Some(y),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
                1791794520.,
                |s| s.battery,
                &[],
            )
        };
        assert_eq!(series(&[f64::NAN, f64::INFINITY]).range, None);
        assert_eq!(series(&[62., 62.]).range, Some((62., 62.)));
        let split = series(&[2., f64::NAN, -1., 4.]);
        assert_eq!(split.range, Some((-1., 4.)));
        assert_eq!(split.runs.len(), 2);
        assert_eq!(split.runs[1][0].x, 2.);
        let gap = [0., 1., 7.].map(|time| ReplaySample {
            time,
            altitude: Some(0.),
            ..Default::default()
        });
        assert_eq!(Series::new(&gap, 0., |s| s.altitude, &[]).runs.len(), 2);
        let split = Series::new(&gap, 0., |s| s.altitude, &[false, true, false]);
        assert_eq!(split.runs.len(), 3);
        assert_eq!(split.runs[1][0].x, 1.);
        let late = Series::new(&gap[1..], 0., |s| s.altitude, &[]);
        assert_eq!(late.runs[0][0].x, 1.);
        assert!(Series::new(&gap, 0., |s| s.link_age_ms, &[])
            .runs
            .is_empty());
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
            "T", "L", "F", "R", "P", "K", "H", "M", "F1…F7", "F11", "Tab", "↑ ↓", "←", "Esc",
        ];
        for tecla in reales {
            assert!(
                hoja.contains(&format!("(\"{tecla}\",")),
                "el atajo «{tecla}» no aparece en la hoja ATAJOS"
            );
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
