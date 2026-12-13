//! Demostración local. El vídeo se distribuye con el ejecutable y solo se
//! materializa al abrir la demo. Las guías nunca entran en DetectionService.
use crate::app::CometaApp;
use crate::theme::*;
use crate::widgets::{self, Kind};
use egui::{Align2, Pos2, Rect, Stroke, Ui, UiBuilder, Vec2};

pub const SCENES: [&str; 3] = ["Bosque", "Fauna", "Incendio"];
const VIDEO: &[u8] = include_bytes!("../assets/demo/field.mp4");
const CHAPTER_MS: u64 = 10_000;

pub fn file() -> std::io::Result<String> {
    let dir = cometa_core::cred::config_dir().join("demo");
    std::fs::create_dir_all(&dir)?;
    let hash = cometa_core::update::sha256_hex(VIDEO);
    let path = dir.join(format!("field-{}.mp4", &hash[..12]));
    if cometa_core::detect::manifest::sha256_file(&path).as_ref() != Some(&hash) {
        let tmp = path.with_extension(format!("{}.part", std::process::id()));
        std::fs::write(&tmp, VIDEO)?;
        std::fs::rename(tmp, &path)?;
    }
    Ok(path.to_string_lossy().into_owned())
}

fn chapter(seconds: f64) -> usize {
    ((seconds.max(0.0) * 1000.0) as u64 / CHAPTER_MS).min(2) as usize
}

/// Marcadores didácticos sincronizados con los cuatro planos del vídeo.
/// Las coordenadas están normalizadas respecto al fotograma, no a la ventana.
fn annotation(seconds: f64) -> (&'static str, [f32; 4]) {
    match chapter(seconds) {
        0 => ("Copas", [0.24, 0.30, 0.61, 0.66]),
        1 => {
            let t = ((seconds as f32 - 12.0) / 3.2).clamp(0.0, 1.0);
            ("Bisonte", [0.02 + t * 0.21, 0.04, 0.77 - t * 0.09, 0.93])
        }
        _ if seconds < 24.0 => ("Humo", [0.07, 0.12, 0.52, 0.59]),
        _ => ("Fuego", [0.49, 0.52, 0.76, 0.75]),
    }
}
pub fn guide(ui: &Ui, video: Rect, clip: Rect, seconds: f64) {
    let p = ui.painter_at(clip);
    let (label, [x1, y1, x2, y2]) = annotation(seconds);
    let point = |x, y| video.min + Vec2::new(video.width() * x, video.height() * y);
    let bounds = Rect::from_min_max(point(x1, y1), point(x2, y2));
    let color = if chapter(seconds) == 2 { AMB } else { HUD_MINT };
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            let pt = bounds.center() + bounds.size() * 0.5 * Vec2::new(x, y);
            for (width, fg) in [(4.0, INK), (2.0, color)] {
                p.line_segment([pt, pt - Vec2::new(x * 17.0, 0.0)], Stroke::new(width, fg));
                p.line_segment([pt, pt - Vec2::new(0.0, y * 17.0)], Stroke::new(width, fg));
            }
        }
    }
    let pos = Pos2::new(
        bounds.left().max(clip.left() + 6.0) + 8.0,
        (bounds.top() + 8.0).max(clip.top() + 82.0),
    );
    let text = p.layout_no_wrap(
        format!("{} · {}", crate::i18n::t("GUÍA"), crate::i18n::t(label)),
        mono_bold(FONT_SMALL),
        color,
    );
    let panel = Rect::from_min_size(pos, text.size() + Vec2::new(16.0, 10.0));
    p.rect_filled(panel, RADIUS, HUD_PANEL);
    p.galley(pos + Vec2::new(8.0, 5.0), text, color);
}

