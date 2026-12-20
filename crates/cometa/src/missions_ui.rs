//! Misiones → Historial: maestro-detalle de misiones guardadas, galería de
//! avistamientos y acciones del informe. El estado vive en `atlas_ui::Center`
//! y el mapa en su `Map`; aquí solo se ordena la presentación.
pub(crate) mod charts;

use crate::app::{open_path, CometaApp};
use crate::atlas_ui::same_history_entry;
use crate::i18n::t;
use crate::mission::{self, Mission};
use crate::report::ReportFile;
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::atlas;
use egui::{Color32, RichText, ScrollArea, Ui, Vec2};
use std::path::Path;

/// Ancho a partir del cual hay columna maestra a la izquierda.
const MASTER_BREAK: f32 = 674.0;
const ROW_HEIGHT: f32 = 64.;

#[derive(Default)]
pub(crate) struct LibraryView {
    index: Vec<Entry>,
    filter: Filter,
    visible: Vec<usize>,
    applied: Option<(Filter, String)>,
    reset_scroll: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Video,
    Sightings,
    Gps,
}

struct Entry {
    source: std::sync::Weak<Mission>,
    text: String,
    title: String,
    video: bool,
    sightings: bool,
    gps: bool,
}

impl Entry {
    fn new(m: &std::sync::Arc<Mission>) -> Self {
        let folder = m
            .csv_path
            .as_deref()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy();
        Self {
            source: std::sync::Arc::downgrade(m),
            title: String::new(),
            text: crate::menu::fold(&format!(
                "{} {} {} {folder}",
                m.title(),
                mission::display(m.first()),
                m.source
            )),
            video: m.standalone.is_some() || !m.videos.is_empty(),
            sightings: m.photos.iter().any(|photo| photo.confidence.is_some()),
            gps: m.points().next().is_some(),
        }
    }

    fn matches(&self, filter: Filter, query: &str) -> bool {
        let keep = match filter {
            Filter::All => true,
            Filter::Video => self.video,
            Filter::Sightings => self.sightings,
            Filter::Gps => self.gps,
        };
        keep && query
            .split_whitespace()
            .all(|word| self.text.contains(word))
    }
}

impl LibraryView {
    fn sync(&mut self, history: &[std::sync::Arc<Mission>]) {
        // History replaces immutable records on reload. Weak keys cannot
        // prolong the life of a flight or confuse a reused allocation.
        let mut changed = self.index.len() != history.len();
        self.index.truncate(history.len());
        for (i, flight) in history.iter().enumerate() {
            if let Some(entry) = self.index.get_mut(i) {
                if !std::ptr::eq(entry.source.as_ptr(), std::sync::Arc::as_ptr(flight)) {
                    changed = true;
                    *entry = Entry::new(flight);
                }
            } else {
                self.index.push(Entry::new(flight));
            }
        }
        if !changed {
            return;
        }
        self.applied = None;
        self.visible.clear();
        // Keep duplicate labels stable when a filter hides the other copy.
        let mut copies = std::collections::HashMap::<_, Vec<_>>::new();
        for m in history {
            if let Some(folder) = m.csv_path.as_deref().and_then(Path::parent) {
                copies.entry(m.id.as_str()).or_default().push(folder);
            }
        }
        for folders in copies.values_mut() {
            folders.sort_unstable();
        }
        for (m, entry) in history.iter().zip(&mut self.index) {
            let folders = copies.get(m.id.as_str()).map_or(&[][..], Vec::as_slice);
            entry.title = row_title(m, folders);
        }
    }

    fn apply(&mut self, input: &str) {
        let input = input.trim();
        if self
            .applied
            .as_ref()
            .is_some_and(|(filter, q)| *filter == self.filter && q == input)
        {
            return;
        }
        let query = crate::menu::fold(input);
        self.visible.clear();
        let filter = self.filter;
        self.visible.extend(
            self.index
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| entry.matches(filter, &query).then_some(i)),
        );
        self.applied = Some((filter, input.to_owned()));
    }
}

