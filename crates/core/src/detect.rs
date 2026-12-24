//! Detección de fauna en vivo (solo informativa: nunca toca el vuelo ni el hilo de la UI).
//!
//! Port de `ally_neo/detect.py` (Cometa 1.7.2). El modelo (YOLO26m afinado en BAMBI,
//! ONNX fp16, 1 clase) corre con ONNX Runtime vía `ort` (DirectML en Windows, CoreML en Mac, CPU si no).
//! Un hilo propio lee el último frame completo a 12 Hz y publica (cajas, instante, fps).
//! Cualquier fallo (sin DLL, sin modelo, error del motor) deja la detección «no disponible».

use std::collections::BTreeSet;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::encounters::{Box, EncounterEvent, EncounterTracker, FrameMetadata, Vote};

pub mod decoders;
pub mod gpu;
pub mod library;
/// Manifest declarativo de detectores (fuente de verdad desde 9-dic-2026).
pub mod manifest;
pub mod modes;
mod single;
pub use decoders::{
    decode_ocr, decode_pose, decode_segment, ocr_diagnostic, Keypoint, Letterbox, PoseDetection,
    SegmentInstance, TensorF32, TensorI32, TextReading, COCO_SKELETON,
};
pub use manifest::{
    Discovered, Manifest, ModelSpec, OutputFormat, Preprocess, Task, VisionDecoder,
};
pub use modes::DetectMode;

const FRAME_DEADLINE: Duration = Duration::from_millis(500);

/// HUD boxes, tracker votes and audible alerts share the same capture deadline.
pub fn fresh_capture(captured_at: Instant, now: Instant) -> bool {
    now.checked_duration_since(captured_at)
        .is_some_and(|age| age <= FRAME_DEADLINE)
}

pub const SIZE: u32 = 640;
pub const RATE_HZ: f64 = 12.0;
pub const MODEL_NAME: &str = "poc-m640-fp16.onnx";
pub const WARMUP_RUNS: usize = 5; // Benchmark only. Live video needs one validated run.
pub const MAX_ERRORS: u32 = 5; // fallos seguidos antes de dar la detección por no disponible

/// Una inferencia completa, atómica: cajas, confirmadas y el frame que las produjo.
#[derive(Debug, Clone)]
pub struct DetectionResult {
    pub sampled_at: Instant,
    pub seq: u64,
    pub boxes: Vec<Box>,
    pub confirmed: BTreeSet<usize>,
    pub ts: f64,
    pub ips: f64,
    pub rgb: Arc<Vec<u8>>,
    pub w: u32,
    pub h: u32,
}

/// Índice de animal en MDV6. En DroneMegaDetector la clase 0 es persona.
pub const ANIMAL_CLASS: usize = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum FaunaModel {
    #[default]
    Own,
    MegaDetectorMit,
    DroneMegaDetector,
}

impl FaunaModel {
    /// Persistent identifier, independent of the selected ONNX revision.
    pub fn catalog_id(self) -> &'static str {
        match self {
            Self::Own => "yolo26m-bambi",
            Self::MegaDetectorMit => "megadetector-mit",
            Self::DroneMegaDetector => "rfdetr-medium",
        }
    }

    /// Nombre del archivo ONNX en `models/` junto al exe (o COMETA_MODEL_<variante>).
    /// Nombres de los primeros exports locales, anteriores a la tienda.
    pub fn file_name(self) -> &'static str {
        match self {
            FaunaModel::Own => MODEL_NAME,
            FaunaModel::MegaDetectorMit => "megadetector-mit.onnx",
            FaunaModel::DroneMegaDetector => "rfdetr-medium.onnx",
        }
    }

    /// Etiqueta corta para el badge del HUD y el encabezado de avistamientos.
    pub fn label(self) -> &'static str {
        match self {
            FaunaModel::Own => "YOLO",
            FaunaModel::MegaDetectorMit => "MDV6-mit",
            FaunaModel::DroneMegaDetector => "RF-DETR",
        }
    }

    /// Et completa del modelo para el JSON de avistamiento (`model=`).
    pub fn full_label(self) -> &'static str {
        match self {
            FaunaModel::Own => "yolo26m-bambi",
            FaunaModel::MegaDetectorMit => "MDV6-mit-yolov9-c",
            FaunaModel::DroneMegaDetector => "rfdetr-medium",
        }
    }

    pub const ALL: [FaunaModel; 3] = [
        FaunaModel::Own,
        FaunaModel::MegaDetectorMit,
        FaunaModel::DroneMegaDetector,
    ];
}

/// Clases del modelo activo, en el orden de salida (el índice es el class id).
/// Se lee por frame desde la UI, así que vive en memoria y se reemplaza al
/// cambiar de motor (un OnceLock no permitiría reescribir).
pub struct DetectorClasses;

static CLASSES: Mutex<Option<Arc<Vec<String>>>> = Mutex::new(None);

impl DetectorClasses {
    /// Reemplaza las clases del modelo activo.
    pub fn set(classes: Vec<String>) {
        *CLASSES.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(classes));
    }

    /// Clases vigentes como Arc: `current()` se llama por frame y clonar el Vec
    /// cada vez era basura innecesaria (es O(1) con Arc).
    pub fn shared() -> Arc<Vec<String>> {
        CLASSES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Arc::new(Vec::new()))
    }

    /// Clases vigentes (vacío = modelo sin clases declaradas).
    pub fn current() -> Vec<String> {
        (*Self::shared()).clone()
    }

    /// Nombre de clase por índice, con respaldo neutro.
    pub fn name_of(idx: usize) -> String {
        let g = CLASSES.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_ref().and_then(|v| v.get(idx)) {
            Some(n) => n.clone(),
            None => format!("clase {idx}"),
        }
    }
}

/// Detector que nunca falla de forma catastrófica: si el ONNX no carga, se
/// queda `unavailable` con motivo y publica cero cajas. La app sigue volando
/// (la detección es informativa), en vez de caerse por un modelo roto.
pub struct SafeDetector {
    inner: OnnxDetector,
    // Índice del modelo → índice de la leyenda que comparten todos los motores.
    class_map: Option<Vec<Option<usize>>>,
    // Global class index and the originating model's smoke confidence floor.
    smoke: Option<(usize, f64)>,
}

impl SafeDetector {
    pub fn new(inner: OnnxDetector) -> Self {
        Self {
            inner,
            class_map: None,
            smoke: None,
        }
    }

    pub fn configured(
        spec: &ModelSpec,
        path: PathBuf,
        mode: DetectMode,
        classes: &mut Vec<String>,
    ) -> Self {
        let map = library::class_map(spec, mode, classes);
        let smoke = map
            .iter()
            .flatten()
            .copied()
            .find(|&idx| {
                let name = classes[idx].trim();
                name.eq_ignore_ascii_case("humo") || name.eq_ignore_ascii_case("smoke")
            })
            .map(|idx| (idx, spec.conf_threshold.clamp(0.60, 1.0)));
        Self {
            inner: OnnxDetector::from_spec(spec, path),
            class_map: Some(map),
            smoke,
        }
    }
}

// Secondary evidence for faint, light smoke. Sample a fixed grid inside the
// candidate, independent of resolution. A bright flat patch alone is not enough.
fn diffuse_plume(rgb: &[u8], w: u32, h: u32, b: &Box) -> bool {
    const SIDE: usize = 16;
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgb.len() / 3 / w < h || !b[..4].iter().all(|v| v.is_finite()) {
        return false;
    }
    let (x0, y0) = (b[0].max(0.), b[1].max(0.));
    let (dx, dy) = (b[2].min(w as f64) - x0, b[3].min(h as f64) - y0);
    if dx < SIDE as f64 || dy < SIDE as f64 {
        return false;
    }
    let mut luma = [[0u8; SIDE]; SIDE];
    let mut neutral = [[false; SIDE]; SIDE];
    for j in 0..SIDE {
        let y = (y0 + (j as f64 + 0.5) * dy / SIDE as f64) as usize;
        for i in 0..SIDE {
            let x = (x0 + (i as f64 + 0.5) * dx / SIDE as f64) as usize;
            let pos = (y * w + x) * 3;
            let (r, g, b) = (rgb[pos], rgb[pos + 1], rgb[pos + 2]);
            let level = ((r as u16 + 2 * g as u16 + b as u16) / 4) as u8;
            luma[j][i] = level;
            neutral[j][i] = level >= 128 && r.max(g).max(b) - r.min(g).min(b) <= 20;
        }
    }
    let (mut count, mut low, mut high) = (0, u8::MAX, 0u8);
    for j in 0..SIDE - 1 {
        for i in 0..SIDE - 1 {
            let v = luma[j][i];
            if neutral[j][i] && v.abs_diff(luma[j][i + 1]) <= 20 && v.abs_diff(luma[j + 1][i]) <= 20
            {
                count += 1;
                low = low.min(v);
                high = high.max(v);
            }
        }
    }
    // A real column can share most of its box with the surrounding landscape.
    count * 3 >= (SIDE - 1).pow(2) && high.saturating_sub(low) >= 16
}

impl Detector for SafeDetector {
    fn vote(&self, b: &Box, rgb: &[u8], w: u32, h: u32) -> Vote {
        match self.smoke {
            Some((smoke, floor)) if b[5] == smoke as f64 => {
                if b[4] >= floor || diffuse_plume(rgb, w, h, b) {
                    Vote::Smoke
                } else {
                    Vote::Provisional
                }
            }
            _ => Vote::Standard,
        }
    }

    fn load(&self) -> bool {
        self.inner.load()
    }

    fn reason(&self) -> String {
        self.inner.reason()
    }

    fn provider(&self) -> String {
        self.inner.provider()
    }

    fn retry_due(&self) -> bool {
        self.inner.retry_due()
    }

    fn detect(&self, data: &[u8], w: u32, h: u32, conf: f64) -> Result<Vec<Box>, String> {
        // Un modelo roto (o sin DLL de ONNX) devuelve vacío. Importante: se
        // comprueba ANTES de entrar en ort, porque sin dylib `run` hace panic
        // dentro del crate y tumbaría la app en pleno vuelo.
        if self.inner.unavailable_reason_not_empty() {
            return Ok(Vec::new());
        }
        let mut boxes = self.inner.detect(data, w, h, conf)?;
        if let Some(map) = &self.class_map {
            boxes.retain_mut(|b| {
                if !b.iter().all(|x| x.is_finite()) || b[5] < 0.0 || b[5].fract() != 0.0 {
                    return false;
                }
                let Some(Some(index)) = map.get(b[5] as usize) else {
                    return false;
                };
                b[5] = *index as f64;
                true
            });
        }
        Ok(boxes)
    }
}

/// Catálogo de detectores tal como los ve la app: manifest si existe, si no el
/// embebido. Nunca falla: un manifest roto deja la app con el fallback y un aviso.
pub struct Catalog {
    pub models: Vec<Discovered>,
    /// Aviso para la UI si el manifest no se pudo usar (vacío = todo bien).
    pub warning: String,
}

impl Catalog {
    /// Catálogo cacheado del proceso. `Catalog::load` hace read_to_string +
    /// serde + **sha256 de cada .onnx**: llamarlo desde el dibujado significaba
    /// leer y hashear cientos de MB 60 veces por segundo.
    pub fn cached() -> std::sync::Arc<Catalog> {
        static CACHE: std::sync::OnceLock<std::sync::Arc<Catalog>> = std::sync::OnceLock::new();
        CACHE
            .get_or_init(|| std::sync::Arc::new(Catalog::load()))
            .clone()
    }

    /// Carga perezosa: descubre sin cargar ONNX.
    pub fn load() -> Self {
        let path = manifest::manifest_path();
        match manifest::load_manifest(&path) {
            Ok(mut m) => {
                manifest::merge_builtin(&mut m);
                let models = manifest::discover(&m, &manifest::models_dir());
                Self {
                    models,
                    warning: String::new(),
                }
            }
            Err(e) => {
                // Sin manifest (o roto): comportamiento anterior, avisando.
                let m = manifest::builtin_manifest();
                let models = manifest::discover(&m, &manifest::models_dir());
                let warning = if path.exists() {
                    format!("manifest ignorado: {e}")
                } else {
                    String::new()
                };
                Self { models, warning }
            }
        }
    }

