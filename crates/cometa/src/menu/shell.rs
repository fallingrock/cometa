//! Grafito. Navegación, subpáginas y pie quedan fuera del área de contenido.
//! Las coordenadas son lógicas. El rectángulo que recibe esta vista ya excluye
//! los avisos de vuelo y los controles persistentes de la cabina.
use super::*;
use crate::{
    grafito::{component, layout::*},
    i18n::t,
};
use egui::{Align, Layout, Margin, Response, UiBuilder};

#[derive(Debug)]
struct Grid {
    side: Rect,
    tabs: Rect,
    body: Rect,
    footer: Rect,
    gutter: f32,
}

impl Grid {
    fn new(bounds: Rect, has_tabs: bool) -> Self {
        let compact = bounds.width() < 1160. || bounds.height() < 720.;
        let sidebar = if bounds.width() < 780. {
            160.
        } else if bounds.width() < 1100. {
            188.
        } else {
            MENU_SIDEBAR
        };
        let gutter = if bounds.width() < 1100. {
            20.
        } else {
            MENU_GUTTER
        };
        let top = if compact { 52. } else { MENU_TABS };
        let footer_h = if compact { 60. } else { MENU_FOOTER };
        let side = Rect::from_min_size(bounds.min, Vec2::new(sidebar, bounds.height()));
        let mut tabs = Rect::from_min_max(side.right_top(), bounds.right_top());
        tabs.max.y += top;
        let mut footer = Rect::from_min_max(side.right_bottom(), bounds.right_bottom());
        footer.min.y -= footer_h;
        let inset = if compact {
            12.
        } else if has_tabs {
            24.
        } else {
            32.
        };
        let body = Rect::from_min_max(
            Pos2::new(
                side.right() + gutter,
                (if has_tabs { tabs.bottom() } else { tabs.top() }) + inset,
            ),
            Pos2::new(bounds.right() - gutter, footer.top()),
        );
        Self {
            side,
            tabs,
            body,
            footer,
            gutter,
        }
    }
}

fn region(ui: &mut Ui, rect: Rect, id: &'static str) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.shrink_clip_rect(rect);
    child.spacing_mut().interact_size.y = TOUCH_MIN;
    child.spacing_mut().item_spacing.y = 0.;
    child
}

fn focus(ui: &Ui, rect: Rect, response: &Response) {
    if response.has_focus() {
        ui.painter_at(rect).rect_stroke(
            rect,
            RADIUS,
            Stroke::new(component::FOCUS_WIDTH, ACCENT),
            StrokeKind::Inside,
        );
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
    }
}

fn nav_button(ui: &mut Ui, symbol: &str, title: &str, key: &str, selected: bool) -> Response {
    let h = ui.spacing().interact_size.y.max(TAB_ITEM_H);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let label = t(title);
    let role = if symbol == "close" {
        egui::Role::Button
    } else {
        egui::Role::Tab
    };
    resp.widget_info(|| egui::WidgetInfo::selected(role, ui.is_enabled(), selected, label));
    let p = ui.painter_at(r);
    let active = resp.hovered() || resp.has_focus();
    let reveal = crate::theme::motion_bool(
        ui.ctx(),
        ui.scope_id().with(("nav", title)),
        selected,
        crate::theme::ui_reduced(ui),
        crate::theme::MOTION_FAST,
    );
    if reveal > 0.0 {
        p.rect(
            r,
            8,
            crate::theme::scale_alpha(NAV_ACTIVE_BG, reveal),
            Stroke::new(1., crate::theme::scale_alpha(NAV_ACTIVE_LINE, reveal)),
            StrokeKind::Inside,
        );
    }
    if selected {
        p.rect_filled(
            Rect::from_center_size(r.left_center() + Vec2::new(1.5, 0.), Vec2::new(3., 22.)),
            2.,
            ICE,
        );
    }
    if !selected && active {
        p.rect_filled(r, 8, G3);
    }
    let ink = if active || selected || symbol == "close" {
        TXT
    } else {
        MUT
    };
    let icon_ink = if selected { ICE } else { ink };
    let compact = r.width() < 185.;
    let dx = if compact { 16. } else { 24. };
    let center = r.left_center() + Vec2::new(dx, 0.);
    widgets::icon(&p, symbol, center, 20., icon_ink);
    let left = center.x + if compact { 18. } else { 22. };
    let right = r.right() - if compact { 7. } else { 13. };
    let width = right - left;
    let size = if compact { 14. } else { 15. };
    let typeface = |size| {
        if selected || symbol == "close" {
            head(size)
        } else {
            proportional(size)
        }
    };
    let measure = |font| p.layout_no_wrap(label.to_string(), font, ink).size().x;
    let kbd_w = if key == "Esc" { 44. } else { 35. };
    let show_key = measure(typeface(13.)) + kbd_w + 6. <= width;
    let room = if show_key { width - kbd_w - 6. } else { width };
    let font = if measure(typeface(size)) <= room {
        typeface(size)
    } else {
        typeface(13.)
    };
    let shown = elide(ui, label, &font, room);
    let tip = shown != label || !show_key;
    p.text(
        Pos2::new(left, r.center().y),
        Align2::LEFT_CENTER,
        shown,
        font,
        ink,
    );
    if show_key {
        let kbd = Rect::from_center_size(
            Pos2::new(right - kbd_w * 0.5, r.center().y),
            Vec2::new(kbd_w, 22.),
        );
        p.rect(
            kbd,
            5,
            if selected { CHROME } else { G1 },
            Stroke::new(1., EDGE),
            StrokeKind::Inside,
        );
        p.text(
            kbd.center(),
            Align2::CENTER_CENTER,
            key,
            mono(crate::theme::FONT_LABEL),
            if selected { ICE } else { MUT },
        );
    }
    focus(ui, r, &resp);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if tip {
        resp.on_hover_text(format!("{label} · {key}"))
    } else {
        resp
    }
}