/// Página Historial completa (maestro-detalle responsivo).
pub fn history(app: &mut CometaApp, ui: &mut Ui) {
    app.missions.library_view.sync(&app.missions.history);
    if app.missions.stale_csv {
        ui.colored_label(
            AMB,
            t("El CSV cambió o ya no está disponible. Vuelve a abrirlo."),
        );
    }
    if app.journal.live.is_none() {
        app.missions.following = false;
    }
    if app.journal.live.is_none() && app.missions.history.is_empty() && !app.missions.is_loading() {
        widgets::section(ui, "Historial de misiones", |ui| {
            if app.missions.stale_recording.is_none() {
                ui.label(t(
                    "Abre un CSV o conecta una fuente de vídeo para registrar tu primera sesión.",
                ));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if widgets::pill_button(ui, "Abrir CSV…", Kind::Primary, true).clicked() {
                    app.pick_replay();
                }
                if widgets::pill_button(ui, "Preparar mapas sin conexión", Kind::Normal, true)
                    .clicked()
                {
                    app.missions.page = crate::atlas_ui::Page::Map;
                }
                if widgets::pill_button(ui, "Actualizar", Kind::Ghost, true).clicked() {
                    app.missions.refresh_history();
                }
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            ui.label(RichText::new(t("Misiones")).font(head(FONT_KPI)).color(TXT));
            if widgets::pill_button(ui, "Abrir CSV…", Kind::Normal, true).clicked() {
                app.pick_replay();
            }
            if widgets::pill_button(ui, "Actualizar", Kind::Ghost, !app.missions.is_loading())
                .clicked()
            {
                app.missions.refresh_history();
            }
            let view = &mut app.missions.library_view;
            for (filter, title) in [
                (Filter::All, "Todos"),
                (Filter::Video, "Vídeo"),
                (Filter::Sightings, "Avistamientos"),
                (Filter::Gps, "GPS"),
            ] {
                let kind = if view.filter == filter {
                    Kind::Selected
                } else {
                    Kind::Ghost
                };
                if widgets::pill_button(ui, title, kind, true).clicked() {
                    view.filter = filter;
                    view.reset_scroll = true;
                }
            }
        });
        let total = ui.available_width();
        let height =
            (ui.clip_rect().bottom() - ui.next_widget_position().y - 76.).clamp(280., 640.);
        if total >= MASTER_BREAK {
            let master_w = (total * 0.31).clamp(208., 348.);
            let gap = SPACE_3;
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.horizontal_top(|ui| {
                    let top = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(Vec2::new(master_w, height), top, |ui| {
                        ui.set_width(master_w);
                        widgets::card(ui, G1, G2, |ui| {
                            ui.set_min_height(height - 26.);
                            master(app, ui);
                        });
                    });
                    let w = total - master_w - gap;
                    ui.allocate_ui_with_layout(Vec2::new(w, height), top, |ui| {
                        ui.set_width(w);
                        widgets::card(ui, G1, G2, |ui| {
                            ui.set_min_height(height - 26.);
                            detail(app, ui);
                        });
                    });
                });
            });
        } else {
            ui.allocate_ui(Vec2::new(total, 212.), |ui| master(app, ui));
            ui.add_space(SPACE_2);
            detail(app, ui);
        }
    }
    if !app.missions.message.is_empty() {
        ui.colored_label(AMB, app.missions.message.clone());
    }
    if let Some(on) = widgets::switch(
        ui,
        "Registro local de misiones",
        "Guarda recorrido GPS, estadísticas e informes al cerrar cada sesión.",
        app.journal.enabled,
    ) {
        if let Err(e) = app.journal.set(on) {
            app.missions.message = e.to_string();
        }
    }
}