    pub fn default(&self) -> Option<&Discovered> {
        self.models
            .iter()
            .find(|d| d.spec.default && d.spec.task == Task::Detect && d.is_available())
            .or_else(|| {
                self.models
                    .iter()
                    .find(|d| d.spec.task == Task::Detect && d.is_available())
            })
    }

    pub fn by_id(&self, id: &str) -> Option<&Discovered> {
        self.models.iter().find(|d| d.spec.id == id)
    }
}

/// Ruta del modelo: `models/` junto al exe (o COMETA_MODEL_<variante> por compatibilidad).
pub fn model_path_for(kind: FaunaModel) -> PathBuf {
    if kind == FaunaModel::Own {
        if let Some(p) =
            std::env::var_os("COMETA_MODEL").or_else(|| std::env::var_os("ALLY_NEO_MODEL"))
        {
            return PathBuf::from(p);
        }
    } else if let Some(p) = std::env::var_os(format!(
        "COMETA_MODEL_{}",
        kind.full_label().replace('-', "_").to_uppercase()
    )) {
        return PathBuf::from(p);
    }
    let dir = manifest::models_dir();
    if let Some(selected) = library::resolve(&dir, kind.catalog_id()) {
        return dir.join(selected.file);
    }
    dir.join(kind.file_name())
}

/// Ruta del modelo: COMETA_MODEL (o ALLY_NEO_MODEL, por compatibilidad) o `models/` junto al exe.
pub fn model_path() -> PathBuf {
    model_path_for(FaunaModel::Own)
}

/// What each output pixel takes from the input with a triangle filter: the first pixel and the weights.
fn triangle(from: u32, to: u32) -> impl Iterator<Item = (usize, Vec<f32>)> {
    let ratio = from as f32 / to as f32;
    let reach = ratio.max(1.);
    (0..to).map(move |at| {
        let center = (at as f32 + 0.5) * ratio;
        let left = ((center - reach).floor() as i64).clamp(0, i64::from(from) - 1);
        let right = ((center + reach).ceil() as i64).clamp(left + 1, i64::from(from));
        let weight = |i| (1. - ((i as f32 - (center - 0.5)) / reach).abs()).max(0.);
        let sum: f32 = (left..right).map(weight).sum();
        (
            left as usize,
            (left..right).map(|i| weight(i) / sum).collect(),
        )
    })
}

/// The frame at `nw`×`nh` in the middle of a `size`×`size` canvas, CHW from 0 to 1.
/// The numbers of `image::imageops::resize`, by rows so the CPU can vectorize them: ten times faster.
/// Without enough pixels, the frame is black.
fn tensor(rgb: &[u8], (w, h): (u32, u32), (nw, nh): (u32, u32), size: u32) -> Vec<f32> {
    let (plane, stride) = ((size * size) as usize, w as usize * 3);
    if stride == 0 || h == 0 || rgb.len() < stride * h as usize {
        return tensor(&[0; 3], (1, 1), (nw, nh), size);
    }
    let corner = ((size - nh) / 2 * size + (size - nw) / 2) as usize;
    let mut out = vec![114.0f32 / 255.0; plane * 3];
    let columns: Vec<_> = triangle(w, nw).collect();
    let mut line = vec![0f32; stride];
    for (y, (top, rows)) in triangle(h, nh).enumerate() {
        let start = corner + y * size as usize;
        line.fill(0.);
        for (row, weight) in rgb[top * stride..].chunks_exact(stride).zip(rows) {
            for (sum, v) in line.iter_mut().zip(row) {
                *sum += f32::from(*v) * weight;
            }
        }
        for (x, (left, weights)) in columns.iter().enumerate() {
            let mut sum = [0f32; 3];
            for (px, weight) in line[left * 3..].as_chunks::<3>().0.iter().zip(weights) {
                for c in 0..3 {
                    sum[c] += px[c] * weight;
                }
            }
            for c in 0..3 {
                out[c * plane + start + x] = sum[c].round() / 255.0;
            }
        }
    }
    out
}

/// Frame RGB uint8 HxWx3 → tensor [1,3,size,size] float32 con letterbox 114.
/// `size` es la entrada que declara el modelo (imgsz del manifest).
/// Devuelve (datos CHW, ratio, dw, dh).
pub fn preprocess_sized(rgb: &[u8], w: u32, h: u32, size: u32) -> (Vec<f32>, f64, i32, i32) {
    let size = size.max(16);
    let r = (size as f64 / h as f64).min(size as f64 / w as f64);
    let nw = ((w as f64 * r).round() as u32).max(1);
    let nh = ((h as f64 * r).round() as u32).max(1);
    let (dw, dh) = (((size - nw) / 2) as i32, ((size - nh) / 2) as i32);
    (tensor(rgb, (w, h), (nw, nh), size), r, dw, dh)
}

/// Igual que `preprocess_sized` pero estirando el frame a size×size sin letterbox.
/// RF-DETR (rfdetr-medium.onnx) se entrenó con resize directo (su `predict`):
/// con letterbox pierde ~30% de confianza. Devuelve (datos CHW, sx, sy) con
/// los factores para volver del tensor al frame (x/sx, y/sy).
pub fn preprocess_stretch_sized(rgb: &[u8], w: u32, h: u32, size: u32) -> (Vec<f32>, f64, f64) {
    let size = size.max(16);
    let (sx, sy) = (size as f64 / w.max(1) as f64, size as f64 / h.max(1) as f64);
    (tensor(rgb, (w, h), (size, size), size), sx, sy)
}

/// output0 [1,300,6] (x1,y1,x2,y2,conf,clase; sin NMS) → cajas en el frame original, recortadas.
#[allow(clippy::too_many_arguments)]
pub fn postprocess(
    out: &[f32],
    r: f64,
    dw: i32,
    dh: i32,
    w: u32,
    h: u32,
    conf: f64,
    class_filter: Option<usize>,
) -> Vec<Box> {
    let mut boxes = Vec::new();
    for row in out.as_chunks::<6>().0 {
        let c = row[4] as f64;
        if c < conf {
            continue;
        }
        // La clase va en la columna 5 (YAML del modelo: 1 entrada por clase).
        if let Some(only) = class_filter {
            if row[5] as usize != only {
                continue;
            }
        }
        let (x1, y1, x2, y2) = (row[0] as f64, row[1] as f64, row[2] as f64, row[3] as f64);
        let bx1 = ((x1 - dw as f64) / r).clamp(0.0, w as f64);
        let bx2 = ((x2 - dw as f64) / r).clamp(0.0, w as f64);
        let by1 = ((y1 - dh as f64) / r).clamp(0.0, h as f64);
        let by2 = ((y2 - dh as f64) / r).clamp(0.0, h as f64);
        if bx2 > bx1 && by2 > by1 {
            boxes.push([bx1, by1, bx2, by2, c, row[5] as f64]);
        }
    }
    boxes
}

/// output0 [1,300,6] de un modelo entrenado con stretch (rfdetr): el tensor
/// cubre el frame completo (x/SIZE·w). Misma semántica que `postprocess`.
pub fn postprocess_stretch(
    out: &[f32],
    sx: f64,
    sy: f64,
    w: u32,
    h: u32,
    conf: f64,
    class_filter: Option<usize>,
) -> Vec<Box> {
    let mut boxes = Vec::new();
    for row in out.as_chunks::<6>().0 {
        let c = row[4] as f64;
        if c < conf {
            continue;
        }
        if let Some(only) = class_filter {
            if row[5] as usize != only {
                continue;
            }
        }
        let bx1 = (row[0] as f64 / sx).clamp(0.0, w as f64);
        let bx2 = (row[2] as f64 / sx).clamp(0.0, w as f64);
        let by1 = (row[1] as f64 / sy).clamp(0.0, h as f64);
        let by2 = (row[3] as f64 / sy).clamp(0.0, h as f64);
        if bx2 > bx1 && by2 > by1 {
            boxes.push([bx1, by1, bx2, by2, c, row[5] as f64]);
        }
    }
    boxes
}

/// RF-DETR se exporta normalizando ImageNet dentro del ONNX y espera el frame
/// estirado a 640 (`preprocess_stretch_sized`); el resto usa letterbox 114.
fn is_stretch_model(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_lowercase().starts_with("rfdetr"))
}

/// Interfaz común del detector real y del sintético de la demo.
pub trait Detector: Send + Sync {
    fn load(&self) -> bool;
    fn reason(&self) -> String;
    fn provider(&self) -> String;
    fn detect(&self, data: &[u8], w: u32, h: u32, conf: f64) -> Result<Vec<Box>, String>;
    /// Provisional boxes stay visible, but cannot open or revive a sighting.
    fn vote(&self, _b: &Box, _rgb: &[u8], _w: u32, _h: u32) -> Vote {
        Vote::Standard
    }
    /// Whether a failed load may be retried now. Detectors without backoff
    /// simply return true.
    fn retry_due(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Output {
    EndToEnd,
    DeepForest,
    Detr,
    SingleRaw,
    /// Tarea o formato fuera de las cajas. Nunca se postprocesa como YOLO.
    Rejected,
}

impl Output {
    fn emits_boxes(self) -> bool {
        matches!(
            self,
            Output::EndToEnd | Output::DeepForest | Output::Detr | Output::SingleRaw
        )
    }
}

fn box_decoder(spec: &ModelSpec) -> Output {
    if manifest::vision_decoder(spec).ok() != Some(manifest::VisionDecoder::Boxes) {
        return Output::Rejected;
    }
    match spec.output_format {
        OutputFormat::DeepForest => Output::DeepForest,
        OutputFormat::DetrCoco80 => Output::Detr,
        OutputFormat::YoloSingleRaw => Output::SingleRaw,
        OutputFormat::YoloEnd2End | OutputFormat::YoloCoco80 | OutputFormat::RfDetr => {
            Output::EndToEnd
        }
        OutputFormat::TreeLogits
        | OutputFormat::LeafLogits
        | OutputFormat::BirdLogits
        | OutputFormat::MaskProtos
        | OutputFormat::RtmoEnd2End
        | OutputFormat::PpOcrDetRec => Output::Rejected,
    }
}

// RF-DETR can get stuck above the HUD deadline on the Radeon 780M without
// returning an ORT error. Retry once without fusion, then stay on CPU for
// this detector. Never retain two GPU sessions or cycle on each slow frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RfPlan {
    #[default]
    DirectMl,
    Unfused,
    Cpu,
}

#[derive(Default)]
struct RfHealth {
    plan: RfPlan,
    late: u8,
}

impl RfHealth {
    fn observe(&mut self, runtime: Duration) -> bool {
        if self.plan == RfPlan::Cpu || runtime <= FRAME_DEADLINE {
            self.late = 0;
            return false;
        }
        self.late += 1;
        if self.late < 3 {
            return false;
        }
        self.late = 0;
        self.plan = if self.plan == RfPlan::DirectMl {
            RfPlan::Unfused
        } else {
            RfPlan::Cpu
        };
        true
    }
}

/// Detector ONNX: carga perezosa, DirectML o CoreML con degradación a CPU (como el original).
pub struct OnnxDetector {
    pub path: PathBuf,
    output: Output,
    /// Preproceso declarado en el manifest. `None` = comportamiento antiguo
    /// (heurístico por prefijo del nombre, solo para compatibilidad).
    preprocess: Option<Preprocess>,
    /// Solo para la API FAUNA anterior. La biblioteca usa el mapa de clases.
    only_class: Option<usize>,
    /// Tamaño de entrada del modelo (imgsz del manifest). Antes todo iba a
    /// SIZE y los modelos de 224/1024 se ejecutaban deformados a 640.
    imgsz: u32,
    available: AtomicBool,
    reason: Mutex<String>,
    provider: Mutex<String>,
    loaded: AtomicBool,
    sess: Mutex<Option<ort::session::Session>>,
    load_lock: Mutex<()>,
    rf: Option<Mutex<RfHealth>>,
    /// When the last load failed, the next time a reload may be attempted.
    retry_at: Mutex<Option<std::time::Instant>>,
}

impl OnnxDetector {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self::with_imgsz(path, SIZE)
    }

