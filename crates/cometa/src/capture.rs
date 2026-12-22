//! Presentación de la capturadora HDMI v2: placa de fase sobre el vídeo y
//! textos de estado para Ajustes. No toca el motor de captura ni el vuelo.
use crate::i18n::{fill, t, text};
use cometa_core::drivers::capture::{CapturePhase, CaptureSource};

pub fn phase_title(phase: CapturePhase) -> String {
    match phase {
        CapturePhase::Closed => t("Capturadora cerrada").to_owned(),
        CapturePhase::Opening => t("Abriendo la capturadora").to_owned(),
        CapturePhase::Waiting => t("Esperando la señal").to_owned(),
        CapturePhase::Live => t("Capturadora en marcha").to_owned(),
        CapturePhase::Gap => t("Señal interrumpida").to_owned(),
        CapturePhase::Lost => t("Capturadora perdida").to_owned(),
        CapturePhase::NeedsChoice => t("Vuelve a elegir la capturadora").to_owned(),
    }
}

/// One line about the grabber, and whether its picture is on screen.
pub fn status_detail(src: &CaptureSource, video_live: bool, fps: f32) -> (String, bool) {
    let phase = src.phase();
    let live = phase == CapturePhase::Live && video_live;
    let error = src.last_error();
    let mut parts = vec![phase_title(phase)];
    if live {
        parts.push(format!("{fps:.0} fps"));
    } else if !error.is_empty() && matches!(phase, CapturePhase::Lost | CapturePhase::NeedsChoice) {
        parts.push(text(&error));
    }
    let (cuts, last_ms, age) = src.gap_stats();
    if cuts > 0 {
        parts.push(fill("Cortes: ~ (el último, de ~ ms)", &[&cuts, &last_ms]));
    }
    if let Some(age) = age.filter(|_| phase.needs_attention()) {
        parts.push(fill("Sin imagen desde hace ~ s", &[&age.as_secs()]));
    }
    (parts.join(" · "), live)
}

pub fn low_space_warning() -> bool {
    crate::record::low_space(&cometa_core::cred::flights_dir())
}

pub fn low_space_text() -> &'static str {
    t("Queda poco espacio en el disco: menos de 1,9 GB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_phase_has_a_distinct_title() {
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
    }
}