/// Columna maestra: misión en directo, buscador y lista filtrable.
fn master(app: &mut CometaApp, ui: &mut Ui) {
    if let Some(live) = app.journal.live.as_ref() {
        if row(ui, live, true, app.missions.following, live.title()).clicked() {
            app.missions.clear_selection();
            app.missions.following = true;
            app.missions.map.fit(live);
        }
    }
    let loading = app.missions.is_loading();
    let width = ui.available_width();
    let changed = widgets::search_field(ui, &mut app.mission_query, "Buscar misión…", width);
    let view = &mut app.missions.library_view;
    view.apply(&app.mission_query);
    if view.visible.is_empty() {
        if loading {
            ui.label(t("Cargando…"));
        } else {
            ui.label(t("Ninguna misión coincide con la búsqueda."));
            if (view.filter != Filter::All || !app.mission_query.trim().is_empty())
                && widgets::pill_button(ui, "Restablecer filtros", Kind::Normal, true).clicked()
            {
                view.filter = Filter::All;
                view.reset_scroll = true;
                app.mission_query.clear();
            }
        }
        return;
    }
    let count = if view.visible.len() == view.index.len() {
        view.visible.len().to_string()
    } else {
        format!("{} / {}", view.visible.len(), view.index.len())
    };
    ui.label(
        RichText::new(format!("{} · {count}", t("Biblioteca")))
            .color(MUT)
            .font(medium(FONT_SMALL)),
    );
    let mut scroll = ScrollArea::vertical()
        .id_salt("missions-master")
        .auto_shrink([false, true]);
    if std::mem::take(&mut view.reset_scroll) || changed {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    let mut choice = None;
    let history = &app.missions.history;
    let chosen = app
        .missions
        .chosen
        .as_ref()
        .filter(|_| !app.missions.following);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = SPACE_2;
        scroll.show_rows(ui, ROW_HEIGHT, view.visible.len(), |ui, range| {
            for &i in &view.visible[range] {
                let m = &history[i];
                let selected = chosen.is_some_and(|c| same_history_entry(c, m));
                let clicked = ui
                    .push_id((&m.id, &m.csv_path), |ui| {
                        row(ui, m, false, selected, view.index[i].title.clone()).clicked()
                    })
                    .inner;
                if clicked {
                    choice = Some(std::sync::Arc::clone(m));
                }
            }
        });
    });
    if let Some(mission) = choice {
        app.missions.following = false;
        app.missions.choose(mission);
    }
}

fn row_title(m: &Mission, folders: &[&Path]) -> String {
    let name = m.title();
    let Some(parent) = m
        .csv_path
        .as_deref()
        .and_then(Path::parent)
        .filter(|_| folders.len() > 1)
    else {
        return name;
    };
    let label = match parent.file_name() {
        Some(folder) => format!("{} · {name}", folder.to_string_lossy()),
        None => name,
    };
    // Two cards can both have a "cometa" folder. Use a stable ordinal,
    // independent of History's most-recent-first order.
    if folders
        .iter()
        .any(|&p| p != parent && p.file_name() == parent.file_name())
    {
        let ordinal = folders.partition_point(|&p| p < parent) + 1;
        return format!("{ordinal} · {label}");
    }
    label
}

