//! Presentación de la capturadora HDMI v2: placa de fase sobre el vídeo y
//! textos de estado para Ajustes. No toca el motor de captura ni el vuelo.
use crate::i18n::t;
use cometa_core::drivers::capture::{CapturePhase, CaptureSource};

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
