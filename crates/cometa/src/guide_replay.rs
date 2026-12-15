//! Read-only F4 review of the most recent simulator exercise. Playback only
//! moves a local clock. The guide, simulator, flight journal and map stay put.
use crate::{
    i18n::t,
    mission::dt_text_ms,
    missions_ui::charts::{quantity, step_time},
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::demo_guide::{End, Guide, Sample, Task};
use egui::{pos2, vec2, Align2, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewAction {
    Stay,
    Back,
    Confirm,
    Delete,
    Resize,
}

fn confirm_delete(ui: &mut Ui) -> ReviewAction {
    crate::studio::heading(
        ui,
        "¿Borrar esta repetición?",
        "Se borrará el recorrido del simulador guardado en memoria. Tus vuelos se conservarán.",
        "Simulación local",
        Tone::Info,
    );
    let mut action = ReviewAction::Confirm;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        if widgets::pill_button(ui, "Cancelar", Kind::Normal, true).clicked() {
            action = ReviewAction::Stay;
        }
        if widgets::pill_button(ui, "Confirmar borrado", Kind::Danger, true).clicked() {
            action = ReviewAction::Delete;
        }
    });
    action
}

pub(crate) fn show(
    ui: &mut Ui,
    guide: &Guide,
    cursor: &mut Option<f64>,
    confirm: bool,
) -> ReviewAction {
    if confirm {
        return ui.push_id("delete_simulation_replay", confirm_delete).inner;
    }
    let (name, reference) = match guide.task() {
        Task::Follow => ("Sígueme", "Piloto virtual"),
        Task::Watch => ("Vigilar", "Punto de observación"),
        Task::Search => ("Buscar", "Centro del barrido"),
    };
    let width = ui.available_width();
    let mut back = false;
    let mut resize = false;
    ui.spacing_mut().item_spacing.y = SPACE_3;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        ui.label(
            RichText::new(format!("{} · {}", t("Repetición"), t(name)))
                .font(head(if width < 860. { FONT_HEADING } else { FONT_KPI }))
                .color(TXT),
        );
        widgets::chip(ui, "Simulación local", Tone::Info, 28., medium(FONT_SUB));
        if guide.search_area().is_some() {
            resize = widgets::pill_button(ui, "Ajustar zona", Kind::Normal, true).clicked();
        }
        let button = "Volver al simulador";
        let button_w = ui
            .painter()
            .layout_no_wrap(t(button).into(), medium(FONT_BODY), TXT)
            .size()
            .x
            + 24.;
        ui.add_space((ui.available_size_before_wrap().x - button_w - 1.).max(0.));
        back = widgets::pill_button(ui, button, Kind::Normal, true).clicked();
    });

    let duration = guide.elapsed().max(0.);
    let clock = ui.make_persistent_id("guide_playback");
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    // Pause on tab changes, window deactivation or opening a new recording.
    let last = ui.data_mut(|d| d.remove_temp::<(u64, f64)>(clock));
    let mut at = cursor.unwrap_or(duration).clamp(0., duration);
    let mut playing = false;
    if let Some((previous, time)) = last {
        if cursor.is_some() && previous.abs_diff(frame) <= 1 && ui.input(|i| i.focused) {
            at = (at + (now - time).max(0.)).min(duration);
            playing = at < duration;
        }
    }

    let compact = width < 860.;
    let side = if compact { 212. } else { 262. };
    let stacked = width < 650.;
    let max_height = if compact { 350. } else { 506. };
    let remaining = ui.clip_rect().bottom() - ui.next_widget_position().y;
    let height = if stacked {
        238.
    } else {
        (remaining - TOUCH_MIN - SPACE_3 - SPACE_2).clamp(300., max_height)
    };
    let w = if stacked {
        width
    } else {
        width - side - SPACE_5
    };
    let (map, chart) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    chart.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t("Recorrido")));

    transport(ui, &mut at, duration, &mut playing);
    *cursor = Some(at);

    let samples = guide.samples();
    let sample = interpolate(samples, at);
    if let Some(sample) = sample {
        plot(&ui.painter_at(map), map, guide, sample);
    } else {
        ui.painter().text(
            map.center(),
            Align2::CENTER_CENTER,
            t("Sin datos"),
            medium(FONT_SUB),
            MUT,
        );
    }
    let mut jump = false;
    let delete = if stacked {
        details(ui, reference, sample, guide, &mut jump)
    } else {
        let rect = Rect::from_min_size(
            map.right_top() + vec2(SPACE_5, SPACE_3),
            vec2(side, height - SPACE_3),
        );
        let mut rail = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        details(&mut rail, reference, sample, guide, &mut jump)
    };
    if jump {
        *cursor = guide.watch_entry();
        playing = false;
        ui.ctx().request_repaint();
    }
    if resize {
        return ReviewAction::Resize;
    }
    if back {
        return ReviewAction::Back;
    }
    if delete {
        return ReviewAction::Confirm;
    }
    if playing {
        ui.data_mut(|d| d.insert_temp(clock, (frame, now)));
        ui.ctx().request_repaint();
    }
    ReviewAction::Stay
}

