//! A shared, gap-aware clock across Charts, its sample table, the player and map.
use crate::{
    app::CometaApp,
    atlas_ui::Page,
    i18n::{t, text},
    mission::{clock_sum, dt_text, Mission},
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::replay::{self, ReplaySample};
use egui::{Align2, Key, Rect, RichText, Sense, Stroke, Ui, Vec2};

pub(crate) fn replay(app: &mut CometaApp, ui: &mut Ui) {
    if crate::atlas_ui::show(app, ui) {
        return;
    }
    ui.spacing_mut().item_spacing.y = SPACE_2;
    let center = &mut app.missions;
    let active = if center.following {
        app.journal.live.as_ref()
    } else {
        center.chosen.as_deref()
    };
    let Some(m) = active else {
        if center.is_loading() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("Cargando misión…"));
            });
        } else {
            widgets::card(ui, G1, G2, |ui| {
                if app.missions.import_error {
                    ui.colored_label(RED, t("El CSV está vacío o no tiene el formato esperado"));
                } else {
                    ui.colored_label(
                        MUT,
                        t("Abre la telemetría de un vuelo para ver las gráficas."),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if widgets::pill_button(ui, "Abrir CSV…", Kind::Primary, true).clicked() {
                        app.pick_replay();
                    }
                    if widgets::pill_button(ui, "Historial", Kind::Normal, true).clicked() {
                        app.missions.page = Page::History;
                    }
                });
            });
        }
        return;
    };
    let duration = m.playback_duration();
    let at = &mut center.cursor_s;
    *at = (*at).clamp(0., duration);
    let mut open = false;
    let mut close = false;
    let table = center.charts.table;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = SPACE_2;
        let width = (ui.available_width() * 0.32).max(104.);
        ui.vertical(|ui| {
            ui.set_width(width);
            let name = m.title();
            let title = if table { t("Muestras") } else { &name };
            ui.label(RichText::new(elide(ui, title, &head(FONT_H1), width)).font(head(FONT_H1)))
                .on_hover_text(name);
            let hint = format!(
                "{}  /  {}",
                dt_text(*at),
                text(format!("{} muestras", m.samples.len()))
            );
            ui.label(
                RichText::new(elide(ui, &hint, &mono(FONT_CAPTION), width))
                    .font(mono(FONT_CAPTION))
                    .color(MUT),
            )
            .on_hover_text(hint);
        });
        if widgets::pill_button(
            ui,
            if table {
                "Volver a gráficas"
            } else {
                "Ver tabla"
            },
            Kind::Ghost,
            table || !m.samples.is_empty(),
        )
        .clicked()
        {
            center.charts.table = !table;
            center.charts.reveal = !table;
            center.charts.refocus = table;
        }
        if widgets::pill_button(ui, "Historial", Kind::Normal, true).clicked() {
            center.page = Page::History;
        }
        if widgets::pill_button(ui, "Reproductor", Kind::Normal, true).clicked() {
            center.page = Page::Player;
        }
        ui.menu_button(t("Archivo"), |ui| {
            if widgets::pill_button(ui, "Abrir CSV…", Kind::Normal, true).clicked() {
                open = true;
                ui.close();
            }
            if m.csv_path.is_some()
                && widgets::pill_button(ui, "Cerrar CSV", Kind::Ghost, true).clicked()
            {
                close = true;
                ui.close();
            }
        });
    });
    if m.skipped > 0 {
        ui.colored_label(AMB, text(format!("Filas omitidas: {}", m.skipped)));
    }
    if center.following {
        ui.colored_label(GRN, t("En directo"));
    }
    if open {
        app.pick_replay();
        return;
    }
    if close {
        center.clear_selection();
        return;
    }
    widgets::card(ui, G1, G2, |ui| {
        let room = (ui.clip_rect().bottom() - ui.next_widget_position().y - SPACE_4).max(80.);
        let charts = &mut center.charts;
        let target = if charts.table {
            charts.rows(ui, m, center.selection, *at, room)
        } else {
            charts.show(ui, m, center.selection, *at, room)
        };
        if let Some(time) = target {
            *at = time.clamp(0., duration);
            ui.ctx().request_repaint();
        }
    });
}

