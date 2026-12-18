//! Shared form layout for the local Autopilot and video-output rehearsals.
//! The menu supplies the outer margins, the tab bar and vertical scrolling.
use crate::grafito::{component, layout, typography as face};
use crate::i18n::t;
use crate::theme::*;
use crate::widgets::{self, Kind};
use egui::{vec2, Align, Color32, Frame, Layout, Rect, Response, RichText, Stroke, Ui, UiBuilder};

/// Use the space of the menu viewport, not a nested control's own width.
/// The compact variant keeps 44 pt controls and trims only surrounding space.
pub fn compact(ui: &Ui) -> bool {
    ui.clip_rect().width() < 860.
}

pub fn gap(ui: &mut Ui, space: f32) {
    ui.add_space(if compact(ui) {
        (space * 0.4).round()
    } else {
        space
    });
}

pub fn heading(ui: &mut Ui, title: &str, description: &str, status: &str, tone: Tone) {
    heading_tag(ui, title, description, status, tone, None);
}

/// Like [`heading`] with an optional small tag chip right after the title
/// (e.g. a BETA mark). `None` keeps the exact previous layout, so existing
/// callers are unaffected.
pub fn heading_tag(
    ui: &mut Ui,
    title: &str,
    description: &str,
    status: &str,
    tone: Tone,
    tag: Option<(&str, Tone)>,
) {
    ui.spacing_mut().item_spacing.y = 0.;
    let font = head(if ui.available_width() >= 860. {
        FONT_DISPLAY
    } else {
        FONT_KPI
    });
    let text = t(title);
    let status_width = ui
        .painter()
        .layout_no_wrap(t(status).into(), medium(FONT_SUB), MUT)
        .size()
        .x
        + 24.;
    let tag_width = tag
        .map(|(label, _)| {
            ui.painter()
                .layout_no_wrap(t(label).into(), mono(FONT_SMALL), MUT)
                .size()
                .x
                + 38.
        })
        .unwrap_or(0.);
    let wide = ui
        .painter()
        .layout_no_wrap(text.into(), font.clone(), TXT)
        .size()
        .x
        + status_width
        + tag_width
        + 16.
        <= ui.available_width();
    if wide {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), if compact(ui) { 30. } else { 44. }),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(RichText::new(text).font(font).color(TXT));
                if let Some((label, tag_tone)) = tag {
                    ui.add_space(8.);
                    widgets::chip(
                        ui,
                        label,
                        tag_tone,
                        if compact(ui) { 20. } else { 24. },
                        mono(FONT_SMALL),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::chip(
                        ui,
                        status,
                        tone,
                        if compact(ui) { 28. } else { 34. },
                        medium(FONT_SUB),
                    );
                });
            },
        );
    } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text).font(font).color(TXT));
            if let Some((label, tag_tone)) = tag {
                ui.add_space(8.);
                widgets::chip(
                    ui,
                    label,
                    tag_tone,
                    if compact(ui) { 20. } else { 24. },
                    mono(FONT_SMALL),
                );
            }
        });
        ui.add_space(6.);
        widgets::chip(
            ui,
            status,
            tone,
            if compact(ui) { 28. } else { 34. },
            medium(FONT_SUB),
        );
    }
    gap(ui, 5.);
    copy(ui, description);
    gap(ui, 16.);
}

pub fn copy(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(t(text))
            .color(MUT)
            .font(proportional(face::UI15_REGULAR.size)),
    );
}