pub(super) fn tab_button(ui: &mut Ui, current: &mut Tab, tab: Tab) -> Response {
    let resp = nav_button(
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

fn sidebar(app: &mut CometaApp, ui: &mut Ui, grid: &Grid, changed: bool) {
    let Grid {
        side, tabs, footer, ..
    } = *grid;
    let p = ui.painter_at(side);
    p.rect_filled(side, 0, G1);
    p.vline(side.right() - 0.5, side.y_range(), Stroke::new(1., G2));
    p.hline(side.x_range(), tabs.bottom() - 0.5, Stroke::new(1., G2));
    p.hline(side.x_range(), footer.top() + 0.5, Stroke::new(1., G2));
    let compact = tabs.height() < MENU_TABS;
    let mast = Rect::from_min_size(side.min, Vec2::new(side.width(), tabs.height()));
    if crate::brand::wordmark(&mut region(ui, mast, "menu_home"), mast, compact).clicked() {
        app.show_start();
        return;
    }
    let lang = Rect::from_min_size(
        Pos2::new(
            side.left() + 16.,
            footer.top() - if compact { 52. } else { 65. },
        ),
        Vec2::new(side.width() - 32., 46.),
    );
    let rows = Rect::from_min_max(
        Pos2::new(side.left() + MENU_NAV_INSET, mast.bottom()),
        Pos2::new(side.right() - MENU_NAV_INSET - 1., lang.top() - 4.),
    );
    let row_h = if rows.height() >= 550. {
        MENU_NAV_ROW_HEIGHT
    } else {
        TOUCH_MIN
    };
    let gap = if rows.height() >= 550. { 5. } else { 0. };
    let remaining = rows.height() - (row_h + gap) * Tab::SIDEBAR.len() as f32;
    let group_h = if remaining >= 72. {
        (remaining / 3.).min(46.)
    } else {
        0.
    };
    let mut nav = region(ui, rows, "menu_sidebar");
    nav.spacing_mut().interact_size.y = row_h;
    nav.spacing_mut().scroll.floating = true;
    ScrollArea::vertical()
        .content_margin(0)
        .id_salt("sections")
        .auto_shrink([false, false])
        .show(&mut nav, |ui| {
            let mut group = "";
            for tab in Tab::SIDEBAR {
                if group != tab.group() && group_h > 0. {
                    group = tab.group();
                    let (r, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), group_h),
                        Sense::hover(),
                    );
                    ui.painter().text(
                        r.left_center() + Vec2::new(12., 2.),
                        Align2::LEFT_CENTER,
                        t(group).to_uppercase(),
                        head(crate::theme::FONT_LABEL),
                        DIM,
                    );
                }
                let resp = tab_button(ui, &mut app.menu_tab, tab);
                if resp.clicked() && tab == Tab::Connection {
                    app.open_connection_picker();
                }
                if changed && app.menu_tab == tab {
                    resp.scroll_to_me(None);
                }
                ui.add_space(gap);
            }
        });
    let mut picker = region(ui, lang, "language");
    crate::i18n::picker(&mut picker);
    let close = Rect::from_min_max(
        Pos2::new(rows.left(), footer.top()),
        Pos2::new(rows.right(), footer.bottom()),
    )
    .shrink2(Vec2::new(0., (footer.height() - TOUCH_MIN) / 2.));
    if nav_button(
        &mut region(ui, close, "menu_close"),
        "close",
        "Cerrar",
        "Esc",
        false,
    )
    .clicked()
    {
        app.menu_open = false;
    }
}

