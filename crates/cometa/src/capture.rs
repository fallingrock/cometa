//! Presentación de la capturadora HDMI v2: placa de fase sobre el vídeo y
//! textos de estado para Ajustes. No toca el motor de captura ni el vuelo.
use crate::app::CometaApp;
use crate::i18n::t;
use crate::theme::*;
use cometa_core::drivers::capture::{CapturePhase, CaptureSource};
use egui::{CornerRadius, Pos2, Rect, Stroke, Ui, Vec2};

pub fn phase_title(phase: CapturePhase) -> String {
    match phase {
        CapturePhase::Closed => t("Capturadora cerrada").to_owned(),
        CapturePhase::Opening => t("Abriendo capturadora…").to_owned(),
        CapturePhase::Waiting => t("Esperando señal…").to_owned(),
        CapturePhase::Live => t("Capturadora en vivo").to_owned(),
        CapturePhase::Gap => t("Señal interrumpida").to_owned(),
        CapturePhase::Lost => t("Capturadora perdida").to_owned(),
        CapturePhase::NeedsChoice => t("Vuelve a elegir la capturadora").to_owned(),
    }
}

pub fn phase_color(phase: CapturePhase) -> egui::Color32 {
    match phase {
        CapturePhase::Closed => DIM,
        CapturePhase::Opening | CapturePhase::Waiting => ICE,
        CapturePhase::Live => GRN,
        CapturePhase::Gap | CapturePhase::Lost | CapturePhase::NeedsChoice => AMB,
    }
}

/// Texto de estado para Ajustes: fase, formato negociado y espacio libre.
pub fn status_detail(src: &CaptureSource, video_live: bool, fps: f32) -> (String, bool) {
    let phase = src.phase();
    let err = src.last_error();
    let mut parts = vec![phase_title(phase)];
    if phase == CapturePhase::Live && video_live {
        parts = vec![format!("{} · {:.0} fps", t("Capturadora en vivo"), fps)];
    } else if !err.is_empty() && matches!(phase, CapturePhase::Lost | CapturePhase::NeedsChoice) {
        parts.push(format!("· {}", crate::i18n::text(&err)));
    }
    let (count, last_ms, age) = src.gap_stats();
    if count > 0 {
        parts.push(format!("· {} {count} · {last_ms} ms", t("Cortes HDMI")));
    }
    if phase.needs_attention() {
        if let Some(age) = age {
            parts.push(format!("· {:.1} s", age.as_secs_f32()));
        }
    }
    (parts.join(" "), phase == CapturePhase::Live && video_live)
}

pub fn low_space_warning() -> bool {
    crate::record::low_space(&cometa_core::cred::flights_dir())
}

pub fn low_space_text() -> &'static str {
    t("Espacio libre bajo: menos de 1,9 GB")
}

/// Placa en el rectángulo de vídeo, visible también con ELRS y con el menú
/// cerrado. Se pinta sobre el vídeo o sobre el fondo negro si aún no hay señal.
pub fn paint_overlay(app: &CometaApp, ui: &Ui, rect: Rect) {
    if app.demo.is_some() || app.menu_open || app.map_studio.open || app.confirm.is_some() {
        return;
    }
    let Some(src) = &app.capture else {
        return;
    };
    let phase = src.phase();
    if phase == CapturePhase::Closed {
        return;
    }
    let title = if phase == CapturePhase::Live {
        let mode = src.negotiated();
        if mode.is_empty() {
            t("Capturadora en vivo").to_owned()
        } else {
            format!("HDMI · {mode}")
        }
    } else {
        phase_title(phase)
    };
    let title = if phase.needs_attention() {
        let (_, _, age) = src.gap_stats();
        let elapsed = age.map_or_else(String::new, |dt| format!(" · {:.1} s", dt.as_secs_f32()));
        format!("HDMI · {title}{elapsed}")
    } else {
        title
    };
    let title: String = title.chars().take(72).collect();
    let painter = ui.painter_at(rect);
    let font = mono(FONT_SMALL);
    let galley = painter.layout_no_wrap(title, font, HUD_TXT);
    let pad = Vec2::new(8., 4.);
    let size = galley.size() + pad * 2.;
    let min = Pos2::new(
        rect.left() + 12.,
        (rect.bottom() - size.y - 12.).max(rect.top() + 12.),
    );
    let plate = Rect::from_min_size(min, size);
    painter.rect_filled(plate, CornerRadius::same(RADIUS_SM), HUD_PANEL);
    painter.galley(plate.min + pad, galley, HUD_TXT);
    painter.line_segment(
        [
            Pos2::new(plate.left(), plate.bottom()),
            Pos2::new(plate.right(), plate.bottom()),
        ],
        Stroke::new(2., phase_color(phase)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_phase_has_a_distinct_title_and_color() {
        let phases = [
            CapturePhase::Closed,
            CapturePhase::Opening,
            CapturePhase::Waiting,
            CapturePhase::Live,
            CapturePhase::Gap,
            CapturePhase::Lost,
            CapturePhase::NeedsChoice,
        ];
        let titles: std::collections::HashSet<_> = phases.iter().map(|&p| phase_title(p)).collect();
        assert_eq!(titles.len(), phases.len());
        assert_eq!(phase_color(CapturePhase::Live), GRN);
        assert_eq!(phase_color(CapturePhase::Gap), AMB);
        assert_ne!(phase_color(CapturePhase::Closed), GRN);
    }
}
