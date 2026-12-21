//! Local library and opt-in publisher downloads.
use super::{manifest, DetectMode, ModelSpec};
use std::io::{Read, Write};
use std::path::Path;
mod weights;
pub use weights::*;

pub const RGB: &str = "yolo26n-coco";

pub fn rgb_spec() -> ModelSpec {
    manifest::builtin_manifest()
        .models
        .into_iter()
        .find(|m| m.id == RGB)
        .expect("modelo RGB del catálogo")
}

pub fn class_map(
    spec: &ModelSpec,
    mode: DetectMode,
    classes: &mut Vec<String>,
) -> Vec<Option<usize>> {
    // YOLO end-to-end and Hugging Face (DETR-style) exports share the COCO order.
    let coco = spec.output_format.ends_with("coco80");
    (0..if coco { 80 } else { spec.classes.len() })
        .map(|id| {
            let raw = if coco {
                match id {
                    0 => "persona",
                    1..=8 => "vehiculo",
                    14..=23 => "animal",
                    _ => return None,
                }
            } else {
                spec.classes[id].as_str()
            };
            let name = match raw {
                "person" => "persona",
                "vehicle" => "vehiculo",
                "fire" => "fuego",
                "smoke" => "humo",
                other => other,
            };
            if !mode.shows(name) {
                return None;
            }
            Some(
                classes
                    .iter()
                    .position(|v| v.eq_ignore_ascii_case(name))
                    .unwrap_or_else(|| {
                        classes.push(name.to_owned());
                        classes.len() - 1
                    }),
            )
        })
        .collect()
}

