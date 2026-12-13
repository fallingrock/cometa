//! Biblioteca local. Únicamente se descarga la revisión incluida en el binario.
//! Los manifiestos de terceros no pueden cambiar el destino ni la URL de red.
use super::{manifest, DetectMode, ModelSpec};
use std::io::{Read, Write};
use std::path::Path;

pub const RGB: &str = "yolo26n-coco";
pub const RGB_PAGE: &str = "https://huggingface.co/flotek/yolo26n-onnx";
const RGB_URL: &str = "https://huggingface.co/flotek/yolo26n-onnx/resolve/7f58af7369f612d0ce97faacf70cea4ba44d4404/model.onnx";

pub const SOURCES: &[(&str, &str)] = &[
    (RGB, RGB_URL),
    (
        "forest-fire",
        "https://huggingface.co/DarshanM0di/fireandsmoke/resolve/03e53bbf94ce21a2836900fac0cc4c372576f6ee/best%20%284%29.onnx",
    ),
    (
        "forest-crowns",
        "https://huggingface.co/lambdaz2404/aerial-tree-detection-and-counting-deepforest/resolve/2e7f4599b7100c625154c29d4c68f992c0e2e767/deepforest-tree.onnx",
    ),
    (
        "tree-photo",
        "https://huggingface.co/Maximaxou2/french-trees-vit-small/resolve/f0fbefd19dfb4d04878d86d1d19389ae3baca082/model.onnx",
    ),
    (
        "leaf-photo",
        "https://huggingface.co/baovm/plantvillage-efficientnetv2s/resolve/6f742c5f312c830c821bfdd4f86ef3aab7ff11ac/efficientnetv2s_plantvillage.onnx",
    ),
];