/// Fila de misión del maestro: fecha, chip de fuente, duración y avistamientos.
fn row(ui: &mut Ui, m: &Mission, live: bool, selected: bool, title: String) -> egui::Response {
    // El Frame no devuelve Response: se reserva el rect y se interactúa sobre él.
    let (r, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ROW_HEIGHT),
        egui::Sense::click(),
    );
    widgets::reveal_focus(&resp);
    let hovered = resp.hovered() || resp.has_focus();
    let painter = ui.painter_at(r);
    painter.rect(
        r,
        egui::CornerRadius::same(RADIUS_PANEL),
        fill_card(selected, resp.is_pointer_button_down_on()),
        egui::Stroke::new(
            1.0,
            if resp.has_focus() {
                ACCENT
            } else if hovered {
                LINE
            } else if selected {
                ICE_LINE
            } else {
                G1
            },
        ),
        egui::StrokeKind::Inside,
    );
    widgets::icon(
        &painter,
        if m.points().next().is_some() {
            "route"
        } else {
            "replay"
        },
        r.left_center() + Vec2::new(19., 0.),
        18.,
        if selected { ICE } else { MUT },
    );
    let left = r.left() + 36.;
    let right = r.right() - SPACE_3;
    let src = if live { t("En directo") } else { &m.source };
    let src = elide(ui, src, &mono(FONT_LABEL), (right - left) * 0.4);
    let label = painter.layout_no_wrap(src.clone(), mono(FONT_LABEL), if live { GRN } else { MUT });
    let title_w = (right - left - label.size().x - SPACE_3).max(24.);
    let title_y = r.top() + 20.;
    painter.text(
        egui::pos2(left, title_y),
        egui::Align2::LEFT_CENTER,
        elide(ui, &title, &head(FONT_BODY), title_w),
        head(FONT_BODY),
        if live { GRN } else { TXT },
    );
    painter.text(
        egui::pos2(right, title_y),
        egui::Align2::RIGHT_CENTER,
        src,
        mono(FONT_LABEL),
        if live { GRN } else { MUT },
    );
    let mut details = m.duration();
    if m.sightings() > 0 {
        details.push_str(&format!("   ·   {} {}", m.sightings(), t("avistamientos")));
    }
    if m.csv_path.is_some() && m.first() >= 946_684_800. {
        let stamp = mission::display(m.first());
        if right - left < 205. {
            details.push_str(&format!(
                "  ·  {}",
                stamp.split_whitespace().next().unwrap_or_default()
            ));
        } else {
            details.push_str(&format!("   ·   {stamp}"));
        }
    }
    painter.text(
        egui::pos2(left, r.bottom() - 18.),
        egui::Align2::LEFT_CENTER,
        elide(ui, &details, &mono(FONT_LABEL), right - left),
        mono(FONT_LABEL),
        MUT,
    );
    let description = format!("{title} · {}\n{details}", m.source);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, &description)
    });
    resp.on_hover_text(description)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn fill_card(selected: bool, pressed: bool) -> Color32 {
    if pressed {
        G4
    } else if selected {
        ICE_BG
    } else {
        G1
    }
}

// The journal completes asynchronously, possibly after the user has selected
// a different flight or started following live telemetry. Keep this check
// entirely in memory. An existing directory alone cannot identify a report.
fn selected_report(center: &crate::atlas_ui::Center) -> Option<&Path> {
    if center.following || center.is_loading() {
        return None;
    }
    let id = crate::report::report_id(center.chosen.as_ref()?);
    let dir = center.report.as_deref()?;
    (dir.file_name() == Some(id.as_ref())).then_some(dir)
}

