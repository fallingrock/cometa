//! Overlay controls are rectangular hit targets even where the artwork is
//! smaller. Their placement is measured in logical points, not device pixels.
use super::*;

pub(super) fn segment(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    selected: bool,
) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("cartography", label)),
        Sense::click(),
    );
    let text = t(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let painter = ui.painter_at(rect);
    let fill = if selected {
        G4
    } else if response.hovered() {
        G3
    } else {
        Color32::TRANSPARENT
    };
    let edge = if response.has_focus() {
        Stroke::new(2., ACCENT)
    } else if selected {
        Stroke::new(1., LINE)
    } else {
        Stroke::NONE
    };
    painter.rect(rect, RADIUS, fill, edge, egui::StrokeKind::Inside);
    let color = if selected || response.hovered() {
        TXT
    } else {
        MUT
    };
    let font = if selected {
        head(FONT_BODY)
    } else {
        medium(FONT_BODY)
    };
    let width = painter
        .layout_no_wrap(text.into(), font.clone(), color)
        .size()
        .x;
    let with_icon = icon.filter(|_| width + 36. <= rect.width());
    let prefix = if with_icon.is_some() { 26. } else { 0. };
    if let Some(name) = with_icon {
        let c = rect.center() - Vec2::new((width + prefix) / 2. - 9., 0.);
        widgets::icon(&painter, name, c, 18., color);
    }
    let display = elide(ui, text, &font, (rect.width() - prefix - 10.).max(8.));
    painter.text(
        rect.center() + Vec2::new(prefix / 2., 0.),
        Align2::CENTER_CENTER,
        &display,
        font,
        color,
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = response.clicked();
    if display != text {
        response.on_hover_text(text);
    }
    clicked && gestures::allow_control_click(ui)
}

pub(super) fn icon(ui: &mut Ui, rect: Rect, label: &str, name: &str) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("cartography-icon", label)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t(label)));
    let painter = ui.painter_at(rect);
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, RADIUS, G4);
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                RADIUS,
                Stroke::new(2., ACCENT),
                egui::StrokeKind::Inside,
            );
        }
    }
    match name {
        "+" | "−" | "←" | "›" | "‹" => {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                name,
                medium(crate::theme::FONT_READOUT_COMPACT),
                TXT,
            );
        }
        _ => widgets::icon(&painter, name, rect.center(), 20., TXT),
    }
    response
        .on_hover_text(t(label))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        && gestures::allow_control_click(ui)
}

/// Keep navigation local to the focused canvas, including while a popup
/// or an editable text field owns the keyboard elsewhere in the studio.
pub(super) fn keyboard(
    response: &egui::Response,
    center: &mut Point,
    span: &mut f64,
    minimum: f64,
) {
    use egui::{Key, Modifiers};
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Mapa")));
    if !response.has_focus() || !response.enabled() {
        return;
    }
    response.ctx.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    response.ctx.input_mut(|input| {
        for (modifiers, step) in [(Modifiers::SHIFT, 0.01), (Modifiers::NONE, 0.08)] {
            for (key, axis, dir) in [
                (Key::ArrowUp, 1, 1.),
                (Key::ArrowDown, 1, -1.),
                (Key::ArrowLeft, 0, -1.),
                (Key::ArrowRight, 0, 1.),
            ] {
                if input.consume_key(modifiers, key) {
                    center[axis] =
                        (center[axis] + *span * step * dir).clamp(-WORLD / 2., WORLD / 2.);
                }
            }
        }
        if input.consume_key(Modifiers::NONE, Key::Plus)
            || input.consume_key(Modifiers::NONE, Key::Equals)
        {
            *span = (*span / 1.5).max(minimum);
        }
        if input.consume_key(Modifiers::NONE, Key::Minus) {
            *span = (*span * 1.5).min(WORLD);
        }
    })
}

pub(crate) fn focus(painter: &egui::Painter, rect: Rect) {
    painter.rect_stroke(rect, 0., Stroke::new(4., G0), egui::StrokeKind::Inside);
    painter.rect_stroke(
        rect.shrink(1.),
        0.,
        Stroke::new(2., ICE),
        egui::StrokeKind::Inside,
    );
    let at = rect.center();
    for stroke in [Stroke::new(4., G0), Stroke::new(2., TXT)] {
        painter.hline((at.x - 10.)..=(at.x + 10.), at.y, stroke);
        painter.vline(at.x, (at.y - 10.)..=(at.y + 10.), stroke);
    }
}

