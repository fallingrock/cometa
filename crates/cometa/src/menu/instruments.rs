//! Input monitor, driven exclusively by the current normalized controller sample.
//! A blank connection never gets a fabricated neutral position.
use cometa_core::sticks::{GamepadReading, BUTTON_NAMES};
use egui::{Align2, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::{i18n::t, theme::*};

/// The movement and button labels are read-only instruments, not touch targets.
pub(super) fn controls(ui: &mut Ui, pad: GamepadReading, deadzone: f32) {
    let w = ui.available_width();
    let k = (w / 440.).min(1.35);
    let (r, response) = ui.allocate_exact_size(Vec2::new(w, 270. * k), Sense::hover());
    let p = ui.painter_at(r);
    let point = |x: f32, y: f32| Pos2::new(r.center().x + (x - 220.) * k, r.top() + y * k);
    let mut readout = String::new();
    for (i, (x, y, side, trigger)) in [
        (pad.lx, pad.ly, "IZQ.", pad.lt),
        (pad.rx, pad.ry, "DER.", pad.rt),
    ]
    .into_iter()
    .enumerate()
    {
        let cx = if i == 0 { 104. } else { 336. };
        let center = point(cx, 110.);
        let radius = 59. * k;
        let (x, y) = (x.clamp(-1., 1.) as f32, y.clamp(-1., 1.) as f32);
        let side = t(side);
        let active = x.abs().max(y.abs()) > deadzone;
        p.circle_filled(center, radius, G0);
        p.circle_stroke(
            center,
            radius,
            Stroke::new(1.5, if active { ICE } else { DIM }),
        );
        p.line_segment(
            [point(cx - 59., 110.), point(cx + 59., 110.)],
            Stroke::new(1., G4),
        );
        p.line_segment([point(cx, 51.), point(cx, 169.)], Stroke::new(1., G4));
        p.rect_stroke(
            Rect::from_center_size(center, Vec2::splat(2. * deadzone * radius)),
            1,
            Stroke::new(1., DIM),
            StrokeKind::Inside,
        );
        let knob = center + Vec2::new(x, -y) * radius;
        p.circle_filled(knob, 8. * k, if active { GRN } else { MUT });
        p.circle_stroke(
            knob,
            13. * k,
            Stroke::new(1., if active { GRN } else { MUT }),
        );
        let label = if i == 0 { "LT" } else { "RT" };
        let track = Rect::from_center_size(point(cx, 22.), Vec2::new(100., 6.) * k);
        p.rect_filled(track, 3, G4);
        let level = trigger.clamp(0., 1.) as f32;
        if level > 0. {
            p.rect_filled(
                Rect::from_min_size(track.min, Vec2::new(track.width() * level, track.height())),
                3,
                GRN,
            );
        }
        let font = mono((14. * k).clamp(11., 16.));
        p.text(
            point(cx - 64., 22.),
            Align2::RIGHT_CENTER,
            label,
            font.clone(),
            MUT,
        );
        p.text(
            point(cx + 59., 22.),
            Align2::LEFT_CENTER,
            format!("{:.0}%", 100. * level),
            font.clone(),
            TXT,
        );
        let text = format!("{side}  {x:+.2}  {y:+.2}");
        p.text(point(cx, 191.), Align2::CENTER_CENTER, &text, font, TXT);
        readout.push_str(&format!("{text} · {label} {level:.2}  "));
    }
    for (i, (mask, name)) in BUTTON_NAMES.iter().enumerate() {
        let held = pad.buttons & mask != 0;
        let center = point(34. + 62. * (i % 7) as f32, 222. + 32. * (i / 7) as f32);
        let key = Rect::from_center_size(center, Vec2::new(56., 26.) * k);
        let name = t(name);
        p.rect(
            key,
            RADIUS_SM,
            if held { GRN_BG } else { G3 },
            Stroke::new(if held { 2. } else { 1. }, if held { GRN } else { G4 }),
            StrokeKind::Inside,
        );
        p.text(
            center,
            Align2::CENTER_CENTER,
            elide(ui, name, &mono_bold(FONT_LABEL), key.width() - 4.),
            mono_bold(FONT_LABEL),
            if held { GRN } else { MUT },
        );
        if held {
            p.circle_filled(key.right_top() - Vec2::new(5., -4.), 2.5, GRN);
            readout.push_str(name);
            readout.push(' ');
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &readout));
}

/// Generic layout key only. It never indicates a detected vendor or device.
pub(super) fn unlinked(ui: &mut Ui) {
    let width = ui.available_width();
    let k = (width / 406.).min(1.12);
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, 196. * k), Sense::hover());
    let p = ui.painter_at(area);
    let point = |x: f32, y: f32| Pos2::new(area.center().x + x * k, area.top() + y * k);
    let line = Stroke::new(1.6, DIM);
    for side in [-1., 1.] {
        let q = |x: f32, y: f32| point(x * side, y);
        for points in [
            [q(0., 24.), q(76., 24.), q(113., 10.), q(135., 43.)],
            [q(135., 43.), q(152., 69.), q(181., 189.), q(142., 185.)],
            [q(142., 185.), q(121., 184.), q(102., 138.), q(75., 138.)],
            [q(75., 138.), q(46., 138.), q(23., 136.), q(0., 136.)],
        ] {
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                points,
                false,
                egui::Color32::TRANSPARENT,
                line,
            ));
        }
        let trigger = Rect::from_center_size(q(92., 12.), Vec2::new(46., 8.) * k);
        p.rect_filled(trigger, 4, EDGE);
        p.circle_stroke(q(23., 65.), 7. * k, Stroke::new(1., DIM));
    }
    let stick = |pos| {
        p.circle_filled(pos, 26. * k, G0);
        p.circle_stroke(pos, 26. * k, Stroke::new(1.25, EDGE));
        p.circle(pos, 19. * k, G3, line);
        p.circle_stroke(pos, 15. * k, Stroke::new(1., EDGE));
    };
    stick(point(-96., 66.));
    stick(point(49., 102.));
    for (x, y, letter) in [
        (96., 90., "A"),
        (120., 66., "B"),
        (72., 66., "X"),
        (96., 42., "Y"),
    ] {
        p.circle(point(x, y), 11. * k, G3, Stroke::new(1., DIM));
        p.text(
            point(x, y),
            Align2::CENTER_CENTER,
            letter,
            head((12. * k).max(10.)),
            MUT,
        );
    }
    for size in [Vec2::new(42., 14.), Vec2::new(14., 42.)] {
        p.rect_filled(Rect::from_center_size(point(-49., 102.), size * k), 3, LINE);
    }
    p.circle_filled(point(-49., 102.), 3. * k, G1);
    p.line_segment([point(-9., 43.), point(9., 43.)], Stroke::new(2., EDGE));
}