/// Distribute the tab strip evenly when possible, but give longer translations
/// their measured width before distributing any extra room to short labels.
fn tab_widths(width: f32, natural: &[f32]) -> Vec<f32> {
    let mut free = width;
    let mut out = vec![0.; natural.len()];
    let mut remaining = natural.len();
    let mut order: Vec<usize> = (0..remaining).collect();
    order.sort_by(|&a, &b| natural[b].total_cmp(&natural[a]));
    for i in order {
        let w = natural[i].max(TOUCH_MIN).max(free / remaining as f32);
        out[i] = w;
        free -= w;
        remaining -= 1;
    }
    out
}

pub(crate) fn tabs<T: Copy + PartialEq>(ui: &mut Ui, items: &[(&str, T)], current: T) -> Option<T> {
    let mut clicked = None;
    let width = ui.available_width();
    let h = ui.available_height().max(TOUCH_MIN);
    let measure = |size| {
        items
            .iter()
            .map(|(label, _)| {
                ui.painter()
                    .layout_no_wrap(t(label).to_string(), head(size), TXT)
                    .size()
                    .x
                    + 18.
            })
            .collect::<Vec<_>>()
    };
    let mut size = if width < 840. { 14. } else { 15. };
    let mut natural = measure(size);
    if natural.iter().sum::<f32>() > width {
        size = 13.;
        natural = measure(size);
    }
    let widths = tab_widths(width, &natural);
    let current_index = items.iter().position(|(_, val)| *val == current);
    let mut tab_rects = Vec::with_capacity(items.len());
    let id = ui.scope_id().with("last_active");
    let last = ui.data_mut(|d| {
        let prev = d.get_temp::<Option<usize>>(id);
        d.insert_temp(id, current_index);
        prev
    });
    ui.spacing_mut().scroll.floating = true;
    ScrollArea::horizontal()
        .content_margin(0)
        .id_salt("menu_tabs")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal(|ui| {
                for ((label, value), w) in items.iter().zip(widths) {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
                    tab_rects.push(r);
                    let selected = *value == current;
                    let title = t(label);
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Tab,
                            ui.is_enabled(),
                            selected,
                            title,
                        )
                    });
                    let p = ui.painter_at(r);
                    if selected || resp.hovered() {
                        p.rect_filled(
                            r.shrink2(Vec2::new(3., 6.)),
                            RADIUS,
                            if selected { ICE_BG } else { G3 },
                        );
                    }
                    let font = if selected {
                        head(size)
                    } else {
                        proportional(size)
                    };
                    let source = matches!(*label, "DJI Neo" | "BETAFPV" | "Betaflight" | "MAVLink");
                    let glyph = match *label {
                        "DJI Neo" => "dji",
                        "BETAFPV" => "betafpv",
                        "Betaflight" => "betaflight",
                        "MAVLink" => "mavlink",
                        "Historial" => "clock",
                        "Mapa" => "globe",
                        "Reproductor" => "play",
                        "Gráficas" => "replay",
                        "En directo" => "vision",
                        "Tienda de modelos" => "layers",
                        "Ejemplos" => "camera",
                        _ => "",
                    };
                    let tw = p
                        .layout_no_wrap(title.to_string(), font.clone(), TXT)
                        .size()
                        .x;
                    let icon = !glyph.is_empty() && w >= tw + 42.;
                    if icon {
                        let center = r.center() - Vec2::new(tw * 0.5 + 5., 0.);
                        let draw = if source {
                            widgets::brand
                        } else {
                            widgets::icon
                        };
                        draw(&p, glyph, center, 19., if selected { ICE } else { MUT });
                    }
                    let ink = crate::theme::mix(
                        MUT,
                        ICE,
                        crate::theme::motion_bool(
                            ui.ctx(),
                            ui.scope_id().with(("tab-ink", *label)),
                            selected,
                            crate::theme::ui_reduced(ui),
                            crate::theme::MOTION_FAST,
                        ),
                    );
                    p.text(
                        r.center() + Vec2::new(if icon { 14. } else { 0. }, 0.),
                        Align2::CENTER_CENTER,
                        title,
                        font,
                        ink,
                    );
                    if selected && last != Some(current_index) {
                        resp.scroll_to_me(None);
                    }
                    focus(ui, r, &resp);
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        clicked = Some(*value);
                    }
                }
                if let Some(index) = current_index.filter(|_| !tab_rects.is_empty()) {
                    let shown = crate::theme::motion_value(
                        ui.ctx(),
                        ui.scope_id().with("tab-underline"),
                        index as f32,
                        crate::theme::ui_reduced(ui),
                        crate::theme::MOTION_FAST,
                    );
                    let last_i = tab_rects.len() - 1;
                    let shown = shown.clamp(0.0, last_i as f32);
                    let i0 = shown.floor() as usize;
                    let i1 = (i0 + 1).min(last_i);
                    let f = shown - i0 as f32;
                    let a = tab_rects[i0];
                    let b = tab_rects[i1];
                    let left = egui::lerp(a.left()..=b.left(), f) + 8.;
                    let right = egui::lerp(a.right()..=b.right(), f) - 8.;
                    let bottom = egui::lerp(a.bottom()..=b.bottom(), f);
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            Pos2::new(left, bottom - MENU_TAB_UNDERLINE),
                            Pos2::new(right.max(left + 8.), bottom),
                        ),
                        0,
                        ICE,
                    );
                }
            });
        });
    clicked
}