/// Panel de detalle de la misión elegida.
fn detail(app: &mut CometaApp, ui: &mut Ui) {
    let selected = if app.missions.following {
        app.journal.live.clone().map(std::sync::Arc::new)
    } else {
        app.missions.chosen.clone()
    };
    if app.missions.is_loading() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(t("Cargando misión…"));
        });
        return;
    }
    let Some(m) = selected else {
        ui.label(
            RichText::new(t("Elige una misión del historial."))
                .font(proportional(FONT_SMALL))
                .color(MUT),
        );
        return;
    };
    // Estado que el cierre necesita, clonado antes: dentro del cierre solo
    // toca `app`, nunca referencias prestadas.
    let following = app.missions.following;
    let height = (ui.available_height() - 192.).clamp(170., 314.);
    ScrollArea::vertical()
        .id_salt(("missions-detail", app.missions.selection))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - SPACE_2).max(168.));
            ui.spacing_mut().item_spacing.y = SPACE_3;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 26.;
                ui.label(
                    RichText::new(elide(
                        ui,
                        &m.title(),
                        &head(FONT_H1),
                        (ui.available_width() - 112.).max(60.),
                    ))
                    .font(head(FONT_H1))
                    .color(TXT),
                )
                .on_hover_text(m.title());
                widgets::chip(
                    ui,
                    if following { "En directo" } else { &m.source },
                    if following { Tone::Ok } else { Tone::Quiet },
                    24.,
                    mono(FONT_LABEL),
                );
            });
            let has_track = m.points().next().is_some();
            let metrics = [
                ("Duración", m.duration()),
                ("Recorrido", charts::quantity(m.distance(), 0, "m")),
                ("Altura max", charts::quantity(m.max_alt(), 1, "m")),
                ("Muestras", m.samples.len().to_string()),
            ];
            if has_track && ui.available_width() > 364. {
                let w = ui.available_width();
                let side = (w * 0.25).clamp(105., 180.);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_3;
                    let top = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(Vec2::new(w - side - SPACE_3, height), top, |ui| {
                        if app.missions.map.thumbnail(ui, &m, height, None).clicked() {
                            app.missions.page = crate::atlas_ui::Page::Map;
                            app.missions.map.fit(&m);
                        }
                    });
                    ui.allocate_ui_with_layout(Vec2::new(side, height), top, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.spacing_mut().interact_size.y = 18.;
                        let h = (height / metrics.len() as f32).floor();
                        for (label, value) in metrics {
                            ui.allocate_ui_with_layout(Vec2::new(side, h), top, |ui| {
                                ui.set_min_height(h);
                                ui.label(
                                    RichText::new(t(label))
                                        .font(medium(FONT_CAPTION))
                                        .color(MUT),
                                );
                                let font = mono_bold(if h < 58. { 14. } else { 18. });
                                ui.label(
                                    RichText::new(elide(ui, &value, &font, side))
                                        .font(font)
                                        .color(TXT),
                                )
                                .on_hover_text(value);
                            });
                        }
                    });
                });
            } else {
                if has_track {
                    if app.missions.map.thumbnail(ui, &m, height, None).clicked() {
                        app.missions.page = crate::atlas_ui::Page::Map;
                        app.missions.map.fit(&m);
                    }
                } else {
                    ui.colored_label(MUT, t("Sin posición GPS"));
                }
                widgets::kpi_strip(ui, &metrics.map(|(label, value)| (label, value, TXT)));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                if widgets::pill_button(ui, "Reproducir", Kind::Primary, true).clicked() {
                    app.missions.page = crate::atlas_ui::Page::Player;
                }
                if widgets::pill_button(ui, "Ver gráficas", Kind::Normal, true).clicked() {
                    app.missions.charts.table = false;
                    app.missions.page = crate::atlas_ui::Page::Charts;
                }
                if widgets::pill_button(ui, "Abrir en Mapa", Kind::Ghost, has_track).clicked() {
                    app.missions.page = crate::atlas_ui::Page::Map;
                    app.missions.map.fit(&m);
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.;
                for (label, value) in [
                    ("Batería min", charts::quantity(m.min_battery(), 0, "%")),
                    ("Avistamientos", m.sightings().to_string()),
                    ("Grabaciones", m.videos.len().to_string()),
                ] {
                    ui.label(RichText::new(t(label)).font(medium(FONT_SMALL)).color(MUT));
                    ui.label(RichText::new(value).font(mono_bold(FONT_BODY)).color(TXT));
                }
            });
            if let Some(review) = app.missions.review.clone().filter(|_| !following) {
                let events = review.events();
                ui.collapsing(format!("{} · {}", t("Incidencias"), events.len()), |ui| {
                    for event in events {
                        if widgets::pill_button(
                            ui,
                            &format!(
                                "{} · {}",
                                mission::dt_text(event.start_s),
                                t(event.kind.label())
                            ),
                            Kind::Normal,
                            true,
                        )
                        .clicked()
                        {
                            app.missions.cursor_s = event.start_s;
                            app.missions.page = crate::atlas_ui::Page::Player;
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                if widgets::pill_button(ui, "Estudio de mapas", Kind::Normal, true).clicked() {
                    app.missions.map.fit(&m);
                    app.missions.open_studio(&mut app.map_studio);
                }
                if !following
                    && widgets::pill_button(ui, "Exportar PDF y GeoJSON", Kind::Normal, true)
                        .clicked()
                {
                    // El informe se compone en el hilo del Journal: nunca bloquea.
                    app.journal.export((*m).clone(), app.missions.selection);
                }
                // Informe ya generado de esta misión.
                if let Some(dir) = selected_report(&app.missions).map(Path::to_owned) {
                    for (label, file) in [
                        ("Abrir informe", ReportFile::Pdf),
                        ("GeoJSON", ReportFile::GeoJson),
                    ] {
                        if widgets::pill_button(ui, label, Kind::Ghost, true).clicked() {
                            let root = cometa_core::cred::flights_dir();
                            if let Some(target) = file.open_target(&root, &dir) {
                                open_path(&target);
                            } else {
                                app.toast(format!("no disponible: {}", file.name()), Tone::Warn);
                            }
                        }
                    }
                }
                for (i, clip) in m.videos.iter().enumerate() {
                    let Some(track) = clip.primary() else {
                        continue;
                    };
                    if widgets::pill_button(ui, &format!("MP4 · {:02}", i + 1), Kind::Ghost, true)
                        .clicked()
                    {
                        open_path(&track.path);
                    }
                }
            });
            // ---- Galería de avistamientos por fuente/etiqueta ----
            gallery(app, ui, &m);
        });
}