    /// Igual que `new` con el tamaño de entrada declarado por el modelo.
    pub fn with_imgsz(path: Option<PathBuf>, imgsz: u32) -> Self {
        let path = path.unwrap_or_else(model_path);
        Self {
            rf: is_stretch_model(&path).then(Default::default),
            output: Output::EndToEnd,
            preprocess: None,
            only_class: if is_stretch_model(&path) {
                Some(1)
            } else if path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("megadetector-mit.onnx"))
            {
                Some(ANIMAL_CLASS)
            } else {
                None
            },
            imgsz: imgsz.max(16),
            path,
            available: AtomicBool::new(false),
            reason: Mutex::new("sin cargar".into()),
            provider: Mutex::new(String::new()),
            loaded: AtomicBool::new(false),
            sess: Mutex::new(None),
            load_lock: Mutex::new(()),
            retry_at: Mutex::new(None),
        }
    }

    /// Detector descrito por el manifest: el preproceso (y por tanto el
    /// estirado) viene declarado, no se adivina por el nombre del fichero.
    pub fn from_spec(spec: &ModelSpec, path: PathBuf) -> Self {
        // El manifest filtra y reasigna todas las clases en SafeDetector.
        Self {
            rf: (spec.output_format == OutputFormat::RfDetr).then(Default::default),
            output: box_decoder(spec),
            preprocess: Some(spec.preprocess),
            only_class: None,
            imgsz: spec.imgsz.max(16),
            path,
            available: AtomicBool::new(false),
            reason: Mutex::new("sin cargar".into()),
            provider: Mutex::new(String::new()),
            loaded: AtomicBool::new(false),
            sess: Mutex::new(None),
            load_lock: Mutex::new(()),
            retry_at: Mutex::new(None),
        }
    }

    /// ¿Hay motivo de no disponibilidad? (sin sesión cargada o sin DLL de ort)
    pub(crate) fn unavailable_reason_not_empty(&self) -> bool {
        !self.available.load(Ordering::Relaxed)
    }

    /// ¿Se estira la imagen (RF-DETR) o se hace letterbox?
    fn stretches(&self) -> bool {
        match self.preprocess {
            Some(p) => p.stretches(),
            None => is_stretch_model(&self.path),
        }
    }

    fn rf_plan(&self) -> RfPlan {
        self.rf
            .as_ref()
            .map(|state| crate::sync::lock(state).plan)
            .unwrap_or_default()
    }

    fn rf_late(&self, runtime: Duration) -> bool {
        let Some(state) = &self.rf else { return false };
        let mut health = crate::sync::lock(state);
        if !health.observe(runtime) {
            return false;
        }
        crate::logbuf::warn(
            "detect",
            &format!("rfdetr_deadline_missed next={:?}", health.plan),
        );
        true
    }

    /// The engine to try before the processor.
    fn accelerator(&self) -> Option<&'static str> {
        const COREML: &str = "CoreMLExecutionProvider";
        if cfg!(windows) {
            return (self.rf_plan() != RfPlan::Cpu).then_some("DmlExecutionProvider");
        }
        // CoreML takes half a minute to open RF-DETR and cannot open DeepForest. A model
        // that opened and then failed on an image is loaded again on the processor.
        (cfg!(target_os = "macos")
            && self.rf.is_none()
            && self.output != Output::DeepForest
            && *crate::sync::lock(&self.provider) != COREML)
            .then_some(COREML)
    }

    fn open_session(
        &self,
        env: &ort::environment::Environment,
        accelerated: bool,
    ) -> Result<ort::session::Session, String> {
        let builder = ort::session::Session::builder(env).map_err(|e| e.to_string())?;
        let mut builder = if accelerated && cfg!(windows) {
            let builder = if self.rf_plan() == RfPlan::Unfused {
                builder
                    .with_config_entry("ep.dml.disable_graph_fusion", "1")
                    .map_err(|e| e.to_string())?
            } else {
                builder
            };
            let gpu = ort::ep::DirectML::default().with_performance_preference(
                ort::ep::directml::PerformancePreference::HighPerformance,
            );
            let builder = builder
                .with_intra_threads(1)
                .map_err(|e| e.to_string())?
                .with_intra_op_spinning(false)
                .map_err(|e| e.to_string())?
                .with_parallel_execution(false)
                .map_err(|e| e.to_string())?
                .with_memory_pattern(false)
                .map_err(|e| e.to_string())?;
            let usual = builder
                .clone()
                .with_execution_providers([gpu.build().error_on_failure()])
                .map_err(|e| e.to_string())?;
            #[cfg(windows)]
            let usual = match on_compute_queue(&usual, builder) {
                Ok(own) => own,
                Err(e) => {
                    crate::logbuf::warn("detect", &format!("compute_queue_failed err={e}"));
                    usual
                }
            };
            usual
        } else {
            // Two threads miss every RF-DETR deadline on the Legion. Leave
            // at least half the logical processors for video, controls and UI.
            let threads = if cfg!(windows) && self.rf.is_some() {
                std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 8))
            } else {
                2
            };
            let builder = builder
                .with_intra_threads(threads)
                .map_err(|e| e.to_string())?
                .with_intra_op_spinning(false)
                .map_err(|e| e.to_string())?;
            if accelerated {
                use ort::ep::coreml::{ComputeUnits, ModelFormat};
                // Not the neural engine: it is as fast, but it rounds more and loses boxes
                // that the processor and the graphics card see.
                let gpu = ort::ep::CoreML::default()
                    .with_model_format(ModelFormat::MLProgram)
                    .with_compute_units(ComputeUnits::CPUAndGPU);
                builder
                    .with_execution_providers([gpu.build().error_on_failure()])
                    .map_err(|e| e.to_string())?
            } else {
                builder
            }
        };
        let relabelled = (accelerated && cfg!(windows))
            .then(|| as_opset_21(&self.path))
            .flatten();
        // Two sessions compiling at once on the same iGPU (preload + trial) double the
        // memory spike next to a live Run(): one at a time, like inference.
        let _g = infer_lock().lock().unwrap_or_else(|e| e.into_inner());
        match relabelled {
            Some(model) => builder.commit_from_memory(&model),
            None => builder.commit_from_file(&self.path),
        }
        .map_err(|e| e.to_string())
    }

    /// A failed Run (GPU memory, lost device) marks the session for reload: the next
    /// load() opens it again, trying the accelerator and then the CPU.
    fn run_failed(&self, e: impl std::fmt::Display) -> String {
        self.loaded.store(false, Ordering::Relaxed);
        let msg = e.to_string();
        *crate::sync::lock(&self.reason) = msg.clone();
        *crate::sync::lock(&self.retry_at) =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
        msg
    }

    fn do_load(&self, warmup_runs: usize) -> Result<(), String> {
        if !self.output.emits_boxes() {
            return Err("task_not_decoded_as_boxes".into());
        }
        if !self.path.is_file() {
            return Err(format!("modelo no encontrado: {}", self.path.display()));
        }
        // Release the previous session before compiling and warming the new
        // one: two live DirectML sessions can exhaust the iGPU driver.
        *crate::sync::lock(&self.sess) = None;
        // ONNX Runtime por carga dinámica: la DLL va junto al .exe (o ORT_DYLIB_PATH).
        let env = ort_env()?;
        let warmup = |accelerated: bool| -> Result<ort::session::Session, String> {
            let mut session = self.open_session(&env, accelerated)?;
            let side = self.imgsz as usize;
            let blank = ort::value::Tensor::from_array((
                [1usize, 3, side, side],
                vec![0.0f32; 3 * side * side],
            ))
            .map_err(|e| e.to_string())?;
            for i in 0..warmup_runs {
                let _guard = infer_lock().lock().unwrap_or_else(|e| e.into_inner());
                let start = Instant::now();
                let outputs = session
                    .run(ort::inputs![blank.view()])
                    .map_err(|e| e.to_string())?;
                // Ignore shader compilation, time in the queue and decoding.
                if accelerated && i > 0 && self.rf_late(start.elapsed()) {
                    return Err("RF-DETR exceeded the frame deadline".into());
                }
                if self.output == Output::DeepForest {
                    crown_rows(&outputs)?;
                } else if self.output == Output::Detr {
                    detr_rows(&outputs, side as f32)?;
                } else if self.output == Output::SingleRaw {
                    single::rows(&outputs, 1.)?;
                } else if outputs.len() != 1
                    || !matches!(
                        outputs[0]
                            .try_extract_array::<f32>()
                            .map_err(|e| e.to_string())?
                            .shape(),
                        [1, _, 6] | [_, 6]
                    )
                {
                    return Err("Salida ONNX incompatible".into());
                }
            }
            Ok(session)
        };
        let (sess, provider) = loop {
            let plan = self.rf_plan();
            if let Some(name) = self.accelerator() {
                match warmup(true) {
                    Ok(s) => break (s, name),
                    Err(_) if self.rf_plan() != plan => continue,
                    Err(e) => crate::logbuf::warn(
                        "detect",
                        &format!("accelerator_failed name={name} err={e}"),
                    ),
                }
            }
            break (warmup(false)?, "CPUExecutionProvider");
        };
        *crate::sync::lock(&self.provider) = provider.into();
        *crate::sync::lock(&self.sess) = Some(sess);
        self.available.store(true, Ordering::Relaxed);
        Ok(())
    }
}

/// Entorno ort global (la DLL se carga una sola vez por proceso).
/// Serializa TODAS las inferencias del proceso.
///
/// En iGPU AMD (Radeon 780M de la Legion) dos sesiones DirectML ejecutando
/// `Run()` a la vez tumban el driver: `DXGI_ERROR_DEVICE_REMOVED` con
/// `amdxc64.dll`. Además, con 2+ sesiones en una sola GPU no hay 2× FPS.
/// El mutex es global a propósito: el candado por sesión no basta cuando hay
/// varios modelos residentes (carga bajo demanda / manifest).
fn infer_lock() -> &'static Mutex<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    &LOCK
}

/// A model of opset 22, as one of 21. The new one only gave the operators more types, but
/// DirectML does not know it and leaves every convolution to the processor, ten times slower.
fn as_opset_21(path: &Path) -> Option<Vec<u8>> {
    let at = opset_22(std::fs::File::open(path).ok()?)?;
    let mut model = std::fs::read(path).ok()?;
    *model.get_mut(at)? = 21;
    Some(model)
}

/// Where a model says that it uses opset 22.
fn opset_22(file: impl Read + Seek) -> Option<usize> {
    fn varint(file: &mut impl Read) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let mut byte = [0];
            file.read_exact(&mut byte).ok()?;
            value |= u64::from(byte[0] & 127) << shift;
            if byte[0] < 128 {
                return Some(value);
            }
        }
        None
    }
    let mut file = BufReader::new(file);
    loop {
        // The outermost level of a model only has numbers and lengths with their contents.
        let (key, n) = (varint(&mut file)?, varint(&mut file)?);
        match (key >> 3, key & 7) {
            // opset_import: the default domain, by its empty name or without it, and a version.
            (8, 2) if n == 2 || n == 4 => {
                let mut import = [0; 4];
                let import = &mut import[..n as usize];
                file.read_exact(import).ok()?;
                if matches!(import, [16, 22] | [10, 0, 16, 22]) {
                    return usize::try_from(file.stream_position().ok()? - 1).ok();
                }
            }
            (_, 2) => file.seek_relative(n.try_into().ok()?).ok()?,
            (_, 0) => {}
            _ => return None,
        }
    }
}

/// The minor version of the ONNX Runtime in use: 24 in "1.24.1".
#[cfg(windows)]
fn runtime_minor() -> Option<u32> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let name: Vec<u16> = "onnxruntime.dll\0".encode_utf16().collect();
    // SAFETY: the library never unloads, and every version exports this function with this
    // signature and a table that starts with these two entries.
    let version = unsafe {
        let module = GetModuleHandleW(name.as_ptr());
        if module.is_null() {
            return None;
        }
        let base = GetProcAddress(module, c"OrtGetApiBase".as_ptr().cast())?;
        let base: unsafe extern "system" fn() -> *const ort::sys::OrtApiBase =
            std::mem::transmute(base);
        std::ffi::CStr::from_ptr(((*base()).GetVersionString)())
    };
    version.to_str().ok()?.split('.').nth(1)?.parse().ok()
}