fn menu_header(app: &mut CometaApp, ui: &mut Ui) -> bool {
    match app.menu_tab {
        Tab::Settings => {
            let selected = app
                .settings_query
                .trim()
                .is_empty()
                .then_some(app.settings_page);
            if let Some(Some(page)) = tabs(ui, &SettingsPage::PAGES, selected) {
                app.settings_page = page;
                app.settings_query.clear();
                return true;
            }
        }
        Tab::Autopilot => return app.autopilot.tabs(ui),
        Tab::Connection => return super::connection::header(app, ui),
        Tab::Replay => {
            use crate::atlas_ui::Page;
            let mut pages = vec![
                ("Historial", Some(Page::History)),
                ("Mapa", Some(Page::Map)),
                ("Reproductor", Some(Page::Player)),
                ("Gráficas", Some(Page::Charts)),
            ];
            let practice = app.can_draw_practice_area();
            if app.has_lesson() {
                pages.push(("Simulación local", None));
            } else if practice {
                pages.push(("Zona de práctica", None));
            }
            if !practice {
                app.autopilot.set_missions_editor(false);
            }
            let current = (!app.reviewing_lesson() && !app.autopilot.editing_in_missions())
                .then_some(app.missions.page);
            if let Some(choice) = tabs(ui, &pages, current) {
                app.autopilot
                    .set_missions_editor(choice.is_none() && practice);
                app.set_lesson_review(choice.is_none());
                if let Some(page) = choice {
                    app.missions.page = page;
                }
                return true;
            }
        }
        Tab::Fauna => {
            let selected = if app.library.open {
                1
            } else if app.library.examples_open {
                2
            } else {
                0
            };
            if let Some(index) = tabs(
                ui,
                &[("En directo", 0), ("Tienda de modelos", 1), ("Ejemplos", 2)],
                selected,
            ) {
                app.library.open = index == 1;
                app.library.examples_open = index == 2;
                app.library.detail = None;
                return true;
            }
        }
        _ => {}
    }
    false
}

// Keep notices clear of navigation, tabs and the fixed flight actions.
pub(crate) fn notice_lane(bounds: Rect) -> Rect {
    let grid = Grid::new(bounds, true);
    let mut lane = grid.body;
    lane.min.x = lane.right() - lane.width().min(440.);
    lane
}

