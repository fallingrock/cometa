//! Manifest declarativo de detectores (`models/manifest.json`).
//!
//! Sustituye al enum compilado como fuente de verdad: añadir un modelo no debe
//! requerir recompilar. El manifest es OPCIONAL — si falta o está corrupto, la
//! app arranca con el comportamiento anterior y avisa.
//!
//! Reglas de diseño:
//! - `deny_unknown_fields`: un campo mal escrito es error, no se ignora.
//! - El preproceso es un enum CERRADO (no se adivina por el nombre del fichero).
//! - `sha256` se verifica en el DESCUBRIMIENTO: un fichero distinto se marca
//!   `available=false` con motivo, en vez de fallar al volar.
//! - `license` por modelo: la decisión legal es un cambio de dato, no de código.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Tarea del modelo. Determina qué se hace con la salida.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    /// Detección de cajas (YOLO/MegaDetector/RF-DETR).
    Detect,
    /// Detección de puntos (copas de árbol).
    PointDetect,
    /// Clasificación sobre recorte.
    Classify,
}

impl Task {
    pub fn label(self) -> &'static str {
        match self {
            Task::Detect => "detección",
            Task::PointDetect => "puntos",
            Task::Classify => "clasificación",
        }
    }
}

/// Preproceso del frame. Enum CERRADO: nada de heurísticos por nombre de fichero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preprocess {
    /// Letterbox con relleno 114 (YOLO clásico).
    Letterbox114,
    /// Resize estirado con normalización ImageNet DENTRO del grafo (RF-DETR).
    StretchImagenetInGraph,
    CenterImagenet,
}

/// Elige el preproceso que corresponde a cada variante.
impl Preprocess {
    /// ¿Hay que estirar la imagen (sin letterbox)?
    pub fn stretches(self) -> bool {
        matches!(self, Preprocess::StretchImagenetInGraph)
    }
}

/// Un detector declarado en el manifest.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSpec {
    pub id: String,
    pub display_name: String,
    /// Nombre de fichero dentro de `models/`.
    pub file: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    pub task: Task,
    /// Clases EN EL ORDEN DE SALIDA del modelo: importa para el class id.
    #[serde(default)]
    pub classes: Vec<String>,
    pub imgsz: u32,
    #[serde(default = "default_conf")]
    pub conf_threshold: f64,
    pub preprocess: Preprocess,
    /// Formato de salida del ONNX (informativo para el post-proceso).
    #[serde(default = "default_output_format")]
    pub output_format: String,
    /// Orden de precedencia de proveedores (el primero que cargue gana).
    #[serde(default = "default_providers")]
    pub providers: Vec<String>,
    #[serde(default)]
    pub default: bool,
    /// Licencia declarada por el proyecto que publica los pesos.
    #[serde(default)]
    pub license: Option<String>,
}

fn default_conf() -> f64 {
    0.25
}

fn default_output_format() -> String {
    "yolo-end2end".into()
}

fn default_providers() -> Vec<String> {
    vec!["directml".into(), "cpu".into()]
}

/// Manifest completo.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default)]
    pub version: u32,
    pub models: Vec<ModelSpec>,
}

/// Estado de un modelo tras el descubrimiento (existencia + integridad).
#[derive(Debug, Clone, PartialEq)]
pub enum Availability {
    Available,
    Unsupported,
    Missing,
    /// El manifiesto no declara SHA-256: no se puede verificar ni usar.
    MissingHash,
    /// El fichero está pero no coincide con lo declarado.
    BadHash {
        expected: String,
        actual: String,
    },
    BadSize {
        expected: u64,
        actual: u64,
    },
}

impl Availability {
    pub fn is_available(&self) -> bool {
        matches!(self, Availability::Available)
    }

    /// Motivo legible para la UI (vacío si está disponible).
    pub fn reason(&self) -> String {
        match self {
            Availability::Available => String::new(),
            Availability::Unsupported => "formato sin soporte en directo".into(),
            Availability::Missing => "falta el fichero del modelo".into(),
            Availability::MissingHash => "falta SHA-256 en el manifiesto".into(),
            Availability::BadHash { expected, actual } => format!(
                "sha256 no coincide (esperado {}…, real {}…)",
                &expected[..expected.len().min(12)],
                &actual[..actual.len().min(12)]
            ),
            Availability::BadSize { expected, actual } => {
                format!("tamaño no coincide (esperado {expected} B, real {actual} B)")
            }
        }
    }
}