/// `usual` runs DirectML on the graphics queue, where the video, the page and the desktop
/// wait while it looks at each image. On a compute queue of its own it works beside them.
#[cfg(windows)]
fn on_compute_queue(
    usual: &ort::session::builder::SessionBuilder,
    mut builder: ort::session::builder::SessionBuilder,
) -> Result<ort::session::builder::SessionBuilder, String> {
    use ort::ep::directml::{api, DMLSessionBuilderExt};
    use ort::AsPointer;
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D12::{
        ID3D12CommandQueue, ID3D12Device, D3D12_COMMAND_LIST_TYPE_COMPUTE,
        D3D12_COMMAND_QUEUE_DESC, D3D12_COMMAND_QUEUE_FLAG_DISABLE_GPU_TIMEOUT,
    };
    // Before 1.24 the table ends without the two calls below: asking would crash the app.
    if runtime_minor().is_none_or(|minor| minor < 24) {
        return Err("needs ONNX Runtime 1.24".into());
    }
    let (Some(api), Some(dml), Some(queue)) =
        (api(), usual.dml_device(), usual.d3d_command_queue())
    else {
        return Err("no DirectML".into());
    };
    let dml = dml.map_err(|e| e.to_string())?;
    let queue = queue.map_err(|e| e.to_string())?.cast();
    // SAFETY: `usual` owns both objects and outlives their use here; `builder` takes a
    // reference of its own to the device and to the new queue.
    unsafe {
        let queue = ID3D12CommandQueue::from_raw_borrowed(&queue).ok_or("no queue")?;
        let mut device: Option<ID3D12Device> = None;
        queue.GetDevice(&mut device).map_err(|e| e.to_string())?;
        let own: ID3D12CommandQueue = device
            .ok_or("no device")?
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_COMPUTE,
                Flags: D3D12_COMMAND_QUEUE_FLAG_DISABLE_GPU_TIMEOUT,
                ..Default::default()
            })
            .map_err(|e| e.to_string())?;
        ort::Error::result_from_status((api.SessionOptionsAppendExecutionProvider_DML1)(
            builder.ptr_mut(),
            dml.cast(),
            own.as_raw(),
        ))
        .map_err(|e| e.to_string())?;
    }
    Ok(builder)
}

/// Load the runtime even on a fresh install with no model weights yet.
pub fn runtime_check() -> Result<(), String> {
    ort_env().map(|_| ())
}

fn ort_env() -> Result<Arc<ort::environment::Environment>, String> {
    static ENV: std::sync::OnceLock<Result<Arc<ort::environment::Environment>, String>> =
        std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let dylib = if cfg!(windows) {
            exe_dir.join("onnxruntime.dll")
        } else {
            exe_dir.join("libonnxruntime.dylib")
        };
        let chosen = std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from);
        let downloaded = if chosen.is_none() { gpu::load() } else { None };
        let _ = gpu::RUNS.set(downloaded.is_some());
        let env = downloaded
            .map_or_else(|| ort::init_from(chosen.unwrap_or(dylib)), Ok)
            .map_err(|e| format!("onnxruntime no carga: {e}"))?
            .with_name("cometa")
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(env))
    })
    .clone()
}

fn crown_rows(output: &ort::session::SessionOutputs<'_>) -> Result<Vec<f32>, String> {
    if output.len() != 2 {
        return Err("DeepForest · faltan cajas o scores".into());
    }
    let boxes = output[0]
        .try_extract_array::<f32>()
        .map_err(|e| e.to_string())?;
    let scores = output[1]
        .try_extract_array::<f32>()
        .map_err(|e| e.to_string())?;
    if scores.ndim() != 1 || boxes.shape() != [scores.len(), 4] {
        return Err("DeepForest · dimensiones incompatibles".into());
    }
    let mut rows = Vec::with_capacity(scores.len() * 6);
    for (b, &score) in boxes.outer_iter().zip(scores.iter()) {
        if score.is_finite() && b.iter().all(|v| v.is_finite()) {
            rows.extend(b.iter().copied());
            rows.extend([score, 0.]);
        }
    }
    Ok(rows)
}

fn detr_rows(output: &ort::session::SessionOutputs<'_>, side: f32) -> Result<Vec<f32>, String> {
    let (Some(logits), Some(boxes)) = (output.get("logits"), output.get("pred_boxes")) else {
        return Err("Salida ONNX incompatible · faltan logits o pred_boxes".into());
    };
    let logits = logits
        .try_extract_array::<f32>()
        .map_err(|e| e.to_string())?;
    let boxes = boxes
        .try_extract_array::<f32>()
        .map_err(|e| e.to_string())?;
    let &[1, n, classes] = logits.shape() else {
        return Err("Salida ONNX incompatible · logits".into());
    };
    if boxes.shape() != [1, n, 4] || classes == 0 {
        return Err("Salida ONNX incompatible · pred_boxes".into());
    }
    let logits: Vec<f32> = logits.iter().copied().collect();
    let boxes: Vec<f32> = boxes.iter().copied().collect();
    Ok(detr_decode(&logits, &boxes, classes, side))
}

/// One query per row: sigmoid of the best class logit and the normalised
/// cx, cy, w, h box scaled to the stretched input. Same rows as `postprocess_stretch`.
/// Two queries can describe one animal with two classes (horse and cow): the
/// weaker of two boxes that almost coincide is dropped.
pub fn detr_decode(logits: &[f32], boxes: &[f32], classes: usize, side: f32) -> Vec<f32> {
    let mut found: Vec<[f32; 6]> = Vec::new();
    for (scores, b) in logits.chunks_exact(classes).zip(boxes.as_chunks::<4>().0) {
        let Some((class, best)) = scores
            .iter()
            .copied()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))
        else {
            continue;
        };
        let score = 1. / (1. + (-best).exp());
        // 0.05 is the lowest threshold the settings allow.
        if score.is_nan() || score < 0.05 || !b.iter().all(|v| v.is_finite()) {
            continue;
        }
        let [cx, cy, w, h] = *b;
        found.push([
            (cx - w / 2.) * side,
            (cy - h / 2.) * side,
            (cx + w / 2.) * side,
            (cy + h / 2.) * side,
            score,
            class as f32,
        ]);
    }
    found.sort_by(|a, b| b[4].total_cmp(&a[4]));
    let overlap = |a: &[f32; 6], b: &[f32; 6]| {
        let i =
            (a[2].min(b[2]) - a[0].max(b[0])).max(0.) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.);
        let union = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - i;
        union > 0. && i / union > 0.8
    };
    let mut rows: Vec<[f32; 6]> = Vec::with_capacity(found.len());
    for r in found {
        if !rows.iter().any(|k| overlap(k, &r)) {
            rows.push(r);
        }
    }
    rows.concat()
}

impl OnnxDetector {
    fn load_for_benchmark(&mut self) -> bool {
        let ready = self.load_with_warmup(WARMUP_RUNS);
        // Keep every timed sample on the provider chosen during warm-up.
        // Benchmarks report misses instead of scheduling live reloads.
        if ready {
            self.rf = None;
        }
        ready
    }

    fn load_with_warmup(&self, runs: usize) -> bool {
        let _guard = crate::sync::lock(&self.load_lock);
        if self.loaded.swap(true, Ordering::Relaxed) && self.available.load(Ordering::Relaxed) {
            return true; // reactivar la detección no vuelve a cargar ni a calentar
        }
        match self.do_load(runs) {
            Ok(()) => {
                *crate::sync::lock(&self.reason) = String::new();
                *crate::sync::lock(&self.retry_at) = None;
                crate::logbuf::info(
                    "detect",
                    &format!(
                        "model_loaded path=\"{}\" provider={} imgsz={}",
                        self.path.display(),
                        crate::sync::lock(&self.provider),
                        self.imgsz
                    ),
                );
                true
            }
            Err(e) => {
                self.available.store(false, Ordering::Relaxed);
                crate::logbuf::warn(
                    "detect",
                    &format!(
                        "model_load_failed path=\"{}\" err=\"{e}\"",
                        self.path.display()
                    ),
                );
                *crate::sync::lock(&self.reason) = e;
                // Retry a failed load after a short pause instead of giving up
                // until the app restarts (a transient GPU reset is recoverable).
                *crate::sync::lock(&self.retry_at) =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                false
            }
        }
    }
}

impl Detector for OnnxDetector {
    fn load(&self) -> bool {
        self.load_with_warmup(1)
    }

    fn retry_due(&self) -> bool {
        crate::sync::lock(&self.retry_at).is_none_or(|t| std::time::Instant::now() >= t)
    }

    fn reason(&self) -> String {
        crate::sync::lock(&self.reason).clone()
    }

    fn provider(&self) -> String {
        crate::sync::lock(&self.provider).clone()
    }

    fn detect(&self, data: &[u8], w: u32, h: u32, conf: f64) -> Result<Vec<Box>, String> {
        if !self.output.emits_boxes() {
            return Err("task_not_decoded_as_boxes".into());
        }
        // El tamaño de entrada es el que declare el modelo (imgsz), no 640 fijo.
        let sz = self.imgsz.max(16) as usize;
        if self.stretches() {
            let (x, sx, sy) = preprocess_stretch_sized(data, w, h, self.imgsz);
            let tensor = ort::value::Tensor::from_array(([1usize, 3, sz, sz], x))
                .map_err(|e| e.to_string())?;
            let mut guard = crate::sync::lock(&self.sess);
            let Some(sess) = guard.as_mut() else {
                return Err("detector sin cargar".into());
            };
            let outputs = {
                // DirectML en iGPU AMD: dos Run() concurrentes tumban el driver.
                let _g = infer_lock().lock().unwrap_or_else(|e| e.into_inner());
                let start = Instant::now();
                let result = sess
                    .run(ort::inputs![tensor.view()])
                    .map_err(|e| self.run_failed(e))?;
                let elapsed = start.elapsed();
                if self.rf.is_some()
                    && *crate::sync::lock(&self.provider) == "DmlExecutionProvider"
                    && self.rf_late(elapsed)
                {
                    // The worker reloads before reading the next frame.
                    self.loaded.store(false, Ordering::Relaxed);
                }
                result
            };
            let flat = if self.output == Output::DeepForest {
                crown_rows(&outputs)?
            } else if self.output == Output::Detr {
                detr_rows(&outputs, self.imgsz as f32)?
            } else {
                outputs[0]
                    .try_extract_array::<f32>()
                    .map_err(|e| e.to_string())?
                    .iter()
                    .copied()
                    .collect()
            };
            return Ok(postprocess_stretch(
                &flat,
                sx,
                sy,
                w,
                h,
                conf,
                self.only_class,
            ));
        }
        let (x, r, dw, dh) = preprocess_sized(data, w, h, self.imgsz);
        let tensor =
            ort::value::Tensor::from_array(([1usize, 3, sz, sz], x)).map_err(|e| e.to_string())?;
        let mut guard = crate::sync::lock(&self.sess);
        let Some(sess) = guard.as_mut() else {
            return Err("detector sin cargar".into());
        };
        let outputs = {
            let _g = infer_lock().lock().unwrap_or_else(|e| e.into_inner());
            sess.run(ort::inputs![tensor.view()])
                .map_err(|e| self.run_failed(e))?
        };
        let flat = if self.output == Output::SingleRaw {
            single::rows(&outputs, conf)?
        } else {
            outputs[0]
                .try_extract_array::<f32>()
                .map_err(|e| e.to_string())?
                .iter()
                .copied()
                .collect()
        };
        Ok(postprocess(&flat, r, dw, dh, w, h, conf, self.only_class))
    }
}

/// Una o dos cajas sintéticas que se mueven despacio, para revisar el HUD en --demo.
pub struct FakeDetector {
    base: Instant,
}

impl Default for FakeDetector {
    fn default() -> Self {
        Self {
            base: Instant::now(),
        }
    }
}