/// Galería de fotos marcadas, filtrable, con chips GPS que saltan al mapa.
fn gallery(app: &mut CometaApp, ui: &mut Ui, m: &Mission) {
    if app.missions.following || app.missions.photos.is_empty() {
        return;
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new(format!("{}  ·  {}", t("Fotografías"), m.photos.len()))
            .font(head(FONT_SUB))
            .color(TXT),
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        for label in ["Todos", "Fauna", "Incendio", "Copas", "Manual"] {
            let selected = app.mission_filter == label;
            if widgets::pill_button(
                ui,
                label,
                if selected {
                    Kind::Selected
                } else {
                    Kind::Normal
                },
                true,
            )
            .clicked()
            {
                app.mission_filter = label.to_string();
            }
        }
    });
    let filter = app.mission_filter.clone();
    let images: std::collections::HashMap<_, _> = app
        .missions
        .photos
        .iter()
        .map(|(path, tex)| (path, tex))
        .collect();
    let mut tiles: Vec<_> = m
        .photos
        .iter()
        .filter(|photo| photo_matches(&filter, photo))
        .filter_map(|photo| Some((photo, *images.get(&photo.path)?)))
        .collect();
    tiles.sort_by(|(a, _), (b, _)| a.time.total_cmp(&b.time));
    if tiles.is_empty() && !m.photos.is_empty() {
        ui.label(t("Sin resultados"));
        if filter != "Todos"
            && widgets::pill_button(ui, "Restablecer filtros", Kind::Ghost, true).clicked()
        {
            app.mission_filter = "Todos".into();
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().item_spacing.y = SPACE_2;
        for (photo, tex) in tiles {
            let path = &photo.path;
            ui.vertical(|ui| {
                let stamp = mission::display(photo.time);
                let name = format!("{} · {stamp}", t("Foto"));
                if widgets::image_tile(ui, tex, Vec2::new(149.0, 84.0), false, &name)
                    .on_hover_text(name)
                    .clicked()
                {
                    open_path(path);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.label(RichText::new(stamp).font(mono(FONT_LABEL)).color(MUT));
                    if let Some([a, b]) = photo.gps {
                        if widgets::pill_button(ui, &format!("{a:.5}, {b:.5}"), Kind::Ghost, true)
                            .clicked()
                        {
                            app.missions.map.center = atlas::project([a, b]);
                            app.missions.map.frame_track = false;
                            app.missions.map.span = 480.0;
                            app.missions.page = crate::atlas_ui::Page::Map;
                        }
                    }
                });
            });
        }
    });
}