/// Resultado del descubrimiento: modelos con su estado.
#[derive(Debug, Clone)]
pub struct Discovered {
    pub spec: ModelSpec,
    pub path: PathBuf,
    pub available: Availability,
}

impl Discovered {
    pub fn is_available(&self) -> bool {
        self.available.is_available()
    }
}

/// Carpeta de modelos (junto al exe, o `COMETA_MODELS_DIR`).
pub fn models_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("COMETA_MODELS_DIR") {
        return PathBuf::from(d);
    }
    #[cfg(target_os = "macos")]
    if std::env::current_exe().ok().is_some_and(|p| {
        p.parent()
            .is_some_and(|dir| dir.ends_with("Contents/MacOS"))
    }) {
        return crate::cred::config_dir().join("models");
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("models")
}

/// Ruta del manifest (o `COMETA_MANIFEST`).
pub fn manifest_path() -> PathBuf {
    std::env::var_os("COMETA_MANIFEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| models_dir().join("manifest.json"))
}

/// Carga el manifest. `Err` ya incluye el motivo para enseñarlo en la UI.
pub fn load_manifest(path: &Path) -> Result<Manifest, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("no pude leer {}: {e}", path.display()))?;
    let m: Manifest = serde_json::from_str(&raw)
        .map_err(|e| format!("manifest inválido ({}): {e}", path.display()))?;
    if m.models.is_empty() {
        return Err("el manifest no declara ningún modelo".into());
    }
    let mut ids = BTreeMap::new();
    for spec in &m.models {
        if ids.insert(spec.id.clone(), ()).is_some() {
            return Err(format!("id duplicado en el manifest: {}", spec.id));
        }
        if !valid_file_name(&spec.file) {
            return Err("nombre de fichero ONNX no válido".into());
        }
        match spec.sha256.as_deref() {
            Some(s) if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) => {}
            Some(_) => return Err("SHA-256 no válido".into()),
            None => return Err(format!("SHA-256 obligatorio en {}", spec.id)),
        }
        let license = spec.license.as_deref().map(str::trim).unwrap_or("");
        let lower = license.to_lowercase();
        if license.is_empty() || lower.contains("sin licencia") || lower.contains("no declarada") {
            return Err(format!("licencia obligatoria en {}", spec.id));
        }
        if spec.imgsz > 2048 {
            return Err("resolución de entrada excesiva".into());
        }
        if spec.imgsz == 0 {
            return Err(format!("imgsz 0 en {}", spec.id));
        }
        if spec.classes.is_empty() && spec.task == Task::Detect {
            return Err(format!("{} no declara clases", spec.id));
        }
    }
    Ok(m)
}

pub fn builtin_manifest() -> Manifest {
    serde_json::from_str(include_str!("../../../../models/manifest.json"))
        .expect("manifest integrado validado en tests")
}

pub fn valid_file_name(file: &str) -> bool {
    let base = file
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !base.is_empty()
        && !matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit())
        && file.ends_with(".onnx")
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Las descargas de la biblioteca siempre usan la ficha embebida, también
/// al abrir el archivo. En catálogos antiguos completamos los hashes ausentes.
pub(super) fn merge_builtin(m: &mut Manifest) {
    for builtin in builtin_manifest().models {
        if super::library::source(&builtin.id).is_some() {
            m.models
                .retain(|sp| sp.id != builtin.id && !sp.file.eq_ignore_ascii_case(&builtin.file));
            if builtin.id == super::library::RGB {
                m.models.insert(0, builtin);
            } else {
                m.models.push(builtin);
            }
        } else if let Some(local) = m
            .models
            .iter_mut()
            .find(|sp| sp.id == builtin.id || sp.file.eq_ignore_ascii_case(&builtin.file))
        {
            if local.file == builtin.file && builtin.sha256.is_some() {
                if local.sha256.is_none() {
                    local.sha256.clone_from(&builtin.sha256);
                    local.size_bytes = builtin.size_bytes;
                }
                // Los catálogos 0.6 confundían el orden de RF-DETR con el de MDV6.
                // Solo corregimos el export conocido, nunca pesos personalizados.
                if builtin.id == "rfdetr-medium" && local.sha256 == builtin.sha256 {
                    local.classes = builtin.classes;
                    local.license = builtin.license;
                }
            }
        } else {
            m.models.push(builtin);
        }
    }
}