impl Detector for FakeDetector {
    fn load(&self) -> bool {
        true
    }
    fn reason(&self) -> String {
        String::new()
    }
    fn provider(&self) -> String {
        "fake".into()
    }
    fn detect(&self, _data: &[u8], w: u32, h: u32, _conf: f64) -> Result<Vec<Box>, String> {
        let t = self.base.elapsed().as_secs_f64();
        let (bw, bh) = (w as f64 * 0.12, h as f64 * 0.15);
        // La demo enseña fauna: etiqueta «animal» si el modo la tiene (Vigilancia
        // la pone segunda), si no la primera clase del modo.
        let class = DetectorClasses::shared()
            .iter()
            .position(|c| c == "animal")
            .unwrap_or(0) as f64;
        let mut boxes = Vec::new();
        for (i, (ph, sp)) in [(0.0f64, 0.3f64), (2.0, 0.2)].into_iter().enumerate() {
            if i == 1 && ((t / 8.0) as u64) % 2 == 1 {
                continue; // la segunda aparece a ratos
            }
            let cx = w as f64 * (0.5 + 0.3 * (t * sp + ph).sin());
            let cy = h as f64 * (0.5 + 0.2 * (t * sp * 0.7 + ph).cos());
            boxes.push([
                cx - bw / 2.0,
                cy - bh / 2.0,
                cx + bw / 2.0,
                cy + bh / 2.0,
                0.8 - 0.1 * i as f64,
                class,
            ]);
        }
        Ok(boxes)
    }
}

/// Latest frame in a slot, without copying pixels. Safe from any thread.
pub fn latest_frame(slot: &FrameSlot) -> Option<Arc<crate::video::RgbFrame>> {
    crate::sync::lock(slot)
        .as_ref()
        .map(|(frame, _)| frame.clone())
}

/// Frame vigente: (rgb24, w, h). Se llama en cada ciclo; nunca se cachea.
pub type FrameProvider = Arc<dyn Fn() -> Option<(Arc<Vec<u8>>, u32, u32)> + Send + Sync>;
/// Posición GPS (lat, lon) si hay fix; None si no.
pub type PositionProvider = Arc<dyn Fn() -> Option<(f64, f64)> + Send + Sync>;

/// One lock publishes both the displayed frame and its own measurements.
pub type FrameSlot = Arc<Mutex<Option<(Arc<crate::video::RgbFrame>, FrameMetadata)>>>;

#[derive(Clone)]
enum FrameSource {
    Legacy(FrameProvider),
    Captured(FrameSlot),
}

#[derive(Clone, Debug)]
struct Latest {
    boxes: Vec<Box>,
    ts: f64,
    fps: f64,
}