fn step_split(split: f32, dir: f32, coarse: bool) -> f32 {
    ((split * 100.).round() + dir * if coarse { 10. } else { 1. }).clamp(5., 95.) / 100.
}

/// A persistent widget ID owns the drag even when the pointer leaves the
/// handle in a single frame. A drag begun on the map never moves the split.
pub(super) fn split(ui: &mut Ui, rect: Rect, ratio: &mut f32, suppress_pointer: bool) -> bool {
    let x = rect.left() + *ratio * rect.width();
    let grip = Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(48., rect.height()));
    let response = ui.interact(
        grip,
        ui.scope_id().with("compare-split"),
        Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::slider(true, (*ratio * 100.).round().into(), t("Cortina"))
    });
    if !suppress_pointer && (response.drag_started() || response.clicked()) {
        response.request_focus();
    }
    if !suppress_pointer && response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            *ratio = ((pos.x - rect.left()) / rect.width()).clamp(0.05, 0.95);
        }
    }
    let focus = response.has_focus();
    if focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
        ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                *ratio = 0.5;
            }
            for (key, dir) in [(egui::Key::ArrowLeft, -1.), (egui::Key::ArrowRight, 1.)] {
                if input.consume_key(egui::Modifiers::SHIFT, key) {
                    *ratio = step_split(*ratio, dir, true);
                } else if input.consume_key(egui::Modifiers::NONE, key) {
                    *ratio = step_split(*ratio, dir, false);
                }
            }
        });
    }
    response
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text(t("Flechas ±1 % · Mayús ±10 % · Intro centra"));
    focus
}

pub(super) fn grip(painter: &egui::Painter, rect: Rect, ratio: f32, focused: bool) {
    let x = rect.left() + ratio * rect.width();
    let middle = Pos2::new(x, rect.center().y);
    painter.vline(
        x,
        rect.y_range(),
        Stroke::new(4., Color32::from_black_alpha(170)),
    );
    painter.vline(x, rect.y_range(), Stroke::new(2., ACCENT));
    if focused {
        painter.circle_stroke(middle, 26., Stroke::new(3., ICE));
    }
    painter.circle(middle, 23., ACCENT, Stroke::new(2., INK));
    for d in [-1., 1.] {
        let tip = middle + Vec2::new(11. * d, 0.);
        for v in [-1., 1.] {
            painter.line_segment(
                [tip, tip + Vec2::new(-6. * d, 6. * v)],
                Stroke::new(2., INK),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_focused_surface_consumes_pan_and_split_shortcuts() {
        let ctx = egui::Context::default();
        let mut center = [0., 0.];
        let mut span = 1000.;
        let mut split_at = 0.5;
        let mut draw = |focus_map: bool, key: Option<egui::Key>, modifiers: egui::Modifiers| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 600.))),
                events: key
                    .into_iter()
                    .map(|key| egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers,
                    })
                    .collect(),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let rect = ui.max_rect();
                let canvas = ui.allocate_rect(rect, Sense::click_and_drag());
                if focus_map {
                    canvas.request_focus();
                } else {
                    let id = ui.scope_id().with("compare-split");
                    ui.memory_mut(|m| m.request_focus(id));
                }
                keyboard(&canvas, &mut center, &mut span, MIN_SPAN);
                split(ui, rect, &mut split_at, false);
            });
            output.textures_delta.clear();
            (center, span, split_at)
        };
        use egui::{Key, Modifiers};
        draw(true, None, Modifiers::NONE);
        assert_eq!(
            draw(true, Some(Key::ArrowRight), Modifiers::NONE),
            ([80., 0.], 1000., 0.5)
        );
        assert_eq!(
            draw(true, Some(Key::ArrowUp), Modifiers::SHIFT),
            ([80., 10.], 1000., 0.5)
        );
        draw(false, None, Modifiers::NONE);
        assert_eq!(
            draw(false, Some(Key::ArrowRight), Modifiers::SHIFT),
            ([80., 10.], 1000., 0.6)
        );
        assert_eq!(
            draw(false, Some(Key::Enter), Modifiers::NONE),
            ([80., 10.], 1000., 0.5)
        );
    }

    #[test]
    fn divider_keys_are_exact_and_keep_both_sides_visible() {
        assert_eq!(step_split(0.5, 1., false), 0.51);
        assert_eq!(step_split(0.51, -1., true), 0.41);
        assert_eq!(step_split(0.91, 1., true), 0.95);
        assert_eq!(step_split(0.07, -1., true), 0.05);
    }
}