/// Exact time steps, independent of slider width or sample frequency.
pub(crate) fn step_time(response: &egui::Response, at: f64, duration: f64) -> Option<f64> {
    if !response.has_focus() || !response.enabled() {
        return None;
    }
    response.ctx.memory_mut(|mem| {
        mem.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            },
        )
    });
    response.ctx.input_mut(|input| {
        for (modifiers, step) in [(egui::Modifiers::SHIFT, 10.), (egui::Modifiers::NONE, 1.)] {
            for (key, sign) in [(Key::ArrowRight, 1.), (Key::ArrowLeft, -1.)] {
                if input.consume_key(modifiers, key) {
                    return Some((at + sign * step).clamp(0., duration));
                }
            }
        }
        None
    })
}

pub(crate) fn quantity(v: Option<f64>, decimals: usize, unit: &str) -> String {
    let Some(v) = v.filter(|n| n.is_finite()) else {
        return "—".into();
    };
    let mut s = format!("{v:.decimals$}");
    if !matches!(crate::i18n::language_code(), "en" | "zh") {
        s = s.replace('.', ",");
    }
    format!("{s} {unit}")
}

/// Show the nearest recorded row only within a continuous interval. A gap
/// in telemetry must not be labelled with a measurement from another time.
fn sample_row(m: &Mission, at: f64) -> Option<usize> {
    m.reading_at(at)?;
    let delta = |s: &ReplaySample| clock_sum(s.time, -m.first()) - at;
    let upper = m.samples.partition_point(|s| delta(s) < 0.);
    match (upper.checked_sub(1), m.samples.get(upper)) {
        (Some(i), Some(row)) if -delta(&m.samples[i]) < delta(row) => Some(i),
        (_, Some(_)) => Some(upper),
        (prev, None) => prev,
    }
}

