//! Biblioteca local. Únicamente se descarga la revisión incluida en el binario.
//! Los manifiestos de terceros no pueden cambiar el destino ni la URL de red.
use super::{manifest, DetectMode, ModelSpec};
use std::io::{Read, Write};
use std::path::Path;

pub const RGB: &str = "yolo26n-coco";
pub const RGB_PAGE: &str = "https://huggingface.co/flotek/yolo26n-onnx";
const RGB_URL: &str = "https://huggingface.co/flotek/yolo26n-onnx/resolve/7f58af7369f612d0ce97faacf70cea4ba44d4404/model.onnx";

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
    let spec = rgb_spec();
    let size = spec.size_bytes.ok_or("Falta el tamaño del modelo")?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("Cometa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(RGB_URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.without_url().to_string())?;
    let mut bytes = Vec::with_capacity(size as usize);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if bytes.len() + chunk.len() > size as usize {
            return Err("El modelo supera el tamaño publicado".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    install(&manifest::models_dir(), &spec, &bytes[..])?;
    Ok(spec.id)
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