/// Hilo de detección: sin cola (siempre el frame vigente) y degradación tras 5 fallos.
pub struct DetectionWorker {
    /// Uno o varios modelos. Con varios, las cajas se suman en el mismo lienzo.
    detectors: Mutex<Vec<Arc<dyn Detector>>>,
    frame_provider: FrameSource,
    last_capture: Mutex<std::sync::Weak<crate::video::RgbFrame>>,
    position_provider: Option<PositionProvider>,
    pub conf: Mutex<f64>,
    hz: Mutex<f64>,
    tracker: Arc<Mutex<EncounterTracker>>,
    events: std::sync::mpsc::Sender<EncounterEvent>,
    late: AtomicU64,
    seq: AtomicU64,
    latest: Mutex<Option<Latest>>,
    latest_result: Mutex<Option<DetectionResult>>,
    frame_wh: Mutex<(u32, u32)>,
    available: AtomicBool,
    reason: Mutex<String>,
    stop_flag: Arc<AtomicBool>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl DetectionWorker {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        detectors: Vec<Arc<dyn Detector>>,
        frame_provider: FrameProvider,
        hz: f64,
        conf: f64,
        tracker: Arc<Mutex<EncounterTracker>>,
        events: std::sync::mpsc::Sender<EncounterEvent>,
        position_provider: Option<PositionProvider>,
        stop_flag: Arc<AtomicBool>,
    ) -> Arc<Self> {
        Self::from_source(
            detectors,
            FrameSource::Legacy(frame_provider),
            hz,
            conf,
            tracker,
            events,
            position_provider,
            stop_flag,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn from_source(
        detectors: Vec<Arc<dyn Detector>>,
        frame_provider: FrameSource,
        hz: f64,
        conf: f64,
        tracker: Arc<Mutex<EncounterTracker>>,
        events: std::sync::mpsc::Sender<EncounterEvent>,
        position_provider: Option<PositionProvider>,
        stop_flag: Arc<AtomicBool>,
    ) -> Arc<Self> {
        Arc::new(Self {
            detectors: Mutex::new(detectors),
            frame_provider,
            last_capture: Mutex::new(std::sync::Weak::new()),
            position_provider,
            conf: Mutex::new(conf),
            hz: Mutex::new(hz),
            tracker,
            events,
            late: AtomicU64::new(0),
            seq: AtomicU64::new(0),
            latest: Mutex::new(None),
            latest_result: Mutex::new(None),
            frame_wh: Mutex::new((0, 0)),
            available: AtomicBool::new(true),
            reason: Mutex::new(String::new()),
            stop_flag,
            thread: Mutex::new(None),
        })
    }

    pub fn start(self: &Arc<Self>, base: Instant) {
        let w = self.clone();
        let mut guard = crate::sync::lock(&self.thread);
        if guard.is_some() {
            return;
        }
        match std::thread::Builder::new()
            .name("cometa-detect".into())
            .spawn(move || w.run(base))
        {
            Ok(handle) => *guard = Some(handle),
            Err(e) => {
                eprintln!("[det] no se pudo arrancar el hilo de inferencia: {e}");
                self.fail(format!("no se pudo arrancar la detección: {e}"));
            }
        }
    }

    /// Espera a que el hilo de inferencia termine (evita acumular hilos).
    pub fn join(&self) {
        let t = crate::sync::lock(&self.thread).take();
        if let Some(t) = t {
            let _ = t.join();
        }
    }

    pub fn latest(&self) -> (Vec<Box>, f64, f64) {
        match &*crate::sync::lock(&self.latest) {
            Some(l) => (l.boxes.clone(), l.ts, l.fps),
            None => (Vec::new(), 0.0, 0.0),
        }
    }

    pub fn latest_result(&self) -> Option<DetectionResult> {
        crate::sync::lock(&self.latest_result).clone()
    }

    pub fn frame_wh(&self) -> (u32, u32) {
        *crate::sync::lock(&self.frame_wh)
    }

    pub fn unavailable_reason(&self) -> String {
        if self.available.load(Ordering::Relaxed) {
            String::new()
        } else {
            crate::sync::lock(&self.reason).clone()
        }
    }

    fn fail(&self, reason: String) {
        self.available.store(false, Ordering::Relaxed);
        *crate::sync::lock(&self.reason) = reason;
        *crate::sync::lock(&self.latest) = None;
        *crate::sync::lock(&self.latest_result) = None;
    }

    fn pause(&self) {
        let end = Instant::now() + std::time::Duration::from_secs(5);
        while !self.stop_flag.load(Ordering::Relaxed) && Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn run(self: Arc<Self>, base: Instant) {
        let modelos = crate::sync::lock(&self.detectors).clone();
        let mut fps = 0.0f64;
        let mut last_done: Option<Instant> = None;
        let mut errors = 0u32;
        while !self.stop_flag.load(Ordering::Relaxed) {
            let mut cargados = 0;
            for d in &modelos {
                // Turned off while a big model compiles: do not start the next one.
                if self.stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                if d.retry_due() {
                    cargados += usize::from(d.load());
                }
            }
            if cargados == 0 {
                let why = modelos
                    .iter()
                    .map(|d| d.reason())
                    .find(|r| !r.is_empty())
                    .unwrap_or_else(|| "sin modelos".into());
                self.fail(why);
                // Keep the worker alive: retry the load after a bounded pause.
                self.pause();
                continue;
            }
            let t0 = Instant::now();
            match self.cycle(base) {
                Ok(did) => {
                    if did {
                        self.available.store(true, Ordering::Relaxed);
                        *crate::sync::lock(&self.reason) = String::new();
                        errors = 0; // solo un frame detectado corta la racha
                        if let Some(prev) = last_done {
                            let inst = 1.0 / t0.duration_since(prev).as_secs_f64().max(1e-6);
                            fps = if fps == 0.0 {
                                inst
                            } else {
                                0.8 * fps + 0.2 * inst
                            };
                        }
                        last_done = Some(t0);
                        if let Some(l) = crate::sync::lock(&self.latest).as_mut() {
                            l.fps = fps;
                        }
                    }
                }
                Err(e) => {
                    errors += 1;
                    if errors >= MAX_ERRORS {
                        self.fail(e);
                        errors = 0;
                        self.pause();
                        continue;
                    }
                }
            }
            let elapsed = t0.elapsed().as_secs_f64();
            let wait = (1.0 / *crate::sync::lock(&self.hz) - elapsed).max(0.0);
            if wait > 0.0 {
                std::thread::sleep(Duration::from_secs_f64(wait));
            }
        }
    }

    /// Un ciclo: detecta el frame vigente y publica. Devuelve si hubo inferencia.
    fn cycle(&self, base: Instant) -> Result<bool, String> {
        let (data, w, h, metadata) = match &self.frame_provider {
            FrameSource::Captured(slot) => {
                // Release the UI lock before copying pixels or running inference.
                let Some((frame, metadata)) = crate::sync::lock(slot).clone() else {
                    return Ok(false);
                };
                // The worker can run faster than the camera. One captured
                // image is one observation even if the decoder has stalled.
                // Weak identity neither retains pixels nor rejects identical
                // imagery delivered by a new capture.
                let current = Arc::downgrade(&frame);
                let mut last = crate::sync::lock(&self.last_capture);
                if current.ptr_eq(&last) {
                    return Ok(false);
                }
                *last = current;
                drop(last);
                if !fresh_capture(metadata.captured_at, Instant::now()) {
                    self.late.fetch_add(1, Ordering::Relaxed);
                    return Ok(false);
                }
                (
                    Arc::new(frame.rgb.to_vec()),
                    frame.width,
                    frame.height,
                    metadata,
                )
            }
            FrameSource::Legacy(provider) => {
                let Some((rgb, w, h)) = provider() else {
                    return Ok(false);
                };
                let metadata = FrameMetadata {
                    pos: self.position_provider.as_ref().and_then(|p| p()),
                    height_m: None,
                    captured_at: std::time::Instant::now(),
                    received_at: std::time::SystemTime::now(),
                };
                (rgb, w, h, metadata)
            }
        };
        let conf = *crate::sync::lock(&self.conf);
        // Varios modelos a la vez: sus cajas se SUMAN en el mismo lienzo. Cada
        // clase conserva su índice global (DetectorClasses), así que el filtro
        // por modo y los colores siguen funcionando igual.
        let modelos = crate::sync::lock(&self.detectors).clone();
        let mut boxes = Vec::new();
        let mut votes = Vec::new();
        let mut ran = false;
        let mut attempted = false;
        for det in modelos.iter() {
            if !det.retry_due() {
                continue;
            }
            attempted = true;
            // Idempotent when healthy; reopens the session after a failed Run.
            if !det.load() {
                continue;
            }
            match det.detect(&data, w, h, conf) {
                Ok(mut b) => {
                    ran = true;
                    votes.extend(b.iter().map(|detection| det.vote(detection, &data, w, h)));
                    boxes.append(&mut b)
                }
                // Un modelo roto no puede tumbar a los demás.
                Err(_) => continue,
            }
        }
        if !ran {
            if !attempted {
                // Every detector is waiting for its retry backoff; not an error.
                return Ok(false);
            }
            return Err("fallaron todos los motores de visión".into());
        }
        if self.stop_flag.load(Ordering::Relaxed) {
            return Ok(false);
        }
        if !fresh_capture(metadata.captured_at, Instant::now()) {
            self.late.fetch_add(1, Ordering::Relaxed);
            return Ok(false); // A stopped or late inference cannot vote for a new alert.
        }
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let now = base.elapsed().as_secs_f64();
        let mut confirmed = BTreeSet::new();
        if let Ok(mut tracker) = self.tracker.lock() {
            // Checked again under the lock: apply(false) resets the tracker after
            // raising the flag, and the join no longer waits for this thread.
            if self.stop_flag.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let (ev, cf) =
                tracker.update_frame(seq, &boxes, &votes, metadata, data.clone(), w, h, now);
            for event in ev {
                let _ = self.events.send(event);
            }
            confirmed = cf;
        }
        let mut latest = crate::sync::lock(&self.latest);
        let fps = latest.as_ref().map_or(0.0, |l| l.fps);
        *latest = Some(Latest {
            boxes: boxes.clone(),
            ts: now,
            fps,
        });
        drop(latest);
        *crate::sync::lock(&self.latest_result) = Some(DetectionResult {
            sampled_at: metadata.captured_at,
            seq,
            boxes,
            confirmed,
            ts: now,
            ips: 0.0,
            rgb: data,
            w,
            h,
        });
        *crate::sync::lock(&self.frame_wh) = (w, h);
        Ok(true)
    }
}

/// Une el ajuste «detect» con el hilo: crea/para el DetectionWorker y lo lee la UI.
pub struct DetectionService {
    provider: FrameSource,
    /// Modelos activos. El worker recibe una copia y los suma por frame.
    detectors: Mutex<Vec<Arc<dyn Detector>>>,
    hz: Mutex<f64>,
    worker: Mutex<Option<Arc<DetectionWorker>>>,
    loaders: Mutex<Vec<std::thread::JoinHandle<()>>>,
    /// Flag del worker actual (uno nuevo por arranque).
    stop_flag: Mutex<Option<Arc<AtomicBool>>>,
    pub tracker: Arc<Mutex<EncounterTracker>>,
    events_tx: std::sync::mpsc::Sender<EncounterEvent>,
    pub events_rx: Mutex<std::sync::mpsc::Receiver<EncounterEvent>>,
    pub position_provider: Mutex<Option<PositionProvider>>,
    base: Instant,
}

impl DetectionService {
    pub fn new(provider: FrameProvider, detectors: Vec<Arc<dyn Detector>>) -> Self {
        Self::from_source(FrameSource::Legacy(provider), detectors)
    }

    pub fn with_frame_slot(slot: FrameSlot, detectors: Vec<Arc<dyn Detector>>) -> Self {
        Self::from_source(FrameSource::Captured(slot), detectors)
    }

    fn from_source(provider: FrameSource, detectors: Vec<Arc<dyn Detector>>) -> Self {
        let (events_tx, events_rx) = std::sync::mpsc::channel();
        Self {
            provider,
            detectors: Mutex::new(detectors),
            hz: Mutex::new(RATE_HZ),
            worker: Mutex::new(None),
            loaders: Mutex::new(Vec::new()),
            stop_flag: Mutex::new(None),
            tracker: Arc::new(Mutex::new(EncounterTracker::new())),
            events_tx,
            events_rx: Mutex::new(events_rx),
            position_provider: Mutex::new(None),
            base: Instant::now(),
        }
    }

    /// Instala la lista de modelos. El llamante debe haber parado el worker
    /// antes (`apply(false)`), porque DirectML no admite dos sesiones vivas.
    pub fn set_detectors(&self, detectors: Vec<Arc<dyn Detector>>) {
        let mut slot = crate::sync::lock(&self.detectors);
        *slot = detectors;
    }

    /// Nombres de los modelos activos, para el badge del HUD.
    pub fn status(&self) -> Vec<(String, String)> {
        crate::sync::lock(&self.detectors)
            .iter()
            .map(|d| (d.provider(), d.reason()))
            .collect()
    }
    pub fn detector_names(&self) -> Vec<String> {
        crate::sync::lock(&self.detectors)
            .iter()
            .map(|d| d.provider())
            .collect()
    }

    /// Warm an explicit selection. Do not retain obsolete queued models.
    pub fn preload(self: &Arc<Self>) {
        let all: Vec<_> = crate::sync::lock(&self.detectors)
            .iter()
            .map(Arc::downgrade)
            .collect();
        if all.is_empty() {
            return;
        }
        let mut jobs = crate::sync::lock(&self.loaders);
        jobs.retain(|job| !job.is_finished());
        if let Ok(job) = std::thread::Builder::new()
            .name("cometa-detect-preload".into())
            .spawn(move || {
                for d in all.into_iter().filter_map(|detector| detector.upgrade()) {
                    d.load();
                }
            })
        {
            jobs.push(job);
        }
    }

    /// Images a second to look at, at most. A running model keeps going at the new pace.
    pub fn set_rate(&self, hz: f64) {
        *crate::sync::lock(&self.hz) = hz;
        if let Some(w) = crate::sync::lock(&self.worker).as_ref() {
            *crate::sync::lock(&w.hz) = hz;
        }
    }

    pub fn apply(&self, on: bool, conf: f64) {
        let mut guard = crate::sync::lock(&self.worker);
        match (on, guard.is_some()) {
            (true, false) => {
                // Flag NUEVO por worker: con uno compartido, un stop seguido de
                // start dejaba al hilo viejo girando para siempre (apply(false)
                // + apply(true) al cambiar de modelo acumulaba inferencias).
                let flag = Arc::new(AtomicBool::new(false));
                *crate::sync::lock(&self.stop_flag) = Some(flag.clone());
                let position = crate::sync::lock(&self.position_provider).clone();
                let w = DetectionWorker::from_source(
                    crate::sync::lock(&self.detectors).clone(),
                    self.provider.clone(),
                    *crate::sync::lock(&self.hz),
                    conf,
                    self.tracker.clone(),
                    self.events_tx.clone(),
                    position,
                    flag,
                );
                w.start(self.base);
                *guard = Some(w);
            }
            (false, true) => {
                // Parar: primero el flag del worker actual. The join goes to its own
                // thread: a worker still compiling a DirectML model would freeze the UI
                // for seconds. load_lock/infer_lock already serialise the detectors, and
                // each worker has its own flag, so a new worker can start right away.
                if let Some(f) = crate::sync::lock(&self.stop_flag).as_ref() {
                    f.store(true, Ordering::Relaxed);
                }
                if let Some(w) = guard.take() {
                    let _ = std::thread::Builder::new()
                        .name("cometa-detect-join".into())
                        .spawn(move || w.join());
                }
                // The worker checks its flag under this lock, so nothing stale lands here.
                *crate::sync::lock(&self.tracker) = EncounterTracker::new();
                // No sighting from the previous source/model may cross a reset.
                self.drain_events();
            }
            _ => {}
        }
        if let Some(w) = guard.as_ref() {
            *crate::sync::lock(&w.conf) = conf;
        }
    }

    pub fn late_frames(&self) -> u64 {
        crate::sync::lock(&self.worker)
            .as_ref()
            .map_or(0, |w| w.late.load(Ordering::Relaxed))
    }

    pub fn latest(&self) -> (Vec<Box>, f64, f64) {
        match crate::sync::lock(&self.worker).as_ref() {
            Some(w) => w.latest(),
            None => (Vec::new(), 0.0, 0.0),
        }
    }

    pub fn latest_result(&self) -> Option<DetectionResult> {
        crate::sync::lock(&self.worker)
            .as_ref()
            .and_then(|w| w.latest_result())
    }

    pub fn frame_wh(&self) -> (u32, u32) {
        crate::sync::lock(&self.worker)
            .as_ref()
            .map(|w| w.frame_wh())
            .unwrap_or((0, 0))
    }

    pub fn unavailable_reason(&self) -> String {
        crate::sync::lock(&self.worker)
            .as_ref()
            .map(|w| w.unavailable_reason())
            .unwrap_or_default()
    }

    pub fn stop(&self) {
        if let Some(f) = crate::sync::lock(&self.stop_flag).as_ref() {
            f.store(true, Ordering::Relaxed);
        }
        let w = crate::sync::lock(&self.worker).take();
        if let Some(w) = w {
            w.join(); // el hilo termina antes de que otro toque el detector
        }
    }

    pub fn drain_events(&self) -> Vec<EncounterEvent> {
        let mut out = Vec::new();
        if let Ok(rx) = self.events_rx.lock() {
            while let Ok(e) = rx.try_recv() {
                out.push(e);
            }
        }
        out
    }
}

impl Drop for DetectionService {
    fn drop(&mut self) {
        // The dynamic runtime must outlive both inference and model warm-up.
        self.stop();
        for job in self
            .loaders
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = job.join();
        }
    }
}

/// Una inferencia de este modelo sobre un frame sintético.
fn blank_frame(entry: &Discovered) -> Result<String, String> {
    let det = OnnxDetector::from_spec(&entry.spec, entry.path.clone());
    if !det.load() {
        return Err(det.reason());
    }
    let frame = vec![0u8; 1920 * 1080 * 3];
    let t0 = Instant::now();
    det.detect(&frame, 1920, 1080, 0.25)?;
    Ok(format!(
        "det {} {:.0} ms",
        det.provider(),
        t0.elapsed().as_secs_f64() * 1000.0
    ))
}

/// La del modelo por defecto, para `--selftest`; nunca falla el dev sin modelo.
pub fn selftest_line() -> String {
    let catalog = Catalog::load();
    let Some(entry) = catalog.default() else {
        return "det no disponible (sin modelo compatible instalado)".into();
    };
    blank_frame(entry).unwrap_or_else(|e| format!("det no disponible ({e})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_votes_follow_the_model_and_remapped_class_not_the_box_position() {
        let catalog = manifest::builtin_manifest();
        let mut classes = vec!["animal".into(), "fuego".into()];
        let mut engine = |id: &str| {
            let spec = catalog.models.iter().find(|m| m.id == id).unwrap();
            SafeDetector::configured(spec, PathBuf::new(), DetectMode::Fire, &mut classes)
        };
        let fire = engine("forest-fire");
        let nano = engine("forest-smoke-nano");
        assert_eq!(classes, ["animal", "fuego", "humo"]);
        let dark = [18; 32 * 32 * 3];
        let b = |score, class| [0., 0., 32., 32., score, class];
        assert_eq!(fire.vote(&b(0.59, 2.), &dark, 32, 32), Vote::Provisional);
        assert_eq!(fire.vote(&b(0.60, 2.), &dark, 32, 32), Vote::Smoke);
        assert_eq!(nano.vote(&b(0.60, 2.), &dark, 32, 32), Vote::Provisional);
        assert_eq!(nano.vote(&b(0.68, 2.), &dark, 32, 32), Vote::Smoke);
        assert_eq!(fire.vote(&b(0.25, 1.), &dark, 32, 32), Vote::Standard);
        assert_eq!(fire.vote(&b(0.25, 0.), &dark, 32, 32), Vote::Standard);
    }

    #[test]
    fn weak_smoke_needs_diffuse_evidence_inside_its_own_box() {
        let mut rgb = vec![0; 64 * 32 * 3];
        let left = [-1., -1., 32., 32., 0.3, 0.];
        let right = [32., 0., 64., 32., 0.3, 0.];
        for (i, pixel) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            if i % 64 < 32 {
                pixel.fill(150 + (i % 64) as u8 * 2);
            } else {
                pixel.fill(220);
            }
        }
        assert!(diffuse_plume(&rgb, 64, 32, &left));
        assert!(!diffuse_plume(&rgb, 64, 32, &right));
        for pixel in rgb.as_chunks_mut::<3>().0 {
            pixel[0] = 30;
        }
        assert!(!diffuse_plume(&rgb, 64, 32, &left));
        assert!(!diffuse_plume(&rgb[..16], 64, 32, &left));
        assert!(!diffuse_plume(&rgb, u32::MAX, u32::MAX, &left));
        assert!(!diffuse_plume(&rgb, 64, 32, &[f64::NAN; 6]));
    }

    #[test]
    fn preprocessing_borrows_the_frame_and_keeps_the_same_numbers() {
        let (w, h) = (96u32, 54u32);
        let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 7 % 251) as u8).collect();
        // Reference: the old path that copied the whole frame first.
        let img = image::RgbImage::from_raw(w, h, rgb.clone()).unwrap();
        let want = image::imageops::resize(&img, 64, 36, image::imageops::FilterType::Triangle);
        let (got, _, dw, dh) = preprocess_sized(&rgb, w, h, 64);
        assert_eq!((dw, dh), (0, 14));
        let plane = 64 * 64;
        for y in 0..36usize {
            for x in 0..64usize {
                let px = want.get_pixel(x as u32, y as u32);
                let at = (y + 14) * 64 + x;
                for c in 0..3 {
                    assert_eq!(got[c * plane + at], px[c] as f32 / 255.0);
                }
            }
        }
        // Too few bytes, or no width or height, is a black image and never a panic.
        for (w, h) in [(w, h), (0, h), (w, 0), (0, 0)] {
            let (x, _, _, _) = preprocess_sized(&rgb[..10], w, h, 64);
            assert_eq!(x.len(), 64 * 64 * 3);
            assert!(x.iter().all(|v| [0., 114. / 255.].contains(v)) && x.contains(&0.));
            let (x, _, _) = preprocess_stretch_sized(&rgb[..10], w, h, 32);
            assert_eq!(x, vec![0.; 32 * 32 * 3]);
        }
    }