fn photo_matches(filter: &str, p: &mission::Photo) -> bool {
    let model = p.model.to_lowercase();
    let is_manual = model == "manual";
    let is_fire = model.contains("fire") || model.contains("smoke");
    let is_tree = model.contains("tree") || model.contains("forest");
    match filter {
        "Fauna" => p.confidence.is_some() && !is_fire && !is_tree && !is_manual,
        "Incendio" => is_fire,
        "Copas" => is_tree,
        "Manual" => is_manual || p.confidence.is_none(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn history_index_tracks_replaced_flights_without_keeping_them_alive() {
        let flight = Arc::new(Mission {
            source: "Vídeo exterior".into(),
            csv_path: Some("Alba/Órbita.csv".into()),
            ..Default::default()
        });
        let mut view = LibraryView::default();
        view.sync(std::slice::from_ref(&flight));
        view.apply("Órbita ALBA");
        assert_eq!(view.visible, [0]);
        let entry = &view.index[0];
        assert!(entry.matches(Filter::All, "orbita video alba"));
        assert!(!entry.matches(Filter::All, "alba tarde"));
        assert!(!entry.matches(Filter::Video, "video"));
        assert!(!entry.matches(Filter::Sightings, ""));
        assert!(!entry.matches(Filter::Gps, ""));
        drop(flight);
        assert!(entry.source.upgrade().is_none());

        view.sync(&[Arc::new(Mission {
            source: "Tarde".into(),
            ..Default::default()
        })]);
        view.apply("Órbita ALBA");
        assert!(view.visible.is_empty());
        view.apply("");
        assert_eq!(view.visible, [0]);
        view.filter = Filter::Video;
        view.apply("");
        assert!(view.visible.is_empty());
        assert!(view.index[0].matches(Filter::All, "tarde"));
        assert!(!view.index[0].matches(Filter::All, "alba"));
        view.sync(&[]);
        assert!(view.index.is_empty());
    }

    #[test]
    fn manual_photos_are_not_classified_as_fauna() {
        let manual = crate::mission::Photo {
            path: std::path::PathBuf::new(),
            gps: None,
            model: "Manual".into(),
            confidence: Some(1.0),
            time: 0.,
        };
        assert!(photo_matches("Manual", &manual));
        assert!(!photo_matches("Fauna", &manual));
        let fauna = crate::mission::Photo {
            model: "animal".into(),
            confidence: Some(0.8),
            ..manual
        };
        assert!(photo_matches("Fauna", &fauna));
        assert!(!photo_matches("Manual", &fauna));
    }

    #[test]
    fn identical_csv_rows_distinguish_the_folder_and_only_link_their_own_report() {
        let copy = |folder: &str| {
            Arc::new(Mission {
                id: "csv-same-content".into(),
                csv_path: Some(Path::new("hidden").join(folder).join("vuelo.csv")),
                ..Default::default()
            })
        };
        let local = copy("Vuelos");
        let external = copy("Tarjeta");
        let folders = [Path::new("hidden/Tarjeta"), Path::new("hidden/Vuelos")];
        assert_eq!(row_title(&local, &[]), "vuelo.csv");
        assert_eq!(row_title(&local, &folders), "Vuelos · vuelo.csv");
        assert_eq!(row_title(&external, &folders), "Tarjeta · vuelo.csv");
        let cards = [Path::new("hidden/A/cometa"), Path::new("hidden/B/cometa")];
        assert_eq!(
            row_title(&copy("A/cometa"), &cards),
            "1 · cometa · vuelo.csv"
        );
        assert_eq!(
            row_title(&copy("B/cometa"), &cards),
            "2 · cometa · vuelo.csv"
        );
        let mut center = crate::atlas_ui::Center::default();
        let report = Path::new("reports").join(crate::report::report_id(&local));
        center.report = Some(report.clone());
        center.chosen = Some(local);
        assert_eq!(selected_report(&center), Some(report.as_path()));
        center.chosen = Some(external);
        assert!(selected_report(&center).is_none());
    }

    #[test]
    fn only_the_selected_archived_flight_can_show_its_completed_report() {
        let mut center = crate::atlas_ui::Center::default();
        let flight = |id: &str| {
            Arc::new(Mission {
                id: id.into(),
                ..Default::default()
            })
        };
        let report = Path::new("reports/flight-A");
        center.chosen = Some(flight("flight-A"));
        assert!(selected_report(&center).is_none());
        center.report = Some(report.to_owned());
        assert_eq!(selected_report(&center), Some(report));
        center.clear_selection();
        center.following = true;
        assert!(selected_report(&center).is_none());
        center.chosen = Some(flight("flight-A"));
        assert!(selected_report(&center).is_none());
        center.clear_selection();
        center.chosen = Some(flight("flight-B"));
        // A background export can finish after the selection has changed.
        center.report = Some(report.to_owned());
        assert!(selected_report(&center).is_none());
    }
}