fn travelled(m: &Mission) -> Vec<Option<f64>> {
    let mut total = 0.;
    let mut previous: Option<ReplaySample> = None;
    let breaks = m.frame_breaks();
    m.samples
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let current = row.for_review();
            let before = previous.replace(current);
            let point = current.gps?;
            if let Some(prev) = before.filter(|s| {
                current.time - s.time <= replay::MAX_GAP_S && breaks.get(i) != Some(&true)
            }) {
                if let Some(other) = prev.gps {
                    total += cometa_core::atlas::distance(other, point);
                }
            }
            Some(total)
        })
        .collect()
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
    distance: Vec<Option<f64>>,
    terrain_column: bool,
    pub(crate) table: bool,
    pub(crate) reveal: bool,
    refocus: bool,
}
impl Charts {
    fn rows(&mut self, ui: &mut Ui, m: &Mission, revision: u64, at: f64, room: f32) -> Option<f64> {
        if m.samples.is_empty() {
            ui.label(t("Sin datos"));
            return None;
        }
        self.update(m, revision);
        let selected = sample_row(m, at);
        let visible = ((room - TOUCH_MIN) / TOUCH_MIN).floor().max(1.);
        let height = visible * TOUCH_MIN;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("samples", revision))
            .max_height(height)
            .auto_shrink([false, true]);
        let reveal = std::mem::take(&mut self.reveal);
        if reveal {
            let at_row = selected.unwrap_or_else(|| {
                m.samples
                    .partition_point(|s| clock_sum(s.time, -m.first()) < at)
            });
            scroll = scroll.vertical_scroll_offset(
                (at_row as f32 - (visible * 0.5).floor()).max(0.) * TOUCH_MIN,
            );
        }
        let headers = [
            "Tiempo",
            "Altitud",
            "Velocidad",
            "Batería",
            "Edad telemetría",
            "Recorrido",
            if self.terrain_column {
                "Cota · MDT05"
            } else {
                "Rumbo"
            },
        ];
        let width = (ui.available_width() - SPACE_3).max(1.);
        let cols = if width >= 760. {
            7
        } else if width >= 540. {
            6
        } else {
            5
        };
        let draw = |ui: &Ui, rect: Rect, values: &[String], color, header: bool| {
            let painter = ui.painter_at(rect);
            let font = if header {
                medium(FONT_SMALL)
            } else {
                mono(FONT_BODY)
            };
            let col = width / cols as f32;
            for (i, s) in values.iter().take(cols).enumerate() {
                let x = rect.left() + col * (i + 1) as f32 - SPACE_2;
                painter.text(
                    egui::pos2(x, rect.center().y),
                    Align2::RIGHT_CENTER,
                    elide(ui, s, &font, (col - SPACE_2).max(8.)),
                    font.clone(),
                    color,
                );
            }
        };
        let mut seek = None;
        ui.spacing_mut().item_spacing.y = 0.;
        let (header, _) = ui.allocate_exact_size(Vec2::new(width, TOUCH_MIN), Sense::hover());
        let names = headers.map(|s| t(s).to_owned());
        draw(ui, header, &names, MUT, true);
        if self.terrain_column && cols == headers.len() {
            ui.interact(header, ui.scope_id().with("mdt05-credit"), Sense::hover())
                .on_hover_text(format!(
                    "{} · {}",
                    t("El Encinar · Simulador"),
                    crate::map_studio::bundled::CREDIT
                ));
        }
        scroll.show_rows(ui, TOUCH_MIN, m.samples.len(), |ui, range| {
            for i in range {
                let s = m.samples[i].for_review();
                let elapsed = clock_sum(s.time, -m.first());
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, TOUCH_MIN), Sense::click());
                let active = selected == Some(i);
                let values = [
                    dt_text(elapsed),
                    quantity(s.altitude, 1, "m"),
                    quantity(s.speed, 1, "m/s"),
                    quantity(s.battery, 0, "%"),
                    quantity(s.link_age_ms, 0, "ms"),
                    quantity(self.distance[i], 0, "m"),
                    if self.terrain_column {
                        quantity(
                            s.gps.and_then(crate::map_studio::bundled::elevation),
                            1,
                            "m",
                        )
                    } else {
                        quantity(s.yaw, 0, "°")
                    },
                ];
                let info = names
                    .iter()
                    .zip(&values)
                    .map(|(h, v)| format!("{h} {v}"))
                    .collect::<Vec<_>>()
                    .join(" · ");
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &info));
                if reveal && active {
                    response.request_focus();
                }
                if response.clicked() {
                    seek = Some(elapsed);
                }
                let fill = if active {
                    GRN_BG
                } else if response.hovered() {
                    G3
                } else {
                    G1
                };
                let line = if response.has_focus() {
                    Stroke::new(2., ACCENT)
                } else if active {
                    Stroke::new(1., GRN_LINE)
                } else {
                    Stroke::NONE
                };
                if !active {
                    ui.painter()
                        .hline(rect.x_range(), rect.top(), Stroke::new(1., G2));
                }
                ui.painter()
                    .rect(rect, RADIUS, fill, line, egui::StrokeKind::Inside);
                draw(ui, rect, &values, if active { GRN } else { TXT }, false);
                response
                    .on_hover_text(info)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        });
        seek
    }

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
        let mut focus = std::mem::take(&mut self.refocus)
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::G));
        for (i, (_, field)) in SERIES.iter().enumerate() {
            let value = cursor.as_ref().and_then(*field);
            let range = (m.playback_duration(), at);
            if let Some(time) = self.series[i].show(ui, i, range, value, height, focus) {
                seek = Some(time);
            }
            if self.series[i].range.is_some() {
                focus = false;
            }
        }
        seek
    }

    pub(crate) fn distance_at(&mut self, m: &Mission, revision: u64, at: f64) -> Option<f64> {
        self.update(m, revision);
        self.distance.get(sample_row(m, at)?).copied().flatten()
    }

    fn update(&mut self, m: &crate::mission::Mission, revision: u64) {
        let key = (m.id.clone(), m.samples.len(), revision);
        if self.key.as_ref() != Some(&key) {
            self.series = SERIES
                .map(|(_, field)| Series::new(&m.samples, m.first(), field, m.frame_breaks()));
            self.distance = travelled(m);
            self.terrain_column = m.samples.iter().all(|s| s.yaw.is_none())
                && m.points()
                    .next()
                    .and_then(crate::map_studio::bundled::elevation)
                    .is_some();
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

        (duration, at): (f64, f64),
        value: Option<f64>,
        height: f32,
        focus: bool,
    ) -> Option<f64> {
        use crate::i18n::t;
        use egui_plot::{Line, Plot, PlotPoints, Points, VLine};
        let title = t(SERIES[index].0);
        let trace = [GRN, TXT, ICE][index];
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
                egui::RichText::new(quantity(
                    value,
                    usize::from(index == 0),
                    ["m", "%", "ms"][index],
                ))
                .font(mono_bold(FONT_SUB))
                .color(trace),
            );
            if ui.available_width() < 182. {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} – {}",
                        quantity(Some(lo), usize::from(index == 0), "").trim(),
                        quantity(Some(hi), usize::from(index == 0), ["m", "%", "ms"][index])
                    ))
                    .font(mono(FONT_LABEL))
                    .color(MUT),
                );
            });
        });
        // Use the same horizontal scale and time cursor across all three traces.
        // Gaps remain separate, even when a missing sample spans just one tick.
        let result = Plot::new(("replay", index))
            .show_x(false)
            .show_y(false)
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
                if plot.response().clicked_by(egui::PointerButton::Primary)
                    || plot.response().dragged()
                {
                    plot.pointer_coordinate().map(|p| p.x.clamp(0., duration))
                } else {
                    None
                }
            });
        let response = &result.response;
        response.widget_info(|| egui::WidgetInfo::slider(true, at, title));
        if focus || response.drag_started() || result.inner.is_some() {
            response.request_focus();
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect,
                RADIUS,
                Stroke::new(2., ICE),
                egui::StrokeKind::Inside,
            );
        }
        result.inner.or_else(|| step_time(response, at, duration))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_and_trace_keys_step_time_without_passing_either_endpoint() {
        let ctx = egui::Context::default();
        let frame = |key: egui::Key, modifiers: egui::Modifiers, at: f64| {
            let mut value = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ui| {
                    let response =
                        ui.allocate_response(Vec2::new(150., 44.), Sense::click_and_drag());
                    response.request_focus();
                    value = step_time(&response, at, 12.);
                },
            );
            output.textures_delta.clear();
            value
        };
        assert_eq!(frame(Key::ArrowLeft, egui::Modifiers::NONE, 0.3), Some(0.));
        assert_eq!(
            frame(Key::ArrowRight, egui::Modifiers::NONE, 2.25),
            Some(3.25)
        );
        assert_eq!(
            frame(Key::ArrowRight, egui::Modifiers::SHIFT, 4.2),
            Some(12.)
        );
        assert_eq!(frame(Key::ArrowLeft, egui::Modifiers::SHIFT, 12.), Some(2.));
    }

    #[test]
    fn sample_view_uses_session_clock_and_never_joins_gps_across_missing_rows() {
        let session = Mission {
            samples: [0., 1., 2., 9., 10.]
                .into_iter()
                .map(|time| ReplaySample {
                    time: time + 10.,
                    gps: Some([40. + time * 0.001, -3.]),
                    link_age_ms: (time == 1.).then_some(1500.),
                    ..Default::default()
                })
                .collect(),
            playback_origin: Some(8.),
            ..Default::default()
        };
        assert_eq!(sample_row(&session, 0.), None);
        assert_eq!(sample_row(&session, 4.), Some(2));
        assert_eq!(sample_row(&session, 8.), None);
        let dist = travelled(&session);
        assert_eq!(&dist[..4], &[Some(0.), None, Some(0.), Some(0.)]);
        assert_eq!(dist[4], session.distance());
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
}