/// Descubre modelos: resuelve ruta y verifica integridad. NO carga ONNX.
pub fn discover(manifest: &Manifest, dir: &Path) -> Vec<Discovered> {
    manifest
        .models
        .iter()
        .map(|spec| {
            let spec = super::library::resolve(dir, &spec.id).unwrap_or_else(|| spec.clone());
            let path = dir.join(&spec.file);
            let available = verify(&path, &spec);
            Discovered {
                spec,
                path,
                available,
            }
        })
        .collect()
}

pub fn verify(path: &Path, spec: &ModelSpec) -> Availability {
    if !valid_file_name(&spec.file)
        || (spec.output_format == "yolo-single-raw" && spec.classes.len() != 1)
        || !matches!(
            (spec.task, spec.output_format.as_str(), spec.preprocess),
            (
                Task::Detect,
                "yolo-end2end" | "rfdetr" | "yolo-coco80",
                Preprocess::Letterbox114 | Preprocess::StretchImagenetInGraph
            ) | (Task::Detect, "yolo-single-raw", Preprocess::Letterbox114)
                | (
                    Task::Detect,
                    "detr-coco80",
                    Preprocess::StretchImagenetInGraph
                )
                | (
                    Task::Detect,
                    "deepforest",
                    Preprocess::StretchImagenetInGraph
                )
                | (
                    Task::Classify,
                    "tree-logits" | "leaf-logits" | "bird-logits",
                    Preprocess::CenterImagenet
                )
        )
    {
        return Availability::Unsupported;
    }
    let Ok(md) = std::fs::symlink_metadata(path) else {
        return Availability::Missing;
    };
    if !md.is_file() || md.len() == 0 {
        return Availability::Missing;
    }
    if let Some(expected) = spec.size_bytes {
        if md.len() != expected {
            return Availability::BadSize {
                expected,
                actual: md.len(),
            };
        }
    }
    let Some(expected) = spec.sha256.as_deref() else {
        return Availability::MissingHash;
    };
    match sha256_file(path) {
        Some(actual) => {
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                return Availability::BadHash {
                    expected: expected.trim().to_string(),
                    actual,
                };
            }
        }
        None => return Availability::Missing,
    }
    Availability::Available
}

/// Mantiene acotada la memoria incluso con varios modelos grandes.
pub fn sha256_file(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut file = std::fs::File::open(path).ok()?;
    std::io::copy(&mut file, &mut hash).ok()?;
    Some(format!("{:x}", hash.finalize()))
}