fn transport(ui: &mut Ui, at: &mut f64, duration: f64, playing: &mut bool) {
    let narrow = ui.available_width() < 500.;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        ui.spacing_mut().item_spacing.x = SPACE_3;
        let (icon, label) = if *playing {
            ("pause", "Pausa")
        } else {
            ("play", "Reproducir")
        };
        if widgets::touch_icon(
            ui,
            vec2(140., TOUCH_MIN),
            Some(icon),
            label,
            "",
            Kind::Primary,
            FONT_SUB,
            0.,
            duration > 0.,
        )
        .clicked()
        {
            if *at >= duration {
                *at = 0.;
            }
            *playing = !*playing;
            ui.ctx().request_repaint();
        }
        let text = |time| format!("{} / {}", dt_text_ms(time), dt_text_ms(duration));
        let font = mono(FONT_SUB);
        let clock_w = ui
            .painter()
            .layout_no_wrap(text(duration), font.clone(), TXT)
            .size()
            .x;
        let width = if narrow {
            ui.available_size_before_wrap().x
        } else {
            ui.available_size_before_wrap().x - clock_w - SPACE_3 - 1.
        };
        let enabled = duration > 0. && ui.is_enabled();
        let (rect, response) = ui.allocate_exact_size(
            vec2(width.max(64.), TOUCH_MIN),
            if enabled {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        response
            .widget_info(|| egui::WidgetInfo::slider(enabled, *at, t("Tiempo de reproducción")));
        let track = rect.shrink2(vec2(9., 0.));
        if enabled {
            if response.dragged() || response.clicked() {
                if let Some(p) = response.interact_pointer_pos() {
                    *at = duration * f64::from(egui::remap_clamp(p.x, track.x_range(), 0.0..=1.0));
                    *playing = false;
                    response.request_focus();
                }
            } else if let Some(target) = step_time(&response, *at, duration) {
                *at = target;
                *playing = false;
            }
        }
        let painter = ui.painter_at(rect);
        let x = egui::lerp(track.x_range(), (*at / duration.max(f64::EPSILON)) as f32);
        let y = track.center().y;
        painter.hline(track.x_range(), y, Stroke::new(4., LINE));
        painter.hline(track.left()..=x, y, Stroke::new(4., ICE));
        painter.circle(pos2(x, y), 7., ACCENT, Stroke::new(1.5, G0));
        if response.has_focus() {
            painter.rect_stroke(rect, RADIUS, Stroke::new(2., ICE), egui::StrokeKind::Inside);
        }
        ui.label(RichText::new(text(*at)).font(font).color(TXT));
    });
}