/// With the simulator's camera the bar says how to fly, until the drone is flying.
fn sim_hint(app: &CometaApp, ui: &Ui, area: Rect) {
    let Some(demo) = app.demo.as_ref().filter(|d| d.fpv.is_some()) else {
        return;
    };
    let airborne = demo.sim.airborne();
    if demo.sim.engaged() && airborne {
        return;
    }
    let text = match (app.pad_reading.is_some(), airborne) {
        (true, true) => "SIMULADOR · Mueve los sticks para volar · B aterriza",
        (true, false) => "SIMULADOR · Y despega",
        (false, true) => "SIMULADOR · WASD y flechas para volar · L aterriza",
        (false, false) => "SIMULADOR · T despega",
    };
    let p = ui.painter_at(area);
    let galley = p.layout_no_wrap(crate::i18n::text(text), mono_bold(FONT_SMALL), TXT);
    let panel = Rect::from_center_size(area.center(), galley.size() + Vec2::new(20.0, 12.0));
    p.rect_filled(panel, RADIUS, HUD_PANEL);
    p.galley(panel.min + Vec2::new(10.0, 6.0), galley, TXT);
}

/// La reproducción y el salto de capítulo funcionan sin abrir el menú.
pub fn transport(app: &mut CometaApp, ui: &mut Ui, area: Rect) {
    let Some(demo) = app.demo.as_ref() else {
        return;
    };
    let Some(video) = demo.video.as_ref() else {
        sim_hint(app, ui, area);
        return;
    };
    if video.fallback() {
        ui.painter_at(area).text(
            area.center(),
            Align2::CENTER_CENTER,
            crate::i18n::t("DEMO · Sin vídeo"),
            head(FONT_CAPTION),
            AMB,
        );
        return;
    }
    let current = chapter(video.seconds());
    let builtin = demo.builtin;
    let active = if builtin { current } else { 0 };
    let width = if builtin {
        (area.width() - 280.0).clamp(280.0, 440.0)
    } else {
        110.0
    };
    let band = Rect::from_center_size(area.center(), Vec2::new(width, CONTROL_H));
    ui.scope_builder(UiBuilder::new().max_rect(band), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_1;
            let w = (width - 3.0 * SPACE_1) / 4.0;
            if widgets::touch(
                ui,
                Vec2::new(if builtin { w } else { width }, CONTROL_H),
                if video.paused() { "Seguir" } else { "Pausa" },
                "",
                Kind::Normal,
                FONT_SMALL,
                0.0,
                true,
            )
            .clicked()
            {
                video.pause(!video.paused());
            }
            if builtin {
                for (i, label) in SCENES.iter().enumerate() {
                    let before = ui.cursor().min;
                    if widgets::touch(
                        ui,
                        Vec2::new(w, CONTROL_H),
                        label,
                        "",
                        if i == active {
                            Kind::Selected
                        } else {
                            Kind::Normal
                        },
                        FONT_SMALL,
                        0.0,
                        true,
                    )
                    .clicked()
                    {
                        video.seek(i as u64 * CHAPTER_MS);
                    }
                    if i == active {
                        let ratio = (video.seconds() as f32 / 10.0 - i as f32).clamp(0.0, 1.0);
                        ui.painter().hline(
                            before.x..=before.x + w * ratio,
                            before.y + CONTROL_H - 2.0,
                            Stroke::new(2.0, AMB),
                        );
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scenes_follow_sample_timestamps() {
        assert_eq!(chapter(9.999), 0);
        assert_eq!(chapter(10.0), 1);
        assert_eq!(annotation(20.0).0, "Humo");
        assert_eq!(annotation(24.0).0, "Fuego");
        for t in 0..720 {
            let (_, [x, y, a, b]) = annotation(t as f64 / 24.0);
            assert!(0.0 <= x && x < a && a <= 1.0 && 0.0 <= y && y < b && b <= 1.0);
        }
    }

    fn frame_at(second: u64) -> cometa_core::video::RgbFrame {
        use cometa_core::video::{NullDecoder, VideoWorker};
        use std::{
            sync::Arc,
            time::{Duration, Instant},
        };
        let worker = Arc::new(VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 4));
        let mut v = cometa_core::demo_video::DemoVideo::start(file().unwrap(), worker.clone());
        v.seek(second * 1000);
        let limit = Instant::now() + Duration::from_secs(8);
        while v.seconds() < second as f64 || worker.frame_slot.lock().unwrap().is_none() {
            assert!(
                !v.fallback() && Instant::now() < limit,
                "no se decodificó el capítulo"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        v.pause(true);
        std::thread::sleep(Duration::from_millis(30));
        let t = v.seconds();
        assert!(t >= second as f64 && t < second as f64 + 1.0);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(v.seconds(), t);
        let frame = worker.frame_slot.lock().unwrap().take().unwrap();
        v.stop();
        assert_eq!(
            (frame.width, frame.height, frame.rgb.len()),
            (960, 540, 960 * 540 * 3)
        );
        frame
    }
    #[test]
    #[ignore = "requires verified 0.8 forest models and ONNX Runtime"]
    fn real_forest_models_on_local_media() {
        use cometa_core::detect::{library, Catalog};
        let cat = Catalog::load();
        for (id, sec) in [
            ("forest-fire", 21),
            ("forest-crowns", 3),
            ("tree-photo", 6),
            ("leaf-photo", 6),
        ] {
            let d = cat.by_id(id).expect("catalogue");
            assert!(d.is_available(), "{id} · {}", d.available.reason());
            let mut f = frame_at(sec);
            let custom = id == "leaf-photo" && std::env::var_os("COMETA_LEAF_TEST").is_some();
            if custom {
                let image = image::open(std::env::var_os("COMETA_LEAF_TEST").unwrap())
                    .unwrap()
                    .into_rgb8();
                f = cometa_core::video::RgbFrame {
                    width: image.width(),
                    height: image.height(),
                    rgb: image.into_raw(),
                };
            }
            let m = library::measure(d, &f).unwrap();
            println!(
                "{id} {} {:.1}ms · {} boxes · {:?}",
                m.provider,
                m.ms,
                m.boxes.len(),
                m.predictions.first()
            );
            match id {
                "forest-fire" => assert!(m.boxes.iter().any(|b| b[5] == 0. && b[4] > 0.5)),
                "forest-crowns" => {
                    assert!(!m.boxes.is_empty());
                    assert_eq!(m.greenness.len(), m.boxes.len());
                }
                _ => assert_eq!(m.predictions.len(), 3),
            }
        }
    }
    #[test]
    fn embedded_clip_decodes_and_pauses_in_every_scene() {
        // `file()` copia el clip a la carpeta de datos: la de prueba, no la real.
        crate::app::isolated_home();
        for second in [1, 12, 21, 26] {
            frame_at(second);
        }
    }
    #[test]
    #[ignore = "requiere el ONNX RGB verificado y ONNX Runtime"]
    fn rgb_model_on_bison_clip() {
        use cometa_core::detect::{library::RGB, Catalog, DetectMode, Detector, SafeDetector};
        let catalog = Catalog::load();
        let d = catalog
            .by_id(RGB)
            .filter(|m| m.is_available())
            .expect("modelo RGB verificado");
        let mut names = vec![];
        let detector = SafeDetector::configured(
            &d.spec,
            d.path.clone(),
            DetectMode::Surveillance,
            &mut names,
        );
        assert!(detector.load(), "{}", detector.reason());
        for t in [12, 16, 18, 10, 14] {
            let frame = frame_at(t);
            let detections = detector
                .detect(&frame.rgb, frame.width, frame.height, 0.25)
                .unwrap();
            for row in detections {
                if names[row[5] as usize] == "animal" {
                    println!("{} · animal · t={t}s · {:.3}", detector.provider(), row[4]);
                    return;
                }
            }
        }
        panic!("sin detección de animal en el clip de bisontes");
    }
}