pub fn source(id: &str) -> Option<&'static str> {
    SOURCES
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, url)| *url)
}
pub fn page(id: &str) -> Option<&'static str> {
    source(id)?.split_once("/resolve/").map(|(page, _)| page)
}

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
    let coco = spec.output_format == "yolo-coco80";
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
    let result = (|| {
        std::io::copy(&mut input, &mut file).map_err(|e| e.to_string())?;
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

pub fn import(path: &Path) -> Result<String, String> {
    let hash = manifest::sha256_file(path).ok_or("No se pudo leer el modelo")?;
    let spec = manifest::builtin_manifest()
        .models
        .into_iter()
        .find(|s| s.sha256.as_ref() == Some(&hash))
        .ok_or("El SHA-256 no corresponde a un modelo del catálogo")?;
    let source = std::fs::File::open(path).map_err(|e| e.to_string())?;
    install(&manifest::models_dir(), &spec, source)?;
    Ok(spec.id)
}

pub async fn download_rgb() -> Result<String, String> {
    download(RGB, &std::sync::atomic::AtomicU64::default()).await
}

/// A new validated revision ships with a new filename. Previous weights and
/// imports are kept intact. Remote repositories can never choose a target path.
pub async fn download(id: &str, progress: &std::sync::atomic::AtomicU64) -> Result<String, String> {
    let url = source(id).ok_or("Modelo sin descarga verificada")?;
    let spec = manifest::builtin_manifest()
        .models
        .into_iter()
        .find(|s| s.id == id)
        .ok_or("Modelo desconocido")?;
    let size = spec.size_bytes.ok_or("Falta el tamaño del modelo")?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("Cometa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.without_url().to_string())?;
    let dir = manifest::models_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&spec.file);
    let temp = path.with_extension(format!(
        "{}.{}.part",
        std::process::id(),
        rand::random::<u64>()
    ));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let result = async {
        let mut received = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())?
        {
            received += chunk.len() as u64;
            if received > size {
                return Err("El modelo supera el tamaño publicado".to_owned());
            }
            file.write_all(&chunk).map_err(|e| e.to_string())?;
            progress.store(received, std::sync::atomic::Ordering::Relaxed);
        }
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        let status = manifest::verify(&temp, &spec);
        if !status.is_available() {
            return Err(status.reason());
        }
        match std::fs::hard_link(&temp, &path) {
            Ok(()) => Ok(()),
            Err(_) if manifest::verify(&path, &spec).is_available() => Ok(()),
            Err(e) => Err(format!("No se pudo instalar el modelo · {e}")),
        }
    }
    .await;
    let _ = std::fs::remove_file(temp);
    result?;
    Ok(spec.id)
}

/// Inference test on a reference frame or a user-selected image. The test
/// reports actual warmed runs on this computer and never feeds the tracker.
pub struct Measurement {
    pub provider: String,
    pub ms: f64,
    pub predictions: Vec<(String, f64)>,
    pub boxes: Vec<[f64; 6]>,
    pub greenness: Vec<Option<f64>>,
}

pub fn measure(
    model: &super::Discovered,
    frame: &crate::video::RgbFrame,
) -> Result<Measurement, String> {
    use super::{Detector, OnnxDetector, Task};
    let spec = &model.spec;
    if !manifest::verify(&model.path, spec).is_available() {
        return Err("Revisa la integridad del modelo".into());
    }
    let detector = OnnxDetector::from_spec(spec, model.path.clone());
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
            for i in 0..4 {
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
                if i == 3 {
                    scores = values.iter().map(|&v| f64::from(v)).collect();
                }
            }
            times.sort_unstable();
            let temperature = if spec.output_format == "tree-logits" {
                0.7875
            } else {
                1.
            };
            Ok(Measurement {
                provider: if gpu { "DirectML" } else { "CPU" }.into(),
                ms: times[1].as_secs_f64() * 1000.,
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
        return run(false);
    }
    if !detector.load() {
        return Err(detector.reason());
    }
    let mut times = Vec::new();
    let mut boxes = Vec::new();
    for _ in 0..3 {
        let start = std::time::Instant::now();
        boxes = detector.detect(&frame.rgb, frame.width, frame.height, spec.conf_threshold)?;
        times.push(start.elapsed());
    }
    times.sort_unstable();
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
        ms: times[1].as_secs_f64() * 1000.,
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
    let rgb = image::RgbImage::from_raw(w, h, frame.rgb.clone()).ok_or("Imagen no válida")?;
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
    #[ignore = "explicit network test with a throwaway COMETA_MODELS_DIR"]
    fn pinned_store_round_trip() {
        let dir = manifest::models_dir();
        assert!(dir.ends_with("store-round-trip"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for &(id, _) in SOURCES {
            let progress = std::sync::atomic::AtomicU64::default();
            let installed = rt.block_on(download(id, &progress)).unwrap();
            let spec = manifest::builtin_manifest()
                .models
                .into_iter()
                .find(|m| m.id == id)
                .unwrap();
            assert_eq!(id, installed);
            assert_eq!(
                Some(progress.load(std::sync::atomic::Ordering::Relaxed)),
                spec.size_bytes
            );
            assert!(manifest::verify(&dir.join(&spec.file), &spec).is_available());
            println!("Verified {id}");
        }
    }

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
            .find(|m| m.id == "m1-vigilancia")
            .unwrap();
        let fire = class_map(&m, DetectMode::Fire, &mut names);
        assert_eq!(fire[0], None);
        assert_eq!(names[fire[3].unwrap()], "fuego");
        assert_eq!(names[fire[4].unwrap()], "humo");
    }

    #[tokio::test]
    #[ignore = "descarga explícita de 5 MB en COMETA_MODELS_DIR aislado"]
    async fn pinned_rgb_download_matches_catalog() {
        assert!(std::env::var_os("COMETA_MODELS_DIR").is_some());
        assert_eq!(download_rgb().await.unwrap(), RGB);
        assert!(super::super::Catalog::load()
            .by_id(RGB)
            .unwrap()
            .is_available());
    }
}