fn details(
    ui: &mut Ui,
    reference: &str,
    sample: Option<Sample>,
    guide: &Guide,
    jump: &mut bool,
) -> bool {
    let end = guide.end();
    let duration = guide.elapsed();
    let reason = match end {
        Some(End::Manual) => "Retomaste el control.",
        Some(End::Lost) => "Se perdió la referencia. La maniobra se interrumpió.",
        Some(End::Stopped) => "La maniobra se detuvo.",
        Some(End::Unavailable) => "No se pudo completar la maniobra.",
        Some(End::Complete) => "Maniobra completada.",
        None => "Maniobra en curso",
    };
    let problem = matches!(end, Some(End::Lost | End::Unavailable));
    ui.spacing_mut().interact_size.y = 18.;
    ui.spacing_mut().item_spacing.y = if guide.task() != Task::Follow {
        4.
    } else {
        SPACE_2
    };
    ui.label(
        RichText::new(t(if end.is_some() {
            "Fin de la maniobra"
        } else {
            "Duración"
        }))
        .font(medium(FONT_SUB))
        .color(MUT),
    );
    ui.label(
        RichText::new(dt_text_ms(duration))
            .font(mono_bold(FONT_TITLE))
            .color(TXT),
    );
    ui.label(
        RichText::new(t(reason))
            .font(head(FONT_SUB))
            .color(if problem { RED } else { TXT }),
    );
    let Some(sample) = sample else { return false };
    ui.add_space(SPACE_2);
    ui.separator();
    ui.add_space(SPACE_2);
    for (drone, name) in [(true, "Dron"), (false, reference)] {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            marker(ui.painter(), r.center(), drone);
            ui.label(RichText::new(t(name)).font(medium(FONT_SUB)).color(TXT));
        });
    }
    ui.add_space(SPACE_2);
    if let (Some(area), Some((rows, total))) = (guide.search_area(), guide.coverage_at(sample.t)) {
        ui.label(
            RichText::new(format!("{} · {area}", t("Zona de búsqueda")))
                .font(medium(FONT_SUB))
                .color(TXT),
        );
        for (complete, label, count) in [
            (true, "Franjas recorridas", format!("{rows}/{total}")),
            (false, "Franjas pendientes", (total - rows).to_string()),
        ] {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                strip_mark(ui.painter(), r.center(), complete);
                ui.label(
                    RichText::new(format!("{}  {count}", t(label)))
                        .font(medium(FONT_SUB))
                        .color(TXT),
                );
            });
        }
        ui.label(
            RichText::new(t("Se mide el recorrido. La simulación no detecta objetos."))
                .font(proportional(FONT_SMALL))
                .color(MUT),
        );
    } else if let Some(entry) = guide.watch_entry() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            ui.painter().circle_filled(r.center(), 4., TXT);
            ui.label(
                RichText::new(t("Cruce simulado"))
                    .font(medium(FONT_SUB))
                    .color(TXT),
            );
        });
        ui.label(
            RichText::new(dt_text_ms(entry))
                .font(mono_bold(FONT_BODY))
                .color(ICE),
        );
        *jump =
            widgets::pill_button_sized(ui, "Ver cruce", Kind::Normal, TOUCH_MIN, true).clicked();
    } else {
        let distance =
            (sample.drone[0] - sample.target[0]).hypot(sample.drone[1] - sample.target[1]);
        ui.label(
            RichText::new(t("Distancia horizontal"))
                .font(medium(FONT_SUB))
                .color(MUT),
        );
        ui.label(
            RichText::new(quantity(Some(distance), 1, "m"))
                .font(mono_bold(FONT_KPI))
                .color(TXT),
        );
    }
    widgets::pill_button_sized(
        ui,
        "Borrar repetición",
        Kind::Ghost,
        TOUCH_MIN,
        end.is_some(),
    )
    .clicked()
}

/// Clamp at the last actual observation. Never extrapolate a lost reference.
fn interpolate(samples: &[Sample], at: f64) -> Option<Sample> {
    let i = samples.partition_point(|s| s.t <= at);
    if i == 0 {
        return samples.first().copied();
    }
    let a = samples[i - 1];
    let Some(b) = samples.get(i) else {
        return Some(a);
    };
    let u = (at - a.t) / (b.t - a.t);
    let between = |a: [f64; 2], b: [f64; 2]| std::array::from_fn(|i| a[i] + u * (b[i] - a[i]));
    Some(Sample {
        t: at,
        drone: between(a.drone, b.drone),
        target: between(a.target, b.target),
    })
}

/// Keep equal east and north scales and a stable frame when seeking.
fn projection(
    rect: Rect,
    samples: &[Sample],
    outline: Option<&[[f64; 2]]>,
) -> (impl Fn([f64; 2]) -> Pos2, f32) {
    let mut bounds = Rect::NOTHING;
    for s in samples {
        for p in [s.drone, s.target] {
            bounds.extend_with(pos2(p[0] as f32, -p[1] as f32));
        }
    }
    for p in outline.into_iter().flatten() {
        bounds.extend_with(pos2(p[0] as f32, -p[1] as f32));
    }
    let scale =
        (rect.width() / bounds.width().max(20.)).min(rect.height() / bounds.height().max(20.));
    let project = move |p: [f64; 2]| {
        rect.center() + (pos2(p[0] as f32, -p[1] as f32) - bounds.center()) * scale
    };
    (project, scale)
}

