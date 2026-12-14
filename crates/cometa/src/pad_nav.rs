//! Navegación con mando (Legion Go / XInput) en menús y en el Estudio de Mapas,
//! más leyenda contextual inferior con los botones activos.

use crate::i18n::t;
use crate::map_studio::StudioMode;
use crate::theme::*;
use cometa_core::sticks::{
    GamepadReading, XINPUT_B, XINPUT_LEFT_SHOULDER, XINPUT_RIGHT_SHOULDER, XINPUT_Y,
};
use egui::{Align2, CornerRadius, Pos2, Rect, Stroke, Ui, Vec2};

const STICK_DEADZONE: f64 = 0.22;

/// Acción discreta o continua traducida desde el mando para el Estudio de Mapas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StudioPadInput {
    pub prev_mode: bool,
    pub next_mode: bool,
    pub close: bool,
    pub toggle_dock: bool,
    pub pan_x: f64,
    pub pan_y: f64,
    pub zoom_delta: f64,
}

/// Decodifica flancos de botones y sticks con zona muerta para el Estudio de Mapas.
pub fn decode_studio_pad(reading: &GamepadReading, prev_buttons: u16) -> StudioPadInput {
    let edges = reading.buttons & !prev_buttons;
    let dz = |v: f64| {
        if v.abs() < STICK_DEADZONE {
            0.0
        } else {
            v
        }
    };
    StudioPadInput {
        prev_mode: (edges & XINPUT_LEFT_SHOULDER) != 0,
        next_mode: (edges & XINPUT_RIGHT_SHOULDER) != 0,
        close: (edges & XINPUT_B) != 0,
        toggle_dock: (edges & XINPUT_Y) != 0,
        pan_x: dz(reading.lx),
        pan_y: dz(reading.ly),
        zoom_delta: dz(reading.ry),
    }
}

/// Cicla el modo del Estudio de Mapas hacia atrás (`-1`) o adelante (`+1`).
pub fn cycle_studio_mode(current: StudioMode, step: isize) -> StudioMode {
    let all = StudioMode::ALL;
    let idx = all.iter().position(|&m| m == current).unwrap_or(0) as isize;
    let next = (idx + step).rem_euclid(all.len() as isize) as usize;
    all[next]
}

/// Dibuja una leyenda contextual compacta en la esquina superior derecha del lienzo
/// (libre de la barra superior izquierda, la pila de zoom inferior derecha y la píldora de capas).
pub fn draw_legend(ui: &Ui, bounds: Rect, hints: &[(&str, &str)]) {
    if hints.is_empty() || bounds.width() < 680.0 {
        return;
    }
    let text = hints
        .iter()
        .map(|(btn, label)| format!("[{btn}] {}", t(label)))
        .collect::<Vec<_>>()
        .join("   ");
    let painter = ui.painter_at(bounds);
    let galley = painter.layout_no_wrap(text, mono(FONT_LABEL), HUD_TXT);
    let pad = Vec2::new(SPACE_3, SPACE_1);
    let size = galley.size() + pad * 2.0;
    if size.x + 480.0 > bounds.width() {
        return;
    }
    let rect = Rect::from_min_size(
        Pos2::new(bounds.max.x - size.x - SPACE_3, bounds.min.y + SPACE_3),
        size,
    );
    painter.rect(
        rect,
        CornerRadius::same(RADIUS),
        HUD_PANEL,
        Stroke::new(1.0, EDGE),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        galley.text(),
        mono(FONT_LABEL),
        HUD_TXT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_pad_edges_and_deadzone() {
        let r = GamepadReading {
            lx: 0.1,
            ly: -0.6,
            rx: 0.0,
            ry: 0.5,
            lt: 0.0,
            rt: 0.0,
            buttons: XINPUT_RIGHT_SHOULDER | XINPUT_Y,
            packet: 1,
            slot: Some(0),
        };
        let out = decode_studio_pad(&r, XINPUT_Y);
        assert!(out.next_mode);
        assert!(!out.toggle_dock, "botón mantenido no dispara flanco");
        assert_eq!(out.pan_x, 0.0, "dentro de zona muerta");
        assert!((out.pan_y - (-0.6)).abs() < 1e-6);
        assert!((out.zoom_delta - 0.5).abs() < 1e-6);
    }

    #[test]
    fn cycle_studio_mode_wraps_both_ways() {
        assert_eq!(
            cycle_studio_mode(StudioMode::Explore, -1),
            StudioMode::Forest
        );
        assert_eq!(
            cycle_studio_mode(StudioMode::Forest, 1),
            StudioMode::Explore
        );
    }
}
