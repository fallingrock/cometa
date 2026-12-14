//! Write a local, opt-in extract. Never serialize a Mission or ReplaySample:
//! they carry paths, timestamps and positions even when not shown on screen.
use super::{review::Review, subtitles, Mission};
use crate::{
    i18n::t,
    theme::*,
    widgets::{self, Kind},
};
use egui::Ui;
use serde::Serialize;
use std::{sync::Arc, thread::JoinHandle, time::Duration};

const FAILED: &str = "No se pudo guardar el informe";

#[derive(Serialize)]
struct Extract<'a> {
    format: &'static str,
    review: &'a Review,
    #[serde(skip_serializing_if = "Option::is_none")]
    readings: Option<Vec<Reading>>,
}

#[derive(Serialize)]
struct Reading {
    elapsed_s: f64,
    altitude_m: Option<f64>,
    speed_m_s: Option<f64>,
    battery_pct: Option<f64>,
}

fn json(m: &Mission, review: &Review, details: bool) -> Result<String, &'static str> {
    // At most one actual reading per second. Never synthesize rows across gaps.
    let readings = if details {
        let mut rows = Vec::new();
        let mut next = 0.;
        for s in &m.samples {
            let elapsed_s = s.time - m.first();
            if elapsed_s < next {
                continue;
            }
            if rows.len() >= 100_000 {
                return Err("La sesión es demasiado larga para exportar las lecturas.");
            }
            rows.push(Reading {
                elapsed_s,
                altitude_m: s.altitude,
                speed_m_s: s.speed,
                battery_pct: s.battery,
            });
            next = elapsed_s.floor() + 1.;
        }
        Some(rows)
    } else {
        None
    };
    serde_json::to_string_pretty(&Extract {
        format: "cometa.review.v1",
        review,
        readings,
    })
    .map_err(|_| FAILED)
}

enum Export {
    Summary { details: bool },
    Subtitles { index: usize, hud: bool },
}

type ResultText = Result<(), &'static str>;

#[derive(Default)]
pub(super) struct Share {
    include_readings: bool,
    job: Option<JoinHandle<ResultText>>,
    result: Option<ResultText>,
}

impl Share {
    pub fn reset(&mut self) {
        self.include_readings = false;
        self.result = None;
    }

    pub fn finish(&mut self) {
        if let Some(job) = self.job.take() {
            self.result = Some(job.join().unwrap_or(Err(FAILED)));
        }
    }

    fn save(&mut self, what: Export, m: Arc<Mission>, review: Arc<Review>) {
        let (ext, file) = match what {
            Export::Summary { .. } => ("json", "cometa-review.json".to_owned()),
            Export::Subtitles { index, hud } => (
                "srt",
                format!(
                    "cometa-{:02}-{}.srt",
                    index + 1,
                    if hud { "hud" } else { "clean" }
                ),
            ),
        };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(file)
            .add_filter(ext, &[ext])
            .save_file()
        else {
            return;
        };
        self.write(what, m, review, path, ext);
    }