fn session(app: &mut CometaApp, ui: &mut Ui, grid: &Grid) {
    let area = grid.footer;
    let p = ui.painter_at(area);
    p.rect_filled(area, 0, CHROME);
    p.hline(area.x_range(), area.top() + 0.5, Stroke::new(1., G2));
    let demo = app.demo.is_some();
    let clip = app.clip_hides_instruments();
    let serial = app.is_elrs();
    let waiting = serial && app.snapshot.dry && app.snapshot.stage != Stage::Live;
    let active = app.wide_controls_active() && !waiting;
    let linked = format::in_link(app.snapshot.stage);
    let status = if clip {
        "Modo demo"
    } else if demo {
        "Simulador"
    } else if waiting {
        if linked {
            "ESPERANDO ELRS"
        } else {
            "Sin conexión"
        }
    } else if serial {
        app.elrs_control_label()
    } else if app.capture.is_some() {
        "HDMI"
    } else if linked {
        "Sesión activa"
    } else if app.controller.busy() {
        "CONECTANDO"
    } else {
        "Sin conexión"
    };
    let row = area.shrink2(Vec2::new(grid.gutter, (area.height() - TOUCH_MIN) * 0.5));
    let interactive = ui.is_enabled() && app.confirm.is_none();
    let mut bar = region(ui, row, "menu_session");
    bar.spacing_mut().item_spacing.x = 12.;
    bar.with_layout(Layout::right_to_left(Align::Center), |ui| {
        // Keep the existing guarded actions. On a video clip there is no
        // simulated aircraft, so we offer only an exit and the source.
        if active && !clip {
            if widgets::touch_icon(
                ui,
                Vec2::new(150., TOUCH_MIN),
                Some("down"),
                if serial { "Gas mínimo" } else { "ATERRIZAR" },
                if serial { "L · ELRS" } else { "B · L" },
                Kind::Normal,
                14.,
                0.,
                app.can_land(),
            )
            .clicked()
            {
                app.land();
            }
            if !serial && !demo && interactive {
                app.force_button(ui, 148., TOUCH_MIN);
            }
        }
        let enter = !linked
            && !demo
            && app.controller.idle_for_demo()
            && app.capture.is_none()
            && matches!(
                app.snapshot.stage,
                Stage::Idle | Stage::Error | Stage::Disconnected
            );
        if (demo || enter)
            && widgets::touch(
                ui,
                Vec2::new(if demo { 182. } else { 220. }, TOUCH_MIN),
                if demo {
                    "Salir de la demo"
                } else {
                    "Volar en simulador"
                },
                "F9",
                if demo { Kind::Ghost } else { Kind::Normal },
                14.,
                0.,
                true,
            )
            .clicked()
        {
            app.toggle_demo(ui.ctx());
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if demo {
                let w = ui
                    .painter()
                    .layout_no_wrap(t(status).into(), head(crate::theme::FONT_BADGE), ICE)
                    .size()
                    .x
                    + 52.;
                let (r, _) = ui.allocate_exact_size(
                    Vec2::new(w.max(126.).min(ui.available_width()), 30.),
                    Sense::hover(),
                );
                let p = ui.painter_at(r);
                p.rect(r, 7, ICE_BG, Stroke::new(1., ICE_LINE), StrokeKind::Inside);
                widgets::icon(
                    &p,
                    if clip { "play" } else { "pad" },
                    r.left_center() + Vec2::new(18., 0.),
                    18.,
                    ICE,
                );
                p.text(
                    r.center() + Vec2::new(13., 0.),
                    Align2::CENTER_CENTER,
                    t(status),
                    head(crate::theme::FONT_BADGE),
                    ICE,
                );
            } else {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t(status))
                            .font(head(crate::theme::FONT_FIELD))
                            .color(MUT),
                    )
                    .truncate(),
                );
            }
            if serial && app.snapshot.crsf_gas.enabled && ui.available_width() >= 180. {
                ui.label(
                    egui::RichText::new(app.gas_readout())
                        .font(mono_bold(crate::theme::FONT_FIELD))
                        .color(ICE),
                );
            }
            if !clip && (active || linked) {
                if let Some(time) = app
                    .snapshot
                    .flight_time_s
                    .filter(|_| ui.available_width() >= 184.)
                {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                    widgets::icon(ui.painter(), "clock", r.center(), 18., MUT);
                    ui.label(
                        egui::RichText::new(cometa_core::telemetry::fmt_clock(Some(time)))
                            .font(mono_bold(crate::theme::FONT_FIELD))
                            .color(TXT),
                    );
                }
                if let Some(batt) = app.snapshot.batt.filter(|_| ui.available_width() >= 82.) {
                    let c = if batt.soc <= app.settings.batt_land_soc {
                        RED_HI
                    } else {
                        GRN
                    };
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
                    widgets::icon(ui.painter(), "battery", r.center(), 20., c);
                    ui.label(
                        egui::RichText::new(format!("{} %", batt.soc))
                            .font(mono_bold(crate::theme::FONT_FIELD))
                            .color(c),
                    );
                }
            }
        });
    });
}

pub(crate) fn heading(ui: &mut Ui, title: &str, subtitle: &str) {
    let size = if ui.available_width() >= 780. {
        28.
    } else {
        24.
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.;
        ui.label(egui::RichText::new(t(title)).font(head(size)).color(TXT));
        if !subtitle.is_empty() {
            ui.label(
                egui::RichText::new(crate::i18n::text(subtitle))
                    .font(proportional(crate::theme::FONT_BODY))
                    .color(MUT),
            );
        }
    });
}

/// A one-point inner stroke and the padding together leave a 442 pt field
/// inside a standard 490 pt settings panel.
pub(crate) fn panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inset = if ui.clip_rect().height() < 520. {
        14.
    } else if ui.available_width() < 450. {
        16.
    } else {
        AUTOPILOT_INSET
    };
    egui::Frame::new()
        .fill(G1)
        .stroke(Stroke::new(component::PANEL_OUTLINE, G2))
        .corner_radius(CornerRadius::same(RADIUS_PANEL))
        .inner_margin(Margin::same((inset - component::PANEL_OUTLINE) as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(8., 12.);
            add(ui)
        })
        .inner
}