    #[test]
    fn latest_frame_shares_the_published_arc() {
        let frame = Arc::new(crate::video::RgbFrame {
            rgb: vec![5; 12].into(),
            width: 2,
            height: 2,
        });
        let meta = FrameMetadata {
            pos: None,
            height_m: None,
            captured_at: Instant::now(),
            received_at: std::time::SystemTime::now(),
        };
        let slot: FrameSlot = Arc::new(Mutex::new(Some((frame.clone(), meta))));
        assert!(Arc::ptr_eq(&latest_frame(&slot).unwrap(), &frame));
        *slot.lock().unwrap() = None;
        assert!(latest_frame(&slot).is_none());
    }

    #[test]
    fn preprocess_letterboxes_and_normalizes() {
        // 2×1 rojo puro: el canvas queda con padding 114 y el rojo en el centro.
        let rgb = [255u8, 0, 0, 255, 0, 0];
        let (x, r, dw, dh) = preprocess_sized(&rgb, 2, 1, SIZE);
        assert_eq!(x.len(), (3 * SIZE * SIZE) as usize);
        assert_eq!(dw, 0);
        assert_eq!(dh, ((SIZE - 320) / 2) as i32);
        assert!((r - 320.0).abs() < 1e-9);
        // Primer píxel del canal R: padding → 114/255.
        assert!((x[0] - 114.0 / 255.0).abs() < 1e-6);
        // Centro: rojo en el canal R, cero en G y B.
        let center = (dh as usize + 160) * SIZE as usize + 320;
        assert!((x[center] - 1.0).abs() < 1e-6);
        assert!(x[(SIZE * SIZE) as usize + center] < 1e-6);
    }