fn install(dir: &Path, spec: &ModelSpec, mut input: impl Read) -> Result<(), String> {
    if !manifest::valid_file_name(&spec.file) || spec.sha256.is_none() {
        return Err("Se necesita un modelo con SHA-256".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(&spec.file);
    if path.try_exists().map_err(|e| e.to_string())? {
        return if manifest::verify(&path, spec).is_available() {
            Ok(())
        } else {
            Err("Ya existe otro archivo. Revisa la carpeta de modelos.".into())
        };
    }
    let tmp = path.with_extension(format!("{}.part", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let limit = spec.size_bytes.unwrap_or(2 * 1024 * 1024 * 1024);
    let result = (|| {
        let copied = std::io::copy(&mut input.by_ref().take(limit + 1), &mut file)
            .map_err(|e| e.to_string())?;
        if copied > limit {
            return Err("El modelo supera el tamaño declarado".into());
        }
        file.flush().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        let status = manifest::verify(&tmp, spec);
        if !status.is_available() {
            return Err(status.reason());
        }
        // Operación atómica sin sustituir el archivo de otro proceso.
        std::fs::hard_link(&tmp, &path).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_file(tmp);
    result
}

fn import_catalog() -> &'static [ModelSpec] {
    static IMPORTS: std::sync::OnceLock<Vec<ModelSpec>> = std::sync::OnceLock::new();
    IMPORTS.get_or_init(|| {
        manifest::builtin_manifest()
            .models
            .into_iter()
            .chain(reference_specs())
            .filter(|s| s.sha256.is_some())
            .collect()
    })
}

/// A custom manifest must not advertise an import for a different file.
pub fn can_import(spec: &ModelSpec) -> bool {
    import_catalog()
        .iter()
        .any(|s| s.id == spec.id && s.file == spec.file && s.sha256 == spec.sha256)
}

pub fn import(path: &Path) -> Result<String, String> {
    import_for(path, None)
}

/// A model-specific import must match that card before publishing anything.
pub fn import_for(path: &Path, expected: Option<&str>) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|_| "No se pudo leer el modelo".to_string())?;
    if !meta.is_file() {
        return Err("No se pudo leer el modelo".into());
    }
    let size = meta.len();
    let catalog = import_catalog();
    if !catalog
        .iter()
        .any(|s| s.size_bytes.is_none_or(|want| want == size))
    {
        return Err("El tamaño no corresponde a ningún modelo del catálogo".into());
    }
    let hash = manifest::sha256_file(path).ok_or("No se pudo leer el modelo")?;
    let spec = catalog
        .iter()
        .find(|s| s.sha256.as_ref() == Some(&hash) && s.size_bytes.is_none_or(|w| w == size))
        .ok_or("El SHA-256 no corresponde a un modelo del catálogo")?;
    if expected.is_some_and(|id| id != spec.id) {
        return Err("El archivo corresponde a otro modelo.".into());
    }
    let source = std::fs::File::open(path).map_err(|e| e.to_string())?;
    install(&manifest::models_dir(), spec, source)?;
    select_import(&manifest::models_dir(), spec)?;
    Ok(spec.id.clone())
}

/// Inference test on a reference frame or a user-selected image. The test
/// reports actual warmed runs on this computer and never feeds the tracker.
pub struct Measurement {
    pub provider: String,
    pub ms: f64,
    pub p95_ms: f64,
    pub samples: usize,
    pub over_deadline: usize,
    pub predictions: Vec<(String, f64)>,
    pub boxes: Vec<[f64; 6]>,
    pub greenness: Vec<Option<f64>>,
}

pub fn measure(
    model: &super::Discovered,
    frame: &crate::video::RgbFrame,
) -> Result<Measurement, String> {
    measure_runs(model, frame, 3)
}

fn timing(times: &mut [std::time::Duration]) -> (f64, f64) {
    times.sort_unstable();
    let n = times.len();
    let ms = |i: usize| times[i].as_secs_f64() * 1000.;
    (
        (ms((n - 1) / 2) + ms(n / 2)) / 2.,
        ms((n * 95).div_ceil(100) - 1),
    )
}

#[test]
fn benchmark_uses_nearest_rank_p95_and_even_median() {
    let mut samples = (1..=30)
        .rev()
        .map(std::time::Duration::from_millis)
        .collect::<Vec<_>>();
    assert_eq!(timing(&mut samples), (15.5, 29.));
}

pub fn measure_runs(
    model: &super::Discovered,
    frame: &crate::video::RgbFrame,
    samples: usize,
) -> Result<Measurement, String> {
    measure_sequence(model, frame, samples, |_| Ok(None))
}

/// Decode outside the inference timer. Keep only the selected reference and
/// one extra frame in memory. The final inference always describes the preview.
pub fn measure_sequence(
    model: &super::Discovered,
    frame: &crate::video::RgbFrame,
    samples: usize,
    next: impl FnMut(usize) -> Result<Option<crate::video::RgbFrame>, String>,
) -> Result<Measurement, String> {
    measure_with_progress(model, frame, samples, next, |_| Ok(()))
}

/// Report completed samples outside the timed interval. The caller can stop
/// between inferences, including on the classifier and CPU fallback paths.
pub fn measure_with_progress(
    model: &super::Discovered,
    frame: &crate::video::RgbFrame,
    samples: usize,
    mut next: impl FnMut(usize) -> Result<Option<crate::video::RgbFrame>, String>,
    progress: impl Fn(usize) -> Result<(), String>,
) -> Result<Measurement, String> {
    if !(1..=100).contains(&samples) {
        return Err("Invalid sample count".into());
    }
    use super::{Detector, OnnxDetector, Task};
    progress(0)?;
    let spec = &model.spec;
    if !manifest::verify(&model.path, spec).is_available() {
        return Err("Revisa la integridad del modelo".into());
    }
    let mut detector = OnnxDetector::from_spec(spec, model.path.clone());
    if spec.task == Task::Classify {
        let env = super::ort_env()?;
        let x = photo_input(frame, spec.imgsz)?;
        let size = spec.imgsz as usize;
        let tensor = ort::value::Tensor::from_array(([1usize, 3, size, size], x))
            .map_err(|e| e.to_string())?;
        let run = |gpu| -> Result<Measurement, String> {
            let mut session = detector.open_session(&env, gpu)?;
            let mut times = Vec::new();
            let mut scores = Vec::new();
            for i in 0..=samples {
                progress(i.saturating_sub(1))?;
                let _guard = super::infer_lock()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let start = std::time::Instant::now();
                let outputs = session
                    .run(ort::inputs![tensor.view()])
                    .map_err(|e| e.to_string())?;
                if outputs.len() != 1 {
                    return Err("Salida ONNX incompatible".into());
                }
                let values = outputs[0]
                    .try_extract_array::<f32>()
                    .map_err(|e| e.to_string())?;
                if values.shape() != [1, spec.classes.len()] {
                    return Err("Clases incompatibles".into());
                }
                if i > 0 {
                    times.push(start.elapsed());
                }
                if i == samples {
                    scores = values.iter().map(|&v| f64::from(v)).collect();
                }
            }
            progress(samples)?;
            let (ms, p95_ms) = timing(&mut times);
            let temperature = if spec.output_format == "tree-logits" {
                0.7875
            } else {
                1.
            };
            Ok(Measurement {
                provider: if gpu { "DirectML" } else { "CPU" }.into(),
                ms,
                p95_ms,
                samples,
                over_deadline: times.iter().filter(|d| d.as_secs_f64() > 0.5).count(),
                predictions: rank(&scores, &spec.classes, temperature)?,
                boxes: vec![],
                greenness: vec![],
            })
        };
        if cfg!(windows) {
            if let Ok(data) = run(true) {
                return Ok(data);
            }
        }
        progress(0)?;
        return run(false);
    }
    progress(0)?;
    if !detector.load_for_benchmark() {
        return Err(detector.reason());
    }
    let mut times = Vec::new();
    let mut boxes = Vec::new();
    for i in 0..samples {
        progress(i)?;
        let sample = if i + 1 < samples { next(i)? } else { None };
        let frame = sample.as_ref().unwrap_or(frame);
        let start = std::time::Instant::now();
        boxes = detector.detect(&frame.rgb, frame.width, frame.height, spec.conf_threshold)?;
        times.push(start.elapsed());
    }
    progress(samples)?;
    let (ms, p95_ms) = timing(&mut times);
    let mut greenness = vec![];
    if spec.output_format == "deepforest" {
        use crate::forest::health::{crop_stats, excess_green};
        let (w, h) = (frame.width as usize, frame.height as usize);
        let green = excess_green(&frame.rgb, w, h);
        for b in &boxes {
            greenness.push(crop_stats(&green, w, h, (b[0], b[1], b[2], b[3])).mean);
        }
    }
    Ok(Measurement {
        provider: detector
            .provider()
            .replace("ExecutionProvider", "")
            .replace("Dml", "DirectML"),
        ms,
        p95_ms,
        samples,
        over_deadline: times.iter().filter(|d| d.as_secs_f64() > 0.5).count(),
        predictions: vec![],
        boxes,
        greenness,
    })
}

fn photo_input(frame: &crate::video::RgbFrame, size: u32) -> Result<Vec<f32>, String> {
    let (w, h) = (frame.width, frame.height);
    let side = w.min(h);
    if side == 0 || size == 0 || size > 2048 {
        return Err("Imagen no válida".into());
    }
    let rgb = image::ImageBuffer::<image::Rgb<u8>, &[u8]>::from_raw(w, h, &frame.rgb[..])
        .ok_or("Imagen no válida")?;
    let crop = image::imageops::crop_imm(&rgb, (w - side) / 2, (h - side) / 2, side, side);
    let resized =
        image::imageops::resize(&*crop, size, size, image::imageops::FilterType::CatmullRom);
    let n = (size * size) as usize;
    let mut data = vec![0f32; n * 3];
    for (i, pixel) in resized.pixels().enumerate() {
        for c in 0..3 {
            data[c * n + i] =
                (pixel[c] as f32 / 255. - [0.485, 0.456, 0.406][c]) / [0.229, 0.224, 0.225][c];
        }
    }
    Ok(data)
}
fn rank(scores: &[f64], names: &[String], temperature: f64) -> Result<Vec<(String, f64)>, String> {
    if scores.is_empty() || scores.len() != names.len() || !scores.iter().all(|x| x.is_finite()) {
        return Err("Logits no válidos".into());
    }
    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let weights: Vec<_> = scores
        .iter()
        .map(|v| ((v - max) / temperature).exp())
        .collect();
    let sum = weights.iter().sum::<f64>();
    let mut ranked: Vec<_> = names
        .iter()
        .zip(weights)
        .map(|(name, v)| (name.replace("___", " · ").replace('_', " "), v / sum))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked.truncate(3);
    Ok(ranked)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_before_publish_and_never_overwrite() {
        let dir = std::env::temp_dir().join(format!("cometa-import-{}", std::process::id()));
        let mut spec = rgb_spec();
        spec.sha256 = Some(manifest::sha256_hex(b"abc"));
        spec.size_bytes = Some(3);
        assert!(install(&dir, &spec, &b"bad"[..]).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        install(&dir, &spec, &b"abc"[..]).unwrap();
        let path = dir.join(&spec.file);
        std::fs::write(&path, b"xyz").unwrap();
        assert!(install(&dir, &spec, &b"abc"[..]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"xyz");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn map_each_models_class_order_before_merging() {
        let mut names = vec!["animal".into()];
        let map = class_map(&rgb_spec(), DetectMode::Surveillance, &mut names);
        assert_eq!(map[19], Some(0));
        assert_eq!(map[0], Some(1));
        for model in manifest::builtin_manifest().models {
            let expected = match model.id.as_str() {
                "rfdetr-medium" => [Some(1), Some(0), Some(2)],
                "megadetector-mit" => [Some(0), Some(1), Some(2)],
                _ => continue,
            };
            assert_eq!(
                class_map(&model, DetectMode::Surveillance, &mut names),
                expected
            );
        }
        assert_eq!(map[10], None); // boca de incendio ≠ fuego
        assert!(class_map(&rgb_spec(), DetectMode::Fire, &mut names)
            .iter()
            .all(Option::is_none));
        let m = manifest::builtin_manifest()
            .models
            .into_iter()
            .find(|m| m.id == "forest-fire")
            .unwrap();
        let fire = class_map(&m, DetectMode::Fire, &mut names);
        assert_eq!(names[fire[0].unwrap()], "humo");
        assert_eq!(names[fire[1].unwrap()], "fuego");
        assert_eq!(
            class_map(&m, DetectMode::Surveillance, &mut names),
            [None, None]
        );
    }
}