/// Equal 490 px columns in the standard frame, or 588 + 392 for the output review.
/// The narrowest view stacks cards rather than shrinking their hit areas.
pub fn columns(ui: &mut Ui, share: f32, mut content: impl FnMut(&mut Ui, bool)) {
    let width = ui.available_width();
    if width < 670. {
        content(ui, true);
        ui.add_space(14.);
        content(ui, false);
        return;
    }
    let gap = if width >= 860. {
        layout::AUTOPILOT_GAP
    } else {
        SPACE_3
    };
    let left = ((width - gap) * share).round().min(width - gap - 310.);
    let start = ui.cursor().min;
    let mut height = 0_f32;
    for (first, x, w) in [(true, 0., left), (false, left + gap, width - left - gap)] {
        let rect = Rect::from_min_size(start + vec2(x, 0.), vec2(w, ui.available_height()));
        let mut col = ui.new_child(
            UiBuilder::new()
                .id_salt(first)
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        col.set_width(w);
        content(&mut col, first);
        height = height.max(col.min_size().y);
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(start, vec2(width, height)));
}

pub fn inset(ui: &Ui) -> i8 {
    if compact(ui) {
        12
    } else if ui.available_width() >= 390. {
        layout::AUTOPILOT_INSET as i8
    } else {
        16
    }
}

/// Use minimum heights only. Wrapped and translated text may grow freely.
pub fn panel(ui: &mut Ui, height: f32, pad: i8, add: impl FnOnce(&mut Ui)) {
    let height = if compact(ui) {
        height.min(348.)
    } else {
        height
    };
    let width = ui.available_width();
    let border = if pad == 0 { 0. } else { 1. };
    Frame::new()
        .fill(G1)
        .stroke(Stroke::new(border, G2))
        .corner_radius(RADIUS_PANEL)
        .inner_margin((pad - border as i8).max(0))
        .show(ui, |ui| {
            ui.set_width((width - 2. * f32::from(pad)).max(1.));
            ui.set_min_height((height - 2. * f32::from(pad)).max(0.));
            ui.spacing_mut().item_spacing.y = 0.;
            add(ui);
        });
}

pub fn group(ui: &mut Ui, icon: &str, title: &str) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 26.),
        Layout::left_to_right(Align::Center),
        |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24., 24.), egui::Sense::hover());
            widgets::icon(ui.painter(), icon, r.center(), 22., ICE);
            ui.add(
                egui::Label::new(
                    RichText::new(t(title))
                        .font(head(face::UI18_SEMI_BOLD.size))
                        .color(TXT),
                )
                .wrap(),
            );
        },
    );
    if compact(ui) {
        ui.add_space(8.);
    } else {
        ui.add_space(12.);
        ui.separator();
        ui.add_space(12.);
    }
}

pub fn note(ui: &mut Ui, title: &str, detail: &str) {
    Frame::new()
        .inner_margin(if compact(ui) { 9 } else { 14 })
        .fill(CHROME)
        .stroke(Stroke::new(1., G2))
        .corner_radius(RADIUS)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(title))
                    .font(head(face::UI15_SEMI_BOLD.size))
                    .color(TXT),
            );
            ui.add_space(6.);
            ui.label(
                RichText::new(t(detail))
                    .font(proportional(FONT_SUB))
                    .color(MUT),
            );
        });
}

pub fn caption(ui: &mut Ui, label: &str) -> egui::Id {
    let id = ui
        .label(RichText::new(t(label)).font(medium(FONT_SUB)).color(MUT))
        .id;
    gap(ui, 8.);
    id
}

pub fn select(ui: &mut Ui, label: &str, value: &mut usize, options: &[&str]) {
    let id = caption(ui, label);
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = if compact(ui) {
            TOUCH_MIN
        } else {
            layout::STREAM_FIELD_HEIGHT
        };
        egui::ComboBox::from_id_salt(label)
            .width(ui.available_width())
            .wrap()
            .show_index(ui, value, options.len(), |i| {
                RichText::new(crate::i18n::text(options[i]))
                    .font(proportional(face::UI15_REGULAR.size))
            })
            .labelled_by(id);
    });
}

pub fn segments(ui: &mut Ui, label: &str, value: &mut usize, options: &[&str]) {
    let id = caption(ui, label);
    let width = (ui.available_width() - 3. * (options.len() - 1) as f32) / options.len() as f32;
    let longest = options
        .iter()
        .map(|text| {
            ui.painter()
                .layout_no_wrap(t(text).into(), head(FONT_BODY), TXT)
                .size()
                .x
        })
        .fold(0., f32::max);
    let stacked = longest + 16. > width;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        ui.spacing_mut().item_spacing = vec2(3., 3.);
        let w = if stacked { ui.available_width() } else { width };
        for (i, option) in options.iter().enumerate() {
            let selected = i == *value;
            let response = widgets::touch(
                ui,
                vec2(
                    w,
                    if compact(ui) {
                        TOUCH_MIN
                    } else {
                        layout::STREAM_FIELD_HEIGHT
                    },
                ),
                option,
                "",
                if selected {
                    Kind::Primary
                } else {
                    Kind::Normal
                },
                component::BUTTON_LABEL_SIZE,
                0.,
                true,
            )
            .labelled_by(id);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::RadioButton,
                    ui.is_enabled(),
                    selected,
                    t(option),
                )
            });
            if response.clicked() {
                *value = i;
            }
        }
    });
}

pub fn switch(ui: &mut Ui, label: &str, hint: &str, value: &mut bool) {
    if let Some(selected) = widgets::switch(ui, label, hint, *value) {
        *value = selected;
    }
}

pub fn button(ui: &mut Ui, label: &str, kind: Kind, width: f32) -> Response {
    widgets::touch(
        ui,
        vec2(
            width,
            if compact(ui) {
                TOUCH_MIN
            } else {
                layout::AUTOPILOT_ACTIONS_HEIGHT
            },
        ),
        label,
        "",
        kind,
        component::BUTTON_LABEL_SIZE,
        0.,
        true,
    )
}