    fn write(
        &mut self,
        what: Export,
        m: Arc<Mission>,
        review: Arc<Review>,
        path: std::path::PathBuf,
        ext: &str,
    ) {
        self.result = None;
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(ext))
        {
            self.result = Some(Err("La extensión del archivo no coincide."));
            return;
        }
        let job = std::thread::Builder::new()
            .name("cometa-review-export".into())
            .spawn(move || {
                let content = match what {
                    Export::Summary { details } => json(&m, &review, details)?,
                    Export::Subtitles { index, hud } => subtitles::srt(&m, index, hud)?,
                };
                cometa_core::cred::atomic_write_text(&path, &content).map_err(|_| FAILED)
            });
        match job {
            Ok(j) => self.job = Some(j),
            Err(_) => self.result = Some(Err(FAILED)),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        m: &Arc<Mission>,
        review: &Arc<Review>,
        track: Option<(usize, bool)>,
    ) {
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            self.finish();
        }
        if self.job.is_some() {
            ui.label(t("Exportando…"));
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        ui.colored_label(
            MUT,
            t("Solo en este equipo. Sin ubicación, fecha, nombres ni imágenes."),
        );
        ui.label(t(
            "JSON · Tiempos relativos, incidencias y resumen del enlace",
        ));
        ui.checkbox(
            &mut self.include_readings,
            t("Incluir altitud, velocidad y batería en el JSON"),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if widgets::pill_button(ui, "Guardar JSON", Kind::Normal, true).clicked() {
                self.save(
                    Export::Summary {
                        details: self.include_readings,
                    },
                    m.clone(),
                    review.clone(),
                );
            }
            if let Some((index, hud)) = track {
                let name = if hud { "HUD" } else { t("Limpia") };
                if widgets::pill_button(
                    ui,
                    &format!("{} · MP4 {:02} · {name}", t("Subtítulos SRT"), index + 1),
                    Kind::Normal,
                    true,
                )
                .clicked()
                {
                    self.save(Export::Subtitles { index, hud }, m.clone(), review.clone());
                }
            } else {
                ui.colored_label(
                    MUT,
                    t("Selecciona un instante con vídeo para guardar subtítulos."),
                );
            }
        });
        if let Some(res) = self.result {
            match res {
                Ok(()) => ui.colored_label(GRN, t("Guardado")),
                Err(reason) => ui.colored_label(AMB, t(reason)),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::Sample;
    #[test]
    fn export_preserves_unrelated_files_and_finishes_before_exit() {
        let dir = tempfile::tempdir().unwrap();
        let m = Arc::new(Mission::default());
        let review = Arc::new(Review::new(&m));
        let mut panel = Share::default();
        let summary = || Export::Summary { details: false };
        let csv = dir.path().join("input.csv");
        std::fs::write(&csv, "original").unwrap();
        panel.write(summary(), m.clone(), review.clone(), csv.clone(), "json");
        assert!(panel.result.unwrap().is_err());
        assert_eq!(std::fs::read_to_string(csv).unwrap(), "original");
        let path = dir.path().join("review.json");
        panel.write(summary(), m, review, path.clone(), "json");
        panel.finish();
        assert_eq!(panel.result, Some(Ok(())));
        let result: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(result["format"], "cometa.review.v1");
    }

    #[test]
    #[ignore = "requires scripts/replay-fixture.py via COMETA_REPLAY"]
    fn export_fixture() {
        let input = std::path::PathBuf::from(std::env::var_os("COMETA_REPLAY").unwrap());
        let mut m = Mission::csv(&input).unwrap();
        m.attach(input.parent().unwrap());
        let r = Arc::new(Review::new(&m));
        assert_eq!(r.events.len(), 1);
        assert_eq!(r.events[0].inspect(), 12.5);
        assert_eq!(r.peak_age_ms, Some(55.));
        let m = Arc::new(m);
        let dir = tempfile::tempdir().unwrap();
        let out = std::env::var_os("COMETA_REVIEW_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| dir.path().join("review"));
        std::fs::create_dir(&out).unwrap();
        let mut panel = Share::default();
        for (export, name, ext) in [
            (Export::Summary { details: false }, "review", "json"),
            (Export::Summary { details: true }, "readings", "json"),
            (
                Export::Subtitles {
                    index: 0,
                    hud: false,
                },
                "clean-01",
                "srt",
            ),
            (
                Export::Subtitles {
                    index: 1,
                    hud: true,
                },
                "hud-02",
                "srt",
            ),
        ] {
            let path = out.join(format!("{name}.{ext}"));
            panel.write(export, m.clone(), r.clone(), path.clone(), ext);
            panel.finish();
            assert_eq!(panel.result, Some(Ok(())));
            let s = std::fs::read_to_string(path).unwrap();
            assert!(!s.contains("17917945") && !s.contains("test flight") && !s.contains("gps"));
            if ext == "srt" {
                assert!(s.contains("00:00:00,000 -->"));
                assert!(s.contains(" --> 00:00:10,000"));
            } else {
                let v: serde_json::Value = serde_json::from_str(&s).unwrap();
                assert_eq!(v["review"]["events"][0]["kind"], "no_video");
                assert_eq!(v.get("readings").is_some(), name == "readings");
            }
        }
    }

    #[test]
    fn both_modes_omit_identity_absolute_times_locations_and_paths() {
        let mut m = Mission {
            id: "sensitive".into(),
            source: "sensitive".into(),
            csv_path: Some("sensitive.csv".into()),
            ..Default::default()
        };
        for time in [0., 0.4, 1., 19.] {
            m.samples.push(Sample {
                time: 1791794520. + time,
                gps: Some([41.12345, 2.56789]),
                altitude: Some(97.25),
                speed: Some(3.),
                battery: Some(99.),
                ..Default::default()
            });
        }
        let r = Review::new(&m);
        for details in [false, true] {
            let text = json(&m, &r, details).unwrap();
            for private in [
                "sensitive",
                "17917945",
                "41.12345",
                "2.56789",
                "gps",
                "csv",
                "path",
                "yaw",
                "sats",
            ] {
                assert!(!text.contains(private), "{private}");
            }
            assert_eq!(text.contains("97.25"), details);
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            if details {
                assert_eq!(v["readings"].as_array().unwrap().len(), 3);
                assert_eq!(v["readings"][2]["elapsed_s"], 19.);
            } else {
                assert!(v.get("readings").is_none());
            }
        }
        let mut panel = Share {
            include_readings: true,
            ..Default::default()
        };
        panel.reset();
        assert!(!panel.include_readings);
    }
}