    #[test]
    fn stretch_channels_are_planar() {
        let (x, _, _) = preprocess_stretch_sized(&[255, 0, 127], 1, 1, 16);
        assert!(x[..256].iter().all(|&v| v == 1.));
        assert!(x[256..512].iter().all(|&v| v == 0.));
        assert!(x[512..].iter().all(|&v| (v - 127. / 255.).abs() < 1e-6));
    }
    #[test]
    fn postprocess_stretch_maps_back_to_frame_coordinates() {
        // Frame 1280x640 → tensor 640x640: sx=sy=0.5. La caja [100,50,200,100]
        // en el tensor vuelve a [200,100,400,200] en el frame.
        let out = [100.0f32, 50.0, 200.0, 100.0, 0.9, 1.0];
        let boxes = postprocess_stretch(&out, 0.5, 0.5, 1280, 640, 0.25, None);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0][..4], [200.0, 100.0, 400.0, 200.0]);
        // Umbral y filtro de clase igual que postprocess.
        assert!(postprocess_stretch(&out, 0.5, 0.5, 1280, 640, 0.95, None).is_empty());
        assert!(postprocess_stretch(&out, 0.5, 0.5, 1280, 640, 0.25, Some(0)).is_empty());
    }

    #[test]
    fn opset_22_is_found_past_the_graph_and_nowhere_else() {
        // ir_version, producer_name, a graph with something alike inside, and the opsets.
        let head = [8, 10, 18, 2, b'p', b't', 58, 4, 66, 2, 16, 22];
        let find = |tail: &[u8]| opset_22(std::io::Cursor::new([&head[..], tail].concat()));
        assert_eq!(find(&[66, 2, 16, 22]), Some(15));
        assert_eq!(find(&[66, 4, 10, 0, 16, 22]), Some(17));
        // Another domain first: only the default one counts.
        assert_eq!(find(&[66, 5, 10, 1, b'x', 16, 22, 66, 2, 16, 22]), Some(22));
        for other in [&[66, 2, 16, 21][..], &[66, 2, 16, 23], &[66, 2, 16], &[]] {
            assert_eq!(find(other), None);
        }
        assert_eq!(opset_22(std::io::Cursor::new(b"not a model")), None);
    }

    #[test]
    fn detr_decode_takes_the_best_class_and_scales_normalised_boxes() {
        // Two queries, three classes: logits are pre-sigmoid, boxes cx,cy,w,h in 0..1.
        let logits = [0.0f32, 2.0, -1.0, -3.0, 0.0, 0.5];
        let boxes = [0.5f32, 0.25, 0.5, 0.25, 0.1, 0.1, 0.1, 0.1];
        let rows = detr_decode(&logits, &boxes, 3, 640.);
        assert_eq!(rows.len(), 12);
        assert_eq!(rows[..4], [160., 80., 480., 240.]);
        assert!((rows[4] - 0.8808).abs() < 1e-3 && rows[5] == 1.);
        assert!((rows[10] - 0.6225).abs() < 1e-3 && rows[11] == 2.);
        // Same rows as an end-to-end YOLO export, so the stretch postprocess applies.
        let boxes = postprocess_stretch(&rows, 0.5, 0.5, 1280, 1280, 0.7, None);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0][..4], [320., 160., 960., 480.]);
        // The same object under a second class only keeps the stronger box.
        let twice = detr_decode(
            &[3.0, 0.0, 0.0, 1.0],
            &[0.5, 0.5, 0.2, 0.2, 0.5, 0.5, 0.21, 0.2],
            2,
            640.,
        );
        assert_eq!(twice.len(), 6);
        assert_eq!(twice[5], 0.);
        // A corrupt query (NaN logit or box) is dropped, never drawn.
        assert!(detr_decode(&[f32::NAN], &[0.5, 0.5, 0.1, 0.1], 1, 640.).is_empty());
        assert!(detr_decode(&[1.0], &[0.5, 0.5, f32::NAN, 0.1], 1, 640.).is_empty());
    }

    #[test]
    fn postprocess_maps_back_to_frame_coordinates() {
        // Una detección [1,6] con conf 0.9 en el tensor (sin letterbox).
        let out = [10.0f32, 10.0, 110.0, 60.0, 0.9, 0.0];
        let boxes = postprocess(&out, 1.0, 0, 0, 200, 100, 0.25, None);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0][..4], [10.0, 10.0, 110.0, 60.0]);
        assert!((boxes[0][4] - 0.9).abs() < 1e-6);
        // Por debajo del umbral no sale.
        assert!(postprocess(&out, 1.0, 0, 0, 200, 100, 0.95, None).is_empty());
        // Caja degenerada fuera del frame: recortada y descartada si queda vacía.
        let outside = [-50.0f32, -50.0, -10.0, -10.0, 0.9, 0.0];
        assert!(postprocess(&outside, 1.0, 0, 0, 200, 100, 0.25, None).is_empty());
    }

    /// Un modelo que falla se desactiva, no tumba la app: devuelve cero cajas y
    /// el motivo queda en `reason()`.
    #[test]
    fn broken_model_degrades_instead_of_panicking() {
        let d = SafeDetector::new(OnnxDetector::new(Some(PathBuf::from(
            "/ruta/que/no/existe/modelo.onnx",
        ))));
        // Fingimos que "cargó" para probar el camino de detect sin sesión.
        let boxes = d
            .detect(&[0u8; 12], 2, 2, 0.25)
            .expect("detect nunca propaga el error del modelo");
        assert!(boxes.is_empty(), "sin modelo no hay cajas");
    }

    #[test]
    fn rf_recovery_is_bounded_and_requires_consecutive_misses() {
        let mut health = RfHealth::default();
        let slow = FRAME_DEADLINE + Duration::from_millis(1);
        for plan in [RfPlan::Unfused, RfPlan::Cpu] {
            assert!(!health.observe(slow));
            assert!(!health.observe(slow));
            assert!(!health.observe(FRAME_DEADLINE));
            assert!(!health.observe(slow));
            assert!(!health.observe(slow));
            assert!(health.observe(slow));
            assert_eq!(health.plan, plan);
        }
        for _ in 0..1000 {
            assert!(!health.observe(slow));
        }
        assert_eq!(health.plan, RfPlan::Cpu);
    }

    #[test]
    fn the_engine_is_chosen_by_model() {
        const COREML: &str = "CoreMLExecutionProvider";
        let open = |id| {
            let models = manifest::builtin_manifest().models;
            let spec = models.into_iter().find(|m| m.id == id).unwrap();
            OnnxDetector::from_spec(&spec, "model.onnx".into())
        };
        let engine = |on_mac: Option<&'static str>| {
            if cfg!(windows) {
                Some("DmlExecutionProvider")
            } else {
                on_mac.filter(|_| cfg!(target_os = "macos"))
            }
        };
        let yolo = open("yolo26n-coco");
        assert_eq!(yolo.accelerator(), engine(Some(COREML)));
        for id in ["rfdetr-medium", "forest-crowns"] {
            assert_eq!(open(id).accelerator(), engine(None), "{id}");
        }
        // It opened on CoreML and then failed on an image.
        *crate::sync::lock(&yolo.provider) = COREML.into();
        assert_eq!(yolo.accelerator(), engine(None));
    }

    #[test]
    fn every_inference_is_serialized() {
        let src = include_str!("detect.rs");
        // Solo el cuerpo del código: el test en sí menciona la cadena.
        let cuerpo = src.split("#[cfg(test)]").next().unwrap_or(src);
        let mut runs = 0;
        for (idx, _) in cuerpo.match_indices(".run(ort::inputs!") {
            runs += 1;
            let antes = &cuerpo[..idx];
            let ventana = &antes[antes.len().saturating_sub(400)..];
            assert!(
                ventana.contains("infer_lock()"),
                "hay una inferencia sin infer_lock cerca de: {}",
                &cuerpo[idx.saturating_sub(120)..(idx + 40).min(cuerpo.len())]
            );
        }
        assert!(runs >= 2, "se esperaban al menos 2 inferencias, hay {runs}");
    }

    /// Compilar una sesión DirectML junto a una `Run()` viva también tumba el
    /// driver AMD: el `commit_from_file` de después del calentamiento va bajo el
    /// mismo candado, igual que el `preload` que corre en paralelo.
    #[test]
    fn every_session_commit_is_serialized() {
        let src = include_str!("detect.rs");
        let cuerpo = src.split("#[cfg(test)]").next().unwrap_or(src);
        let idx = cuerpo
            .match_indices("commit_from_file")
            .map(|(i, _)| i)
            .next()
            .expect("debe haber un commit_from_file");
        let ventana = &cuerpo[..idx];
        let ventana = &ventana[ventana.len().saturating_sub(400)..];
        assert!(
            ventana.contains("infer_lock()"),
            "commit_from_file fuera de infer_lock"
        );
    }

    /// El catálogo nunca debe impedir arrancar: sin manifest usa el embebido.
    /// Se fuerza con COMETA_MANIFEST a una ruta inexistente.
    #[test]
    fn catalog_falls_back_when_manifest_is_missing() {
        // No se toca el entorno global: se prueba la lógica con una ruta directa.
        let inexistente = std::env::temp_dir().join("no-existe-manifest-cometa.json");
        let _ = std::fs::remove_file(&inexistente);
        assert!(manifest::load_manifest(&inexistente).is_err());
        let m = manifest::builtin_manifest();
        assert!(!m.models.is_empty(), "el fallback debe tener modelos");
    }

    /// Un modelo declarado pero sin fichero no se ofrece: la UI lo marca, no
    /// se intenta cargar al vuelo.
    #[test]
    fn catalog_skips_models_whose_files_are_missing() {
        let dir = std::env::temp_dir().join(format!("cometa-cat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let m = manifest::builtin_manifest();
        let found = manifest::discover(&m, &dir);
        assert!(
            found.iter().all(|d| !d.is_available()),
            "sin ficheros, ninguno"
        );
        assert!(
            found.iter().all(|d| !d.available.reason().is_empty()),
            "cada uno explica por qué no está"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn multiclass_models_only_count_animals() {
        // Dos filas [x1, y1, x2, y2, conf, clase], como en el test de al lado.
        let out = [
            10.0f32, 10.0, 110.0, 60.0, 0.9, 1.0, // clase 1 = persona/vehículo
            200.0, 200.0, 300.0, 260.0, 0.88, 0.0, // clase 0 = animal
        ];
        let all = postprocess(&out, 1.0, 0, 0, 400, 300, 0.25, None);
        assert_eq!(all.len(), 2, "sin filtro salen las dos");
        let fauna = postprocess(&out, 1.0, 0, 0, 400, 300, 0.25, Some(ANIMAL_CLASS));
        assert_eq!(fauna.len(), 1, "solo el animal cuenta como fauna");
        assert!(
            fauna[0][0] > 100.0,
            "la caja que sobrevive es la del animal"
        );
    }

    #[test]
    fn postprocess_class_filter() {
        // Dos detecciones: clase 0 y clase 1.
        let out = [
            10.0f32, 10.0, 110.0, 60.0, 0.9, 0.0, // clase 0
            200.0, 200.0, 300.0, 260.0, 0.88, 1.0, // clase 1
        ];
        // Sin filtro → ambas.
        assert_eq!(postprocess(&out, 1.0, 0, 0, 400, 300, 0.25, None).len(), 2);
        // Con Some(0) → solo la primera.
        assert_eq!(
            postprocess(&out, 1.0, 0, 0, 400, 300, 0.25, Some(0)).len(),
            1
        );
        // Con Some(1) → solo la segunda.
        assert_eq!(
            postprocess(&out, 1.0, 0, 0, 400, 300, 0.25, Some(1)).len(),
            1
        );
        // Con Some(5) (clase inexistente) → ninguna.
        assert!(postprocess(&out, 1.0, 0, 0, 400, 300, 0.25, Some(5)).is_empty());
    }

    #[test]
    fn fake_detector_produces_boxes_in_frame() {
        let d = FakeDetector::default();
        assert!(d.load());
        let boxes = d.detect(&[], 1920, 1080, 0.25).unwrap();
        assert!(!boxes.is_empty());
        for b in boxes {
            assert!(b[0] >= 0.0 && b[2] <= 1920.0 && b[1] >= 0.0 && b[3] <= 1080.0);
        }
    }

    #[test]
    fn mixed_detectors_publish_provisional_boxes_without_alerting_on_them() {
        struct Example(Box, Vote);
        impl Detector for Example {
            fn load(&self) -> bool {
                true
            }
            fn reason(&self) -> String {
                String::new()
            }
            fn provider(&self) -> String {
                "fixture".into()
            }
            fn detect(&self, _: &[u8], _: u32, _: u32, _: f64) -> Result<Vec<Box>, String> {
                Ok(vec![self.0])
            }
            fn vote(&self, _: &Box, _: &[u8], _: u32, _: u32) -> Vote {
                self.1
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let fire = [0., 0., 20., 20., 0.30, 1.];
        let smoke = [32., 0., 60., 20., 0.45, 0.];
        let worker = DetectionWorker::new(
            vec![
                Arc::new(Example(fire, Vote::Standard)),
                Arc::new(Example(smoke, Vote::Provisional)),
            ],
            Arc::new(|| Some((Arc::new(vec![10; 64 * 32 * 3]), 64, 32))),
            RATE_HZ,
            0.25,
            Arc::new(Mutex::new(EncounterTracker::new())),
            tx,
            None,
            Arc::new(AtomicBool::new(false)),
        );
        let base = Instant::now();
        for _ in 0..6 {
            assert!(worker.cycle(base).unwrap());
        }
        let result = worker.latest_result().unwrap();
        assert_eq!(result.boxes, [fire, smoke]);
        assert_eq!(result.confirmed, BTreeSet::from([0]));
        let event = rx.try_recv().unwrap();
        assert_eq!(event.boxes, [fire]);
        assert_eq!(event.seq, 3);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn frozen_capture_never_confirms_or_refreshes_a_sighting() {
        let source = || {
            (
                Arc::new(crate::video::RgbFrame {
                    rgb: vec![0; 64 * 64 * 3].into(),
                    width: 64,
                    height: 64,
                }),
                FrameMetadata {
                    captured_at: std::time::Instant::now(),
                    received_at: std::time::SystemTime::now(),
                    pos: None,
                    height_m: None,
                },
            )
        };
        let slot: FrameSlot = Arc::new(Mutex::new(Some(source())));
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = DetectionWorker::from_source(
            vec![Arc::new(FakeDetector::default())],
            FrameSource::Captured(slot.clone()),
            RATE_HZ,
            0.25,
            Arc::new(Mutex::new(EncounterTracker::new())),
            tx,
            None,
            Arc::new(AtomicBool::new(false)),
        );
        let base = Instant::now();
        for captured in [base - Duration::from_secs(2), base + Duration::from_secs(2)] {
            let mut stale = source();
            stale.1.captured_at = captured;
            *crate::sync::lock(&slot) = Some(stale);
            assert!(!worker.cycle(base).unwrap());
            assert!(worker.latest_result().is_none());
        }
        assert_eq!(worker.late.load(Ordering::Relaxed), 2);
        assert!(!worker.cycle(base).unwrap());
        assert_eq!(worker.late.load(Ordering::Relaxed), 2);
        let mut valid = source();
        valid.1.captured_at = base - Duration::from_millis(125);
        *crate::sync::lock(&slot) = Some(valid);
        assert!(worker.cycle(base).unwrap());
        let at = worker.latest_result().unwrap().sampled_at;
        assert_eq!(at, base - Duration::from_millis(125));
        for _ in 0..6 {
            assert!(!worker.cycle(base).unwrap());
        }
        assert_eq!(worker.latest_result().unwrap().sampled_at, at);
        assert!(rx.try_recv().is_err());
        for _ in 0..2 {
            *crate::sync::lock(&slot) = Some(source());
            assert!(worker.cycle(base).unwrap());
        }
        assert_eq!(rx.try_recv().unwrap().seq, 3);
    }

    #[test]
    fn captured_metadata_survives_a_frame_swap_during_inference() {
        fn frame(n: u8) -> (Arc<crate::video::RgbFrame>, FrameMetadata) {
            (
                Arc::new(crate::video::RgbFrame {
                    rgb: vec![n; 8 * 8 * 3].into(),
                    width: 8,
                    height: 8,
                }),
                FrameMetadata {
                    pos: Some((f64::from(n), -1.)),
                    height_m: Some(f64::from(n) * 10.),
                    captured_at: std::time::Instant::now(),
                    received_at: std::time::UNIX_EPOCH + Duration::from_secs(u64::from(n)),
                },
            )
        }

        struct Advance(FrameSlot);
        impl Detector for Advance {
            fn load(&self) -> bool {
                true
            }
            fn reason(&self) -> String {
                String::new()
            }
            fn provider(&self) -> String {
                "fixture".into()
            }
            fn detect(&self, data: &[u8], _: u32, _: u32, _: f64) -> Result<Vec<Box>, String> {
                let mut slot = self
                    .0
                    .try_lock()
                    .expect("frame slot must be free during inference");
                *slot = Some(frame(data[0] + 1));
                Ok(vec![[1., 1., 6., 6., 0.9, 0.]])
            }
        }

        let slot: FrameSlot = Arc::new(Mutex::new(Some(frame(1))));
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = DetectionWorker::from_source(
            vec![Arc::new(Advance(slot.clone()))],
            FrameSource::Captured(slot.clone()),
            RATE_HZ,
            0.25,
            Arc::new(Mutex::new(EncounterTracker::new())),
            tx,
            None,
            Arc::new(AtomicBool::new(false)),
        );
        let base = Instant::now();
        for _ in 0..3 {
            assert!(worker.cycle(base).unwrap());
        }
        let event = rx.try_recv().unwrap();
        assert_eq!(crate::sync::lock(&slot).as_ref().unwrap().0.rgb[0], 4);
        assert_eq!(event.rgb[0], 3);
        assert_eq!(event.pos, Some((3., -1.)));
        assert_eq!(event.height_m, Some(30.));
        assert_eq!(event.received_at, frame(3).1.received_at);
    }

    #[test]
    fn worker_publishes_result_and_tracker_confirms() {
        let frames: FrameProvider = Arc::new(|| Some((Arc::new(vec![0u8; 64 * 64 * 3]), 64, 64)));
        let svc = DetectionService::new(
            frames,
            vec![Arc::new(FakeDetector::default()) as Arc<dyn Detector>],
        );
        svc.apply(true, 0.25);
        // El hilo corre a 12 Hz: esperar a que haya 3+ inferencias (máx. 5 s).
        let mut result = None;
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            result = svc.latest_result();
            if result.as_ref().is_some_and(|r| r.seq >= 3) {
                break;
            }
        }
        let frame_wh = svc.frame_wh();
        svc.stop();
        let result = result.expect("resultado publicado");
        assert!(result.seq >= 3, "seq={}", result.seq);
        assert!(!result.boxes.is_empty());
        assert!(!result.confirmed.is_empty(), "3 de 5 debería confirmar");
        let events = svc.drain_events();
        assert!(!events.is_empty(), "debe haber un avistamiento");
        assert_eq!(events[0].kind, "new");
        assert_eq!(frame_wh, (64, 64));
    }

    #[test]
    fn apply_off_stops_publishing() {
        let frames: FrameProvider = Arc::new(|| Some((Arc::new(vec![0u8; 8 * 8 * 3]), 8, 8)));
        let svc = DetectionService::new(
            frames,
            vec![Arc::new(FakeDetector::default()) as Arc<dyn Detector>],
        );
        svc.apply(true, 0.25);
        std::thread::sleep(Duration::from_millis(300));
        svc.apply(false, 0.25);
        let (boxes, _, _) = svc.latest();
        assert!(boxes.is_empty());
        assert!(svc.latest_result().is_none());
        svc.stop();
    }

    #[test]
    fn failed_load_sets_a_retry_backoff_and_safe_detector_forwards_it() {
        let det = SafeDetector::new(OnnxDetector::new(Some(std::path::PathBuf::from(
            "/nonexistent/cometa-model.onnx",
        ))));
        assert!(!det.load());
        assert!(!det.reason().is_empty());
        assert!(!det.retry_due(), "failed load must wait before retrying");
    }

    #[test]
    fn selftest_line_never_panics_without_model() {
        // En el Mac de desarrollo no hay DLL de onnxruntime: debe degradar, no romper.
        let line = selftest_line();
        assert!(line.starts_with("det"), "line={line}");
    }

    fn closed_spec(task: Task, format: OutputFormat, preprocess: Preprocess) -> ModelSpec {
        ModelSpec {
            id: "t".into(),
            display_name: "t".into(),
            file: "t.onnx".into(),
            sha256: Some("a".repeat(64)),
            size_bytes: None,
            task,
            classes: vec!["a".into()],
            imgsz: 64,
            conf_threshold: 0.25,
            preprocess,
            output_format: format,
            providers: vec!["cpu".into()],
            default: false,
            license: Some("Apache-2.0".into()),
            provenance_url: None,
            revision: None,
        }
    }

    #[test]
    fn new_tasks_are_not_decoded_as_boxes() {
        for (task, format, preprocess) in [
            (
                Task::Segment,
                OutputFormat::MaskProtos,
                Preprocess::Letterbox114,
            ),
            (
                Task::Pose,
                OutputFormat::RtmoEnd2End,
                Preprocess::Letterbox114,
            ),
            (
                Task::Ocr,
                OutputFormat::PpOcrDetRec,
                Preprocess::Letterbox114,
            ),
            (
                Task::Detect,
                OutputFormat::MaskProtos,
                Preprocess::Letterbox114,
            ),
            (
                Task::PointDetect,
                OutputFormat::YoloEnd2End,
                Preprocess::Letterbox114,
            ),
        ] {
            let detector = OnnxDetector::from_spec(
                &closed_spec(task, format, preprocess),
                PathBuf::from("missing.onnx"),
            );
            let err = detector.detect(&[0, 0, 0], 1, 1, 0.25).unwrap_err();
            assert_eq!(err, "task_not_decoded_as_boxes");
            assert!(!detector.load());
            assert_eq!(detector.reason(), "task_not_decoded_as_boxes");
        }
        let yolo = closed_spec(
            Task::Detect,
            OutputFormat::YoloEnd2End,
            Preprocess::Letterbox114,
        );
        assert_eq!(
            manifest::vision_decoder(&yolo).unwrap(),
            manifest::VisionDecoder::Boxes
        );
    }
}