fn marker(p: &Painter, c: Pos2, drone: bool) {
    if drone {
        p.add(Shape::convex_polygon(
            vec![
                c - vec2(0., 8.),
                c + vec2(8., 0.),
                c + vec2(0., 8.),
                c - vec2(8., 0.),
            ],
            ACCENT,
            Stroke::new(1.5, G0),
        ));
    } else {
        p.circle(c, 6., G1, Stroke::new(2.5, ICE));
    }
}

fn strip_mark(p: &Painter, c: Pos2, complete: bool) {
    if complete {
        p.circle_filled(c, 7., G0);
        p.add(Shape::line(
            vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(5., -4.)],
            Stroke::new(2., GRN),
        ));
    } else {
        p.circle(c, 4., G0, Stroke::new(2., TXT));
    }
}

fn plot(p: &Painter, rect: Rect, guide: &Guide, sample: Sample) {
    if rect.width() < 80. || rect.height() < 100. {
        return;
    }
    let samples = guide.samples();
    let outline = guide.search_outline();
    let (project, scale) = projection(rect.shrink2(vec2(34., 46.)), samples, outline.as_deref());
    p.rect_filled(rect, RADIUS_PANEL, G1);
    // A grid cell and the drawn scale bar represent the same round distance.
    let metres = 60. / scale;
    let unit = 10_f32.powf(metres.log10().floor());
    let length = [1., 2., 5., 10.]
        .into_iter()
        .map(|n| n * unit)
        .find(|&n| n >= metres)
        .unwrap_or(unit * 10.);
    let step = scale * length;
    let ortho = p
        .ctx()
        .data(|d| d.get_temp::<(egui::TextureHandle, f32)>(egui::Id::unique("demo-ortho")));
    let grid = Stroke::new(1., G2);
    let inner = rect.shrink(1.);
    let mut x = inner.center().x - (inner.width() / (2. * step)).floor() * step;
    while x < inner.right() {
        p.vline(x, inner.y_range(), grid);
        x += step;
    }
    let mut y = inner.center().y - (inner.height() / (2. * step)).floor() * step;
    while y < inner.bottom() {
        p.hline(inner.x_range(), y, grid);
        y += step;
    }
    let mut origin = rect.left_bottom() + vec2(16., -15.);
    let north = rect.right_top() + vec2(-23., 28.);
    if let Some((texture, span)) = ortho {
        // The F10 image is centred on the simulator's home. Crop at its real
        // geographic boundary instead of stretching edge pixels past the image.
        let photo = Rect::from_center_size(project([0., 0.]), egui::Vec2::splat(span * scale));
        let crop = photo.intersect(rect);
        if crop.is_positive() && rect.width() >= 410. {
            let uv = |p: Pos2| {
                pos2(
                    (p.x - photo.left()) / photo.width(),
                    (p.y - photo.top()) / photo.height(),
                )
            };
            p.image(
                texture.id(),
                crop,
                Rect::from_min_max(uv(crop.min), uv(crop.max)),
                egui::Color32::from_gray(123),
            );
            let credit = p.layout_no_wrap(
                "PNOA · IGN/CNIG · CC BY 4.0 scne.es".into(),
                proportional(FONT_SMALL),
                TXT,
            );
            let area = Rect::from_min_size(
                rect.left_bottom() + vec2(10., -19. - credit.size().y),
                credit.size() + vec2(14., 8.),
            );
            p.rect_filled(area, 5., HUD_PANEL);
            p.galley(area.min + vec2(7., 4.), credit, TXT);
            origin = rect.right_bottom() - vec2(step + 16., 15.);
            p.rect_filled(
                Rect::from_center_size(north - vec2(0., 2.), vec2(28., 38.)),
                5.,
                HUD_PANEL,
            );
            p.rect_filled(
                Rect::from_min_size(origin - vec2(7., 24.), vec2(step + 14., 31.)),
                5.,
                HUD_PANEL,
            );
        }
    }
    p.arrow(north + vec2(0., 12.), vec2(0., -16.), Stroke::new(1.5, MUT));
    p.text(
        north - vec2(0., 10.),
        Align2::CENTER_CENTER,
        "N",
        mono_bold(FONT_SMALL),
        MUT,
    );

    p.hline(origin.x..=origin.x + step, origin.y, Stroke::new(2., TXT));
    p.text(
        origin - vec2(0., 4.),
        Align2::LEFT_BOTTOM,
        quantity(Some(f64::from(length)), usize::from(length < 1.), "m"),
        mono(FONT_SMALL),
        MUT,
    );
    let split = samples.partition_point(|s| s.t <= sample.t);
    // The full footprint stays visible even when the exercise ended early.
    // White dashes mark unfinished passes. Blue dashes show transfers.
    if let (Some(corners), Some((rows, _))) = (outline.as_ref(), guide.coverage_at(sample.t)) {
        p.add(Shape::closed_line(
            corners.iter().copied().map(&project).collect(),
            Stroke::new(1.5, MUT),
        ));
        for (i, strip) in guide.search_strips().enumerate() {
            let points = strip.map(&project);
            if i >= rows {
                p.extend(Shape::dashed_line(&points, Stroke::new(2., TXT), 6., 4.));
            }
        }
    }
    for (drone, color) in [(false, ICE), (true, ACCENT)] {
        let point = |s: &Sample| project(if drone { s.drone } else { s.target });
        if !drone && outline.is_some() {
            // Keep each dashed polyline continuous across archived samples.
            // A new run starts at the same point where the previous one ends.
            let mut path = Vec::new();
            let mut sweeping = false;
            let paint = |mut path: Vec<Pos2>, active: bool| {
                path.dedup();
                if path.len() < 2 {
                    return;
                }
                for (width, ink) in [(5., egui::Color32::from_black_alpha(180)), (2.4, color)] {
                    let stroke = Stroke::new(width, ink);
                    if active {
                        p.add(Shape::line(path.clone(), stroke));
                    } else {
                        p.extend(Shape::dashed_line(&path, stroke, 4., 4.));
                    }
                }
            };
            for s in samples[..split].iter().chain([&sample]) {
                let current = guide.sweeping_at(s.t);
                let pt = point(s);
                if current != sweeping {
                    path.push(pt);
                    paint(std::mem::take(&mut path), sweeping);
                }
                sweeping = current;
                path.push(pt);
            }
            paint(path, sweeping);
            continue;
        }
        let mut path: Vec<_> = samples[..split]
            .iter()
            .chain([&sample])
            .map(point)
            .collect();
        let mut future: Vec<_> = std::iter::once(&sample)
            .chain(&samples[split..])
            .map(point)
            .collect();
        path.dedup();
        future.dedup();
        if outline.is_none() && future.len() > 1 {
            p.add(Shape::line(future, Stroke::new(1.5, DIM)));
        }
        if path.len() > 1 {
            p.add(Shape::line(
                path.clone(),
                Stroke::new(5., egui::Color32::from_black_alpha(180)),
            ));
            p.add(Shape::line(path, Stroke::new(2.25, color)));
        }
    }
    if let Some((rows, _)) = guide.coverage_at(sample.t) {
        for (i, [_, end]) in guide.search_strips().enumerate() {
            strip_mark(p, project(end), i < rows);
        }
    }
    let drone = project(sample.drone);
    let target = project(sample.target);
    p.line_segment([drone, target], Stroke::new(1., MUT));
    marker(p, target, false);
    if guide.task() == Task::Watch {
        p.circle_stroke(
            target,
            scale * cometa_core::demo_guide::WATCH_RADIUS as f32,
            Stroke::new(1.5, ICE),
        );
        if let Some(xy) = guide.visitor_at(sample.t) {
            let pos = project(xy);
            p.circle_filled(pos, 6., INK);
            p.circle_filled(pos, 4., TXT);
        }
    }
    marker(p, drone, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::checks::Canvas;
    use cometa_core::{demo::demo_snapshot, demo_sim::Sim};

    #[test]
    fn cursor_interpolates_but_never_extrapolates_the_target_after_loss() {
        let first = Sample {
            t: 0.,
            drone: [1., 2.],
            target: [2., 4.],
        };
        let last = Sample {
            t: 1.,
            drone: [5., 6.],
            target: [6., 8.],
        };
        assert_eq!(interpolate(&[], 3.), None);
        assert_eq!(interpolate(&[first], 0.), Some(first));
        let samples = [first, last];
        let middle = interpolate(&samples, 0.25).unwrap();
        assert_eq!(middle.target, [3., 5.]);
        assert_eq!(middle.drone, [2., 3.]);
        assert_eq!(interpolate(&samples, 3.), Some(last));
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(430., 280.));
        let (project, scale) = projection(rect, &samples, None);
        assert_eq!(project([5., 5.]) - project([4., 4.]), vec2(scale, -scale));
        assert!(rect.contains(project(first.drone)));
        assert!(rect.contains(project(last.target)));
    }

    #[test]
    fn dragging_then_stepping_the_clock_pauses_without_restarting() {
        use egui::{Event, Key, Modifiers, PointerButton};
        let canvas = Canvas::new(732.);
        let mut at = 0.;
        let mut playing = true;
        let mut draw = |events| {
            let text = canvas.render(events, |ui| transport(ui, &mut at, 20., &mut playing));
            (at, playing, text)
        };
        let (_, _, text) = draw(vec![]);
        let y = text
            .iter()
            .find(|(s, _)| s == t("Pausa"))
            .unwrap()
            .1
            .center()
            .y;
        let pointer = |x, pressed| Event::PointerButton {
            pos: pos2(x, y),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        draw(vec![
            Event::PointerMoved(pos2(220., y)),
            pointer(220., true),
        ]);
        draw(vec![Event::PointerMoved(pos2(380., y))]);
        let (seek, moving, _) = draw(vec![pointer(380., false)]);
        assert!(!moving && (9.0..14.0).contains(&seek));
        let (stepped, moving, _) = draw(vec![Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(!moving);
        assert_eq!(stepped, seek - 1.);
    }

    #[test]
    fn crossing_link_only_seeks_if_the_exercise_reached_the_event() {
        let sim = Sim::new(&demo_snapshot());
        for width in [732., 998.] {
            let mut guide = Guide::new(Task::Watch, &sim);
            let mut cursor = None;
            let canvas = Canvas::new(width);
            let text = canvas.render(vec![], |ui| {
                show(ui, &guide, &mut cursor, false);
            });
            assert!(!text.iter().any(|(s, _)| s == t("Ver cruce")));
            for _ in 0..140 {
                guide.step(&sim, 0.05);
            }
            guide.finish(End::Stopped);
            let end = guide.elapsed();
            cursor = None;
            canvas.click("Ver cruce", |ui| {
                show(ui, &guide, &mut cursor, false);
            });
            assert_eq!(cursor, Some(5.));
            canvas.render(vec![], |ui| {
                show(ui, &guide, &mut cursor, false);
            });
            assert_eq!(cursor, Some(5.));
            assert_eq!(guide.elapsed(), end);
        }
    }

    #[test]
    fn replay_starts_at_the_event_and_only_moves_the_review_cursor() {
        let sim = Sim::new(&demo_snapshot());
        for width in [732., 998.] {
            for task in [Task::Follow, Task::Watch, Task::Search] {
                let mut guide = Guide::new(task, &sim);
                for _ in 0..50 {
                    guide.step(&sim, 0.05);
                }
                guide.finish(End::Lost);
                let mut cursor = None;
                let canvas = Canvas::new(width);
                let mut back = false;
                let render =
                    |ui: &mut Ui, cursor: &mut Option<f64>| show(ui, &guide, cursor, false);
                let text = canvas.render(vec![], |ui| {
                    render(ui, &mut cursor);
                });
                assert_eq!(cursor, Some(guide.elapsed()));
                assert!(text
                    .iter()
                    .any(|(s, _)| s == t("Se perdió la referencia. La maniobra se interrumpió.")));
                canvas.click("Reproducir", |ui| {
                    render(ui, &mut cursor);
                });
                canvas.render(vec![], |ui| {
                    render(ui, &mut cursor);
                });
                assert!(cursor.is_some_and(|v| v > 0. && v < guide.elapsed()));
                canvas.click("Pausa", |ui| {
                    render(ui, &mut cursor);
                });
                let paused = cursor;
                canvas.click("Volver al simulador", |ui| {
                    back |= render(ui, &mut cursor) == ReviewAction::Back;
                });
                assert!(back);
                assert_eq!(cursor, paused);
                assert_eq!(guide.end(), Some(End::Lost));
            }
        }
    }
}