pub use crate::update::sha256_hex;

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: &str, file: &str) -> ModelSpec {
        ModelSpec {
            id: id.into(),
            display_name: id.into(),
            file: file.into(),
            sha256: Some("a".repeat(64)),
            size_bytes: None,
            task: Task::Detect,
            classes: vec!["animal".into()],
            imgsz: 640,
            conf_threshold: 0.25,
            preprocess: Preprocess::Letterbox114,
            output_format: "yolo-end2end".into(),
            providers: default_providers(),
            default: false,
            license: Some("MIT".into()),
        }
    }

    /// SHA-256 contra los vectores oficiales de FIPS 180-4. Sin esto, un hash
    /// mal implementado dejaría pasar ficheros corruptos (o rechazaría los buenos).
    #[test]
    fn old_catalog_keeps_local_entries_and_cannot_redirect_the_rgb_weight() {
        let mut m = builtin_manifest();
        m.models[0].file = "other.onnx".into();
        m.models[1].sha256 = None;
        let rf = m
            .models
            .iter_mut()
            .find(|s| s.id == "rfdetr-medium")
            .unwrap();
        rf.classes.swap(0, 1);
        rf.sha256 = None;
        let mut private = spec("private", "private.onnx");
        private.sha256 = None;
        m.models.push(private);
        merge_builtin(&mut m);
        assert_eq!(m.models[0].file, "yolo26n-coco.onnx");
        assert!(m.models[1].sha256.is_some());
        let rf = m.models.iter().find(|s| s.id == "rfdetr-medium").unwrap();
        assert_eq!(rf.classes, ["person", "animal", "vehicle"]);
        assert_eq!(
            m.models
                .iter()
                .filter(|sp| sp.id == super::super::library::RGB)
                .count(),
            1
        );
        assert!(m
            .models
            .iter()
            .any(|sp| sp.id == "private" && sp.sha256.is_none()));
    }

    #[test]
    fn sha256_matches_fips_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    /// El manifest del repo debe parsear y ser coherente. Es el que se copia a
    /// `models/` en cada despliegue: si está roto, la app cae al fallback sin
    /// que nadie se entere hasta volar.
    #[test]
    fn shipped_manifest_is_valid() {
        let raw = include_str!("../../../../models/manifest.json");
        let m: Manifest = serde_json::from_str(raw).expect("models/manifest.json debe parsear");
        assert!(!m.models.is_empty());
        assert_eq!(m.models.len(), 12, "catálogo saneado de 1.6.0");
        // Exactamente un default, y que exista.
        let defaults: Vec<&ModelSpec> = m.models.iter().filter(|s| s.default).collect();
        assert_eq!(defaults.len(), 1, "debe haber un único modelo por defecto");
        assert_eq!(defaults[0].id, "yolo26m-bambi");
        for hidden in [
            "m1-vigilancia",
            "m2-copas",
            "m3-especie",
            "m4-salud",
            "leaf-photo",
        ] {
            assert!(
                !m.models.iter().any(|s| s.id == hidden),
                "{hidden} debe estar retirado hasta tener licencia/SHA"
            );
        }
        // Todo modelo declara licencia y SHA-256 verificable.
        for s in &m.models {
            let license = s.license.as_deref().unwrap_or("");
            assert!(
                !license.is_empty() && !license.to_lowercase().contains("sin licencia"),
                "{} no declara licencia",
                s.id
            );
            assert!(
                s.sha256.as_deref().is_some_and(|h| h.len() == 64),
                "{} no declara SHA-256",
                s.id
            );
            assert!(!s.classes.is_empty(), "{} sin clases", s.id);
        }
    }

    #[test]
    fn valid_manifest_round_trips() {
        let json = r#"{
            "version": 1,
            "models": [{
                "id": "m1", "display_name": "M1", "file": "m1.onnx",
                "task": "detect",
                "classes": ["persona","animal","vehiculo","fuego","humo"],
                "imgsz": 640, "preprocess": "letterbox114"
            }]
        }"#;
        let m: Manifest = serde_json::from_str(json).expect("debe parsear");
        assert_eq!(m.models[0].classes.len(), 5);
        assert_eq!(m.models[0].conf_threshold, 0.25, "default de conf");
        assert_eq!(m.models[0].providers, vec!["directml", "cpu"]);
        // El orden de clases ES el class id: no puede reordenarse.
        assert_eq!(m.models[0].classes[3], "fuego");
    }

    /// Un campo desconocido o mal escrito debe ser ERROR, no ignorarse: un
    /// `preproces` mal tecleado cargaría el modelo con el preproceso equivocado.
    #[test]
    fn unknown_field_is_an_error() {
        let json = r#"{"models":[{"id":"m","display_name":"m","file":"m.onnx",
            "task":"detect","classes":["a"],"imgsz":640,
            "preprocess":"letterbox114","preproces":"stretch_imagenet_in_graph"}]}"#;
        assert!(serde_json::from_str::<Manifest>(json).is_err());
    }

    #[test]
    fn invalid_manifests_are_rejected_with_reason() {
        let dir = std::env::temp_dir().join(format!("cometa-manifest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("manifest.json");

        std::fs::write(&p, "{ no es json }").unwrap();
        assert!(load_manifest(&p).is_err());

        std::fs::write(&p, r#"{"models":[]}"#).unwrap();
        assert!(load_manifest(&p).unwrap_err().contains("ningún modelo"));

        let mut m = Manifest {
            version: 1,
            models: vec![spec("dup", "a.onnx"), spec("dup", "b.onnx")],
        };
        std::fs::write(&p, serde_json::to_string(&m).unwrap()).unwrap();
        assert!(load_manifest(&p).unwrap_err().contains("duplicado"));

        m.models = vec![spec("sin-clases", "a.onnx")];
        m.models[0].classes.clear();
        std::fs::write(&p, serde_json::to_string(&m).unwrap()).unwrap();
        assert!(load_manifest(&p).unwrap_err().contains("no declara clases"));

        m.models = vec![spec("sin-hash", "a.onnx")];
        m.models[0].sha256 = None;
        std::fs::write(&p, serde_json::to_string(&m).unwrap()).unwrap();
        assert!(load_manifest(&p)
            .unwrap_err()
            .contains("SHA-256 obligatorio"));

        m.models = vec![spec("sin-licencia", "a.onnx")];
        m.models[0].license = Some("Sin licencia declarada".into());
        std::fs::write(&p, serde_json::to_string(&m).unwrap()).unwrap();
        assert!(load_manifest(&p)
            .unwrap_err()
            .contains("licencia obligatoria"));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Descubrimiento: fichero ausente, tamaño erróneo y hash erróneo se marcan
    /// como NO disponibles sin tumbar nada, con motivo legible.
    #[test]
    fn discovery_flags_missing_size_and_hash() {
        let dir = std::env::temp_dir().join(format!("cometa-disc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // 1) ausente
        let mut a = spec("a", "a.onnx");
        a.size_bytes = Some(3);
        let d = discover(
            &Manifest {
                version: 1,
                models: vec![a.clone()],
            },
            &dir,
        );
        assert_eq!(d[0].available, Availability::Missing);
        assert!(d[0].available.reason().contains("falta"));

        // 2) tamaño incorrecto
        std::fs::write(dir.join("a.onnx"), b"abcd").unwrap();
        let d = discover(
            &Manifest {
                version: 1,
                models: vec![a.clone()],
            },
            &dir,
        );
        assert!(matches!(d[0].available, Availability::BadSize { .. }));
        assert!(d[0].available.reason().contains("tamaño"));

        // 2b) sin hash: nunca Available aunque el archivo exista
        let mut nohash = spec("a", "a.onnx");
        nohash.sha256 = None;
        let d = discover(
            &Manifest {
                version: 1,
                models: vec![nohash],
            },
            &dir,
        );
        assert_eq!(d[0].available, Availability::MissingHash);
        assert!(!d[0].is_available());

        // 3) hash incorrecto
        let mut b = spec("a", "a.onnx");
        b.sha256 = Some("00".repeat(32));
        let d = discover(
            &Manifest {
                version: 1,
                models: vec![b.clone()],
            },
            &dir,
        );
        assert!(matches!(d[0].available, Availability::BadHash { .. }));
        assert!(!d[0].is_available());

        // 4) hash correcto
        b.sha256 = Some(sha256_hex(b"abcd"));
        let d = discover(
            &Manifest {
                version: 1,
                models: vec![b],
            },
            &dir,
        );
        assert_eq!(d[0].available, Availability::Available);
        assert!(d[0].available.reason().is_empty());

        std::fs::remove_dir_all(&dir).ok();
    }

    /// El manifest embebido debe cubrir lo que el enum hacía: si falta el
    /// fichero, la app sigue funcionando igual que antes.
    #[test]
    fn rejects_paths_and_reserved_devices() {
        for name in [
            "a/b.onnx",
            "../a.onnx",
            "x\\y.onnx",
            "AUX.onnx",
            "com1.onnx",
            "C:x.onnx",
            "file.bin",
            "",
        ] {
            assert!(!valid_file_name(name));
        }
        assert!(builtin_manifest()
            .models
            .iter()
            .all(|m| valid_file_name(&m.file)));
    }

    #[test]
    fn builtin_manifest_matches_the_old_enum() {
        let m = builtin_manifest();
        let ids: Vec<&str> = m.models.iter().map(|s| s.id.as_str()).collect();
        for name in [
            "yolo26m-bambi",
            "megadetector-mit",
            "rfdetr-medium",
            "yolo26n-coco",
            "forest-fire",
        ] {
            assert!(ids.contains(&name));
        }
        for hidden in [
            "m1-vigilancia",
            "m2-copas",
            "m3-especie",
            "m4-salud",
            "leaf-photo",
        ] {
            assert!(!ids.contains(&hidden));
        }
        let dflt: Vec<&str> = m
            .models
            .iter()
            .filter(|s| s.default)
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(dflt.len(), 1, "un único modelo por defecto");
        // El preproceso del RF-DETR ya no depende del nombre del fichero.
        let rf = m.models.iter().find(|s| s.id == "rfdetr-medium").unwrap();
        assert!(rf.preprocess.stretches());
        let yolo = m.models.iter().find(|s| s.id == "yolo26m-bambi").unwrap();
        assert!(!yolo.preprocess.stretches());
        // Licencias declaradas por peso: la decisión legal es un dato.
        assert_eq!(rf.license.as_deref(), Some("MIT (DroneMegaDetector)"));
        assert_eq!(rf.classes, ["person", "animal", "vehicle"]);
        assert!(yolo.license.as_deref().unwrap_or("").contains("AGPL"));
    }
}