/// Logical tab order is identical to the visual order, including on narrow viewports.
pub fn actions(ui: &mut Ui, note: &str, tone: Color32, buttons: &[(&str, Kind)]) -> Option<usize> {
    focused_actions(ui, note, tone, buttons, None)
}

pub fn keyboard_activation(ui: &Ui) -> bool {
    ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
}

/// Move keyboard focus to a safe action after navigation. A held key must
/// never confirm a second page or immediately close a confirmation.
pub fn focused_actions(
    ui: &mut Ui,
    note: &str,
    tone: Color32,
    buttons: &[(&str, Kind)],
    focus: Option<usize>,
) -> Option<usize> {
    let repeating = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Key {
                    key: egui::Key::Enter | egui::Key::Space,
                    repeat: true,
                    pressed: true,
                    ..
                }
            )
        })
    });
    let w = ui.available_width();
    let spacing = 12.;
    let widths = buttons
        .iter()
        .map(|(label, kind)| {
            (ui.painter()
                .layout_no_wrap(t(label).into(), head(FONT_BODY), TXT)
                .size()
                .x
                + 36.)
                .max(if *kind == Kind::Primary { 196. } else { 180. })
                .min(w)
        })
        .collect::<Vec<_>>();
    let total = widths.iter().sum::<f32>() + (buttons.len() - 1) as f32 * spacing;
    let inline = !note.is_empty() && w - total >= 300.;
    let message = || RichText::new(t(note)).font(medium(FONT_SUB)).color(tone);
    if !note.is_empty() && !inline {
        ui.label(message());
        ui.add_space(10.);
    }
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        ui.spacing_mut().item_spacing = vec2(spacing, 8.);
        if inline {
            let width = w - total - spacing;
            ui.allocate_ui_with_layout(
                vec2(width, 44.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(width);
                    ui.add(egui::Label::new(message()).wrap());
                },
            );
        } else if total < w {
            ui.add_space(if buttons.len() == 2 {
                (w - total) / 2.
            } else {
                w - total
            });
        }
        for (i, (label, kind)) in buttons.iter().enumerate() {
            let response = button(ui, label, *kind, widths[i]);
            if focus == Some(i) {
                response.request_focus();
            }
            if response.clicked()
                && (!repeating || response.clicked_by(egui::PointerButton::Primary))
            {
                clicked = Some(i);
            }
        }
    });
    clicked
}

#[cfg(test)]
pub(crate) mod checks {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, Shape};

    /// The compact screen scrolls vertically in the menu's ScrollArea. Give
    /// the body extra vertical room here to also inspect off-screen controls.
    pub struct Canvas {
        ctx: Context,
        width: f32,
        window_height: Option<f32>,
    }

    impl Canvas {
        pub fn new(width: f32) -> Self {
            let ctx = Context::default();
            crate::theme::install(&ctx);
            Self {
                ctx,
                width,
                window_height: None,
            }
        }

        pub fn window(size: egui::Vec2) -> Self {
            Self {
                window_height: Some(size.y),
                ..Self::new(size.x)
            }
        }

        pub fn render(&self, events: Vec<Event>, show: impl FnMut(&mut Ui)) -> Vec<(String, Rect)> {
            let screen = Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(self.width, self.window_height.unwrap_or(1200.)),
            );
            let mut out = self.ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                show,
            );
            out.textures_delta.clear();
            let mut text = Vec::new();
            for s in &out.shapes {
                if let Shape::Text(label) = &s.shape {
                    let bounds = label.visual_bounding_rect();
                    let value = label.galley.text();
                    if value.trim().is_empty() {
                        continue;
                    }
                    assert!(
                        screen.expand(1.).contains_rect(bounds),
                        "label outside {}: {value} {bounds:?}",
                        self.width
                    );
                    if self.window_height.is_none() && crate::i18n::language_code() == "es" {
                        assert!(
                            bounds.bottom() <= if self.width == 998. { 628. } else { 476. },
                            "unexpected vertical scroll: {value} {bounds:?}"
                        );
                    }
                    text.push((value.to_owned(), bounds));
                }
            }
            text
        }

        pub fn click(&self, label: &str, mut show: impl FnMut(&mut Ui)) {
            let text = self.render(vec![], &mut show);
            let (_, r) = text
                .iter()
                .find(|(s, _)| s == t(label))
                .unwrap_or_else(|| panic!("missing control {label}"));
            let pos = r.center();
            for pressed in [true, false] {
                self.render(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    &mut show,
                );
            }
        }
    }
}
