//! Demostración local. El vídeo se distribuye con el ejecutable y solo se
//! materializa al abrir la demo. Las guías nunca entran en DetectionService.

pub const SCENES: [&str; 3] = ["Bosque", "Fauna", "Incendio"];
const VIDEO: &[u8] = include_bytes!("../assets/demo/field.mp4");
const CHAPTER_MS: u64 = 10_000;

pub fn file() -> std::io::Result<String> {
    unpack(&cometa_core::cred::config_dir().join("demo"))
}

fn unpack(dir: &std::path::Path) -> std::io::Result<String> {
    let hash = cometa_core::update::sha256_hex(VIDEO);
    let path = dir.join(format!("field-{}.mp4", &hash[..12]));
    let whole = || cometa_core::detect::manifest::sha256_file(&path).as_ref() == Some(&hash);
    if !whole() {
        // Each caller writes its own temporary file, and another one may get there first.
        if let Err(e) = cometa_core::cred::atomic_write(&path, VIDEO) {
            if !whole() {
                return Err(e);
            }
        }
    }
    Ok(path.to_string_lossy().into_owned())
}

pub(crate) fn chapter(seconds: f64) -> usize {
    ((seconds.max(0.0) * 1000.0) as u64 / CHAPTER_MS).min(2) as usize
}

/// Marcadores didácticos sincronizados con los cuatro planos del vídeo.
/// Las coordenadas están normalizadas respecto al fotograma, no a la ventana.
pub(crate) fn annotation(seconds: f64) -> (&'static str, [f32; 4]) {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_clip_can_be_unpacked_from_two_places_at_once() {
        let home = tempfile::tempdir().unwrap();
        for _ in 0..20 {
            let all: Vec<_> = std::thread::scope(|scope| {
                let jobs: Vec<_> = (0..4)
                    .map(|_| scope.spawn(|| unpack(home.path())))
                    .collect();
                jobs.into_iter().map(|job| job.join().unwrap()).collect()
            });
            assert!(all.iter().all(Result::is_ok), "{all:?}");
            std::fs::remove_file(all[0].as_ref().unwrap()).unwrap();
        }
    }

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
        for (id, sec) in [("forest-fire", 21), ("forest-crowns", 3), ("tree-photo", 6)] {
            let d = cat.by_id(id).expect("catalogue");
            assert!(d.is_available(), "{id} · {}", d.available.reason());
            let f = frame_at(sec);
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
        crate::models::verify_video_trial(d);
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