pub(super) fn pair(
    app: &mut CometaApp,
    ui: &mut Ui,
    left: impl FnOnce(&mut CometaApp, &mut Ui),
    right: impl FnOnce(&mut CometaApp, &mut Ui),
) {
    if ui.available_width() < 694. {
        panel(ui, |ui| left(app, ui));
        panel(ui, |ui| right(app, ui));
    } else {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = AUTOPILOT_GAP;
            ui.columns(2, |cols| {
                panel(&mut cols[0], |ui| left(app, ui));
                panel(&mut cols[1], |ui| right(app, ui));
            });
        });
    }
}

pub(crate) fn show(app: &mut CometaApp, ui: &mut Ui, rect: Rect) {
    crate::theme::note_reduced(ui, app.reduced_motion());
    let prev_id = ui.scope_id().with("menu_prev_tab");
    let previous = ui.data(|d| d.get_temp::<Tab>(prev_id));
    let has_tabs = |app: &CometaApp| match app.menu_tab {
        Tab::Connection => app.demo.is_none() && !app.connect_brand.is_empty(),
        Tab::Replay | Tab::Settings | Tab::Fauna | Tab::Autopilot => true,
        _ => false,
    };
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0, G0);
    // Give the work surface the full width while browsing the catalogue or
    // drawing an area. Keep the same tabs, close target and session controls.
    let focused = rect.width() >= 780.
        && ((app.menu_tab == Tab::Fauna && app.library.open)
            || (app.menu_tab == Tab::Replay
                && app.autopilot.editing_in_missions()
                && app.can_draw_practice_area()));
    if focused {
        let grid = Grid::new(rect, true);
        let back = Rect::from_min_size(rect.min, Vec2::new(grid.side.width(), grid.tabs.height()));
        p.rect_filled(back, 0, CHROME);
        let mut home = region(
            ui,
            back.shrink2(Vec2::new(SPACE_3, (back.height() - TOUCH_MIN) / 2.)),
            "editor_back",
        );
        let store = app.menu_tab == Tab::Fauna;
        if nav_button(
            &mut home,
            "back",
            app.menu_tab.label(),
            if store { "F2" } else { "F4" },
            false,
        )
        .clicked()
        {
            if store {
                app.library.open = false;
                app.library.examples_open = false;
                app.library.detail = None;
            } else {
                app.autopilot.set_missions_editor(false);
            }
        }
        let close = Rect::from_min_max(
            Pos2::new(rect.left(), grid.footer.top()),
            grid.side.right_bottom(),
        );
        p.rect_filled(close, 0, CHROME);
        p.hline(close.x_range(), close.top() + 0.5, Stroke::new(1., G2));
        if nav_button(
            &mut region(
                ui,
                close.shrink2(Vec2::new(SPACE_3, (close.height() - TOUCH_MIN) / 2.)),
                "editor_close",
            ),
            "close",
            "Cerrar",
            "Esc",
            false,
        )
        .clicked()
        {
            app.menu_open = false;
        }
    } else {
        sidebar(
            app,
            ui,
            &Grid::new(rect, has_tabs(app)),
            previous != Some(app.menu_tab),
        );
    }
    if !app.menu_open {
        return;
    }
    if app.menu_tab != Tab::Replay {
        app.autopilot.set_missions_editor(false);
    }
    let tabbed = has_tabs(app);
    let mut grid = Grid::new(rect, tabbed);
    if focused {
        grid.body.min.x = rect.left() + grid.gutter;
    }
    let mut reset = false;
    if tabbed {
        p.rect_filled(grid.tabs, 0, CHROME);
        p.hline(
            grid.tabs.x_range(),
            grid.tabs.bottom() - 0.5,
            Stroke::new(1., G2),
        );
        let strip = grid.tabs.shrink2(Vec2::new(grid.gutter, 0.));
        let mut header = region(ui, strip, "workspace_tabs");
        reset = header
            .push_id(app.menu_tab, |ui| menu_header(app, ui))
            .inner;
    }
    let tab = app.menu_tab;
    ui.data_mut(|d| d.insert_temp(prev_id, tab));
    let content_id = match tab {
        Tab::Connection => match app.connect_brand.as_str() {
            "dji" => 1,
            "betafpv" => 2 + u8::from(app.lab.open),
            "betaflight" => 4,
            "mavlink" => 5,
            _ => 0,
        },
        Tab::Replay if app.reviewing_lesson() => u8::MAX,
        Tab::Replay if app.autopilot.editing_in_missions() => u8::MAX - 1,
        Tab::Replay => app.missions.page as u8,
        Tab::Settings => app.settings_page as u8,
        Tab::Fauna => {
            if app.library.open {
                1 + u8::from(app.library.detail.is_some())
            } else if app.library.examples_open {
                3
            } else {
                0
            }
        }
        _ => 0,
    };
    let mut body = region(ui, grid.body, "menu_body");
    body.spacing_mut().scroll.floating = true;
    body.spacing_mut().scroll.floating_allocated_width = 0.;
    let mut scroll = ScrollArea::vertical()
        .content_margin(0)
        .id_salt((tab, content_id))
        .auto_shrink([false, false]);
    if reset {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    scroll.show(&mut body, |ui| {
        ui.set_width(grid.body.width());
        ui.spacing_mut().item_spacing.y = if grid.body.height() < 520. { 12. } else { 16. };
        ui.push_id((tab, content_id), |ui| match tab {
            Tab::Connection => connection(app, ui),
            Tab::Settings if app.settings_page == SettingsPage::Stream => {
                let demo = app.demo.is_some();
                let frame = if demo { app.video_image() } else { None };
                app.stream.set_demo_frame(frame);
                if app.stream.show(ui, demo) {
                    app.menu_open = false;
                }
            }
            Tab::Settings => settings(app, ui),
            Tab::Log => log(app, ui),
            Tab::Replay if app.reviewing_lesson() => app.draw_lesson_review(ui),
            Tab::Replay if app.autopilot.editing_in_missions() => app.draw_practice_area(ui),
            Tab::Replay => replay(app, ui),
            Tab::Pad => pad(app, ui),
            Tab::Fauna => fauna(app, ui),
            Tab::Assistant => assistant(app, ui),
            Tab::Autopilot => app.lesson_menu(ui),
        });
    });
    session(app, ui, &grid);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_grid_keeps_the_footer_and_columns_clear() {
        for (w, h, sidebar, body) in [
            (1280., 800., 218., Vec2::new(998., 628.)),
            (960., 600., 188., Vec2::new(732., 476.)),
        ] {
            let frame = Rect::from_min_size(Pos2::new(12., 17.), Vec2::new(w, h));
            let g = Grid::new(frame, true);
            assert_eq!(g.side.width(), sidebar);
            assert_eq!(g.body.size(), body);
            assert_eq!(g.body.bottom(), g.footer.top());
            assert!(g.body.top() > g.tabs.bottom());
            assert!(g.footer.height() >= TOUCH_MIN);
            assert!(g.tabs.height() >= TOUCH_MIN);
            assert!(frame.contains_rect(g.body));
        }
        assert_eq!(
            (MENU_CONTENT_WIDTH - AUTOPILOT_GAP) / 2.,
            AUTOPILOT_COLUMN_WIDTH
        );
        assert_eq!(
            AUTOPILOT_COLUMN_WIDTH - 2. * AUTOPILOT_INSET,
            AUTOPILOT_FIELD_WIDTH
        );
    }
    #[test]
    fn long_translations_keep_their_space_or_scroll() {
        let widths = tab_widths(732., &[55., 110., 72., 86., 120., 68., 71., 83., 60.]);
        assert!((widths.iter().sum::<f32>() - 732.).abs() < 0.1);
        assert!(widths.iter().all(|w| *w >= TOUCH_MIN));
        assert!(widths[4] >= 120.);
        assert_eq!(tab_widths(120., &[15., 121., 64.]), [44., 121., 64.]);
    }

    #[test]
    fn focused_navigation_activates_with_enter_including_autopilot() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        for tab in Tab::SIDEBAR {
            let mut current = tab.next();
            for frame in 0..3 {
                let mut input = egui::RawInput::default();
                if frame > 0 {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: Some(egui::Key::Enter),
                        pressed: frame == 1,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut out = ctx.run_ui(input, |ui| {
                    let response = tab_button(ui, &mut current, tab);
                    if frame == 0 {
                        response.request_focus();
                    }
                });
                out.textures_delta.clear();
            }
            assert_eq!(current, tab);
        }
    }

    #[test]
    fn settings_strip_all_languages_never_squeezes_labels() {
        let raw = concat!(
            include_str!("../../assets/i18n/ui.tsv"),
            include_str!("../../assets/i18n/menu.tsv")
        );
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for language in 0..7 {
                let natural = SettingsPage::PAGES
                    .iter()
                    .map(|(label, _)| {
                        let text = raw
                            .lines()
                            .find(|line| {
                                line.split_once('\t').is_some_and(|(key, _)| key == *label)
                            })
                            .and_then(|row| row.split('\t').nth(language))
                            .unwrap_or(label);
                        ui.painter()
                            .layout_no_wrap(text.into(), head(crate::theme::FONT_BADGE), TXT)
                            .size()
                            .x
                            + 18.
                    })
                    .collect::<Vec<_>>();
                for viewport in [732., 998.] {
                    let widths = tab_widths(viewport, &natural);
                    let required = natural.iter().map(|&v| v.max(TOUCH_MIN)).sum::<f32>();
                    assert!((widths.iter().sum::<f32>() - viewport.max(required)).abs() < 0.1);
                    for (actual, needed) in widths.iter().zip(&natural) {
                        assert!(*actual >= *needed && *actual >= TOUCH_MIN);
                    }
                }
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn settings_and_store_keep_all_actions_above_the_footer() {
        for size in [Vec2::new(960., 600.), Vec2::new(1280., 800.)] {
            let (mut app, ctx) = crate::app::interaction::isolated_app();
            crate::theme::install(&ctx);
            let area = Rect::from_min_size(Pos2::ZERO, size);
            let grid = Grid::new(area, true);
            let draw = |app: &mut CometaApp, events| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(area),
                        events,
                        ..Default::default()
                    },
                    |ui| show(app, ui, area),
                );
                out.textures_delta.clear();
                out.shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(txt) => {
                            Some((txt.galley.text().to_owned(), txt.visual_bounding_rect()))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let find = |app: &mut CometaApp, label: &str, count: usize| {
                // Allow native egui grids and focus scrolling to settle.
                draw(app, vec![]);
                let labels = draw(app, vec![]);
                let hits = labels
                    .iter()
                    .filter(|(s, _)| s == t(label))
                    .collect::<Vec<_>>();
                assert_eq!(hits.len(), count, "{label} at {size:?}: {labels:?}");
                let mut body = grid.body;
                if app.menu_tab == Tab::Fauna && app.library.open {
                    body.min.x = area.left() + grid.gutter;
                }
                for (_, bounds) in &hits {
                    assert!(
                        body.contains_rect(bounds.expand2(Vec2::new(0., 10.))),
                        "{label} at {size:?}: {bounds:?} outside {body:?}"
                    );
                }
                hits[0].1.center()
            };
            let click = |app: &mut CometaApp, pos| {
                for pressed in [true, false] {
                    draw(
                        app,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
            };
            app.show_settings(SettingsPage::Flight);
            let initial = app.settings.flight_profile().fields;
            find(&mut app, "Restablecer", 1);
            find(&mut app, "Ver mando", 1);
            let safety = find(&mut app, "Ver seguridad", 1);
            click(&mut app, safety);
            assert_eq!(app.settings_page, SettingsPage::Safety);
            assert_eq!(app.settings.flight_profile().fields, initial);
            app.menu_tab = Tab::Fauna;
            app.library.use_empty_store();
            app.library.open = true;
            let options = find(&mut app, "Ver opciones", 1);
            click(&mut app, options);
            assert!(app.library.detail.is_some());
            let back = find(&mut app, "Volver a la tienda", 1);
            click(&mut app, back);
            assert!(app.library.detail.is_none());
            find(&mut app, "Ver opciones", 1);
            let fire = find(&mut app, "Incendio", 1);
            click(&mut app, fire);
            find(&mut app, "Descargar", 1);
            let rows = draw(&mut app, vec![]);
            for title in ["Fire & Smoke", "YOLO26s · Wildfire", "YOLO11n · FireSmock"] {
                assert!(rows.iter().any(|(s, _)| s == title), "{title}: {rows:?}");
            }
            let thermal = rows
                .iter()
                .find(|(s, _)| s == "YOLO26 · Thermal Fire")
                .unwrap()
                .1
                .center();
            click(&mut app, thermal);
            let thermal_rows = draw(&mut app, vec![]);
            assert!(thermal_rows
                .iter()
                .any(|(s, _)| s.contains(t("Cámara térmica"))));
            assert!(!thermal_rows
                .iter()
                .any(|(s, _)| s == t("Imagen de ejemplo")));
            assert!(app.library.detail.is_none());
            find(&mut app, "Descargar", 1);
        }
    }

    #[test]
    fn sidebar_cycles_through_every_page_without_changing_f8_and_f9() {
        let mut tab = Tab::Connection;
        for (i, key) in [1, 2, 3, 4, 5, 6, 7, 10].into_iter().enumerate() {
            assert_eq!(tab, Tab::SIDEBAR[i]);
            assert_eq!(tab.fkey(), Some(key));
            assert_eq!(Tab::from_fkey(key), tab);
            assert_eq!(tab.next().prev(), tab);
            tab = tab.next();
        }
        assert_eq!(tab, Tab::Connection);
    }
}
