//! Hugging Face exports use a single response for commit, LFS digest and length.
//! For the two Cometa conversions, all three are pinned in the application.
//! A receipt never supplies a URL, a file path, classes or preprocessing rules.
use super::{manifest, ModelSpec, RGB};
use crate::transfer::{self, Transfer, NETWORK};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path, sync::atomic::Ordering::Relaxed};

pub const SOURCES: &[&str] = &[
    RGB,
    "forest-fire",
    "forest-crowns",
    "tree-photo",
    "megadetector-mit",
    "rfdetr-medium",
    "wildlife-na",
    "forest-smoke",
    "forest-smoke-nano",
    "thermal-fire",
    "bird-photo",
];
const MAX_BYTES: u64 = 512_000_000;
const INVALID: &str = "El repositorio no publica un ONNX verificable";
pub(in crate::detect) const MISMATCH: &str =
    "El archivo no coincide con el publicado. Descarga descartada.";
const BIRDS: &str = "lakhaniabhi/convnext-tiny-european-birds";
const MODELS_TAG: &str = "models-2026.12.2";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight {
    pub id: &'static str,
    pub key: &'static str,
    pub name: &'static str,
    pub repo: &'static str,
    pub bytes: u64,
    file: &'static str,
    /// Hugging Face (onnx-community) export: stretched 640 input scaled to 0–1,
    /// `logits` + normalised `pred_boxes`. Our stretch tensor is the same one.
    detr: bool,
}
impl Weight {
    /// Weight precision, distinct from the float32 input and output tensors.
    pub fn rgb_precision(self) -> Option<&'static str> {
        (self.id == RGB).then_some(if self.key == "n" || self.file == HF16 {
            "FP16"
        } else {
            "FP32"
        })
    }
    pub fn publisher(self) -> &'static str {
        match self.id {
            "megadetector-mit" => "Zenodo",
            "rfdetr-medium" => "GitHub",
            _ => "Hugging Face",
        }
    }
    /// Attribution always points at the authors, even for Cometa's ONNX exports.
    pub fn page(self) -> String {
        match self.id {
            "megadetector-mit" => "https://zenodo.org/records/15398270".into(),
            "rfdetr-medium" => format!("https://github.com/{}/releases/tag/v1.1", self.repo),
            _ => format!("https://huggingface.co/{}", self.repo),
        }
    }
    fn asset_url(self, r: &Receipt) -> String {
        if self.is_export() {
            format!(
                "https://github.com/josete734/cometa/releases/download/{MODELS_TAG}/{}",
                self.file
            )
        } else {
            format!("{}/resolve/{}/{}", self.page(), r.revision, self.path())
        }
    }
    fn is_export(self) -> bool {
        matches!(self.id, "megadetector-mit" | "rfdetr-medium")
    }
    /// Additional importable weights. The manifest retains the original
    /// MegaDetector files so pre-store installations keep working offline.
    fn reference(self) -> Option<Receipt> {
        let (revision, sha256) = match (self.id, self.key) {
            ("megadetector-mit", "mit") => (
                MODELS_TAG,
                "9ae7cbc6e9ee8f39cbb1b3427ffa375afd1e6b15fae49f7c327f04f02620aa7a",
            ),
            ("rfdetr-medium", "medium") => (
                MODELS_TAG,
                "3e4d7515c6765606dfaab7e7fd06f4070e40b54cede77c14b567b06479fe4df2",
            ),
            ("bird-photo", "fp32") => (
                "7f9423b886b6c68dcb148388e42658aa3609fa88",
                "b1754f17ecbfab6579570a57d6d793afea3e99778f2e4e1c188f6957a7a210d1",
            ),
            _ => return None,
        };
        Some(Receipt {
            key: self.key.into(),
            revision: revision.into(),
            sha256: sha256.into(),
            size: self.bytes,
        })
    }
    // Keep only explicitly pinned older conversions usable offline.
    fn previous(self) -> Option<Receipt> {
        let (sha256, size) = match (self.id, self.key) {
            ("megadetector-mit", "mit") => (
                "9ae7cbc6e9ee8f39cbb1b3427ffa375afd1e6b15fae49f7c327f04f02620aa7a",
                29_205_894,
            ),
            ("rfdetr-medium", "medium") => (
                "4b6d42ad326636e00bfb85ac179258d93845c38e722580bdbf81771fdfffb27a",
                131_947_886,
            ),
            _ => return None,
        };
        Some(Receipt {
            key: self.key.into(),
            revision: "models-2026.12.1".into(),
            sha256: sha256.into(),
            size,
        })
    }
    pub fn update_available(self, spec: &ModelSpec) -> bool {
        self.is_export()
            && self
                .reference()
                .is_some_and(|r| spec.sha256.as_ref() != Some(&r.sha256))
    }
    fn accepts(self, r: &Receipt) -> bool {
        self.key == r.key
            && r.valid()
            && if self.is_export() {
                self.reference().as_ref() == Some(r) || self.previous().as_ref() == Some(r)
            } else {
                hex(&r.revision, 40)
            }
    }
    fn path(self) -> String {
        self.file
            .replace(' ', "%20")
            .replace('(', "%28")
            .replace(')', "%29")
    }
    fn spec(self, receipt: &Receipt) -> Option<ModelSpec> {
        if !self.accepts(receipt) {
            return None;
        }
        let mut s = manifest::builtin_manifest()
            .models
            .into_iter()
            .find(|m| m.id == self.id)?;
        if s.sha256.as_deref() != Some(&receipt.sha256) {
            s.file = format!("{}-{}-{}.onnx", self.id, self.key, &receipt.sha256[..20]);
            s.size_bytes = Some(receipt.size);
            s.sha256 = Some(receipt.sha256.clone());
        } else if s.size_bytes != Some(receipt.size) {
            return None;
        }
        if self.detr {
            s.output_format = manifest::OutputFormat::DetrCoco80;
            s.preprocess = manifest::Preprocess::StretchImagenetInGraph;
            s.imgsz = 640;
        }
        if self.id == RGB {
            s.display_name = format!("{} · RGB", self.name);
        }
        Some(s)
    }
}
const HF: &str = "onnx/model.onnx";
const HF16: &str = "onnx/model_fp16.onnx";
const fn rgb_export(
    key: &'static str,
    name: &'static str,
    repo: &'static str,
    file: &'static str,
    bytes: u64,
) -> Weight {
    Weight {
        id: RGB,
        key,
        name,
        repo,
        file,
        bytes,
        detr: true,
    }
}
const N: &str = "onnx-community/yolo26n-ONNX";
const S: &str = "onnx-community/yolo26s-ONNX";
const M: &str = "onnx-community/yolo26m-ONNX";
const L: &str = "onnx-community/yolo26l-ONNX";
const X: &str = "onnx-community/yolo26x-ONNX";

const WEIGHTS: &[Weight] = &[
    // The first entry and the five original keys are part of existing receipts.
    Weight {
        id: RGB,
        key: "n",
        name: "YOLO26n",
        repo: "flotek/yolo26n-onnx",
        file: "model.onnx",
        bytes: 5040417,
        detr: false,
    },
    rgb_export("s", "YOLO26s", S, HF, 38_239_663),
    rgb_export("m", "YOLO26m", M, HF, 81_914_490),
    rgb_export("l", "YOLO26l", L, HF, 99_574_509),
    rgb_export("x", "YOLO26x", X, HF, 223_248_653),
    rgb_export("n-fp32", "YOLO26n FP32", N, HF, 9_890_454),
    rgb_export("s-fp16", "YOLO26s FP16", S, HF16, 19_155_944),
    rgb_export("m-fp16", "YOLO26m FP16", M, HF16, 40_995_393),
    rgb_export("l-fp16", "YOLO26l FP16", L, HF16, 49_839_181),
    rgb_export("x-fp16", "YOLO26x FP16", X, HF16, 111_676_259),
    Weight {
        id: "forest-fire",
        key: "rgb",
        name: "Fire & Smoke",
        repo: "DarshanM0di/fireandsmoke",
        file: "best (4).onnx",
        bytes: 9805935,
        detr: false,
    },
    Weight {
        id: "forest-crowns",
        key: "rgb",
        name: "DeepForest",
        repo: "lambdaz2404/aerial-tree-detection-and-counting-deepforest",
        file: "deepforest-tree.onnx",
        bytes: 129120707,
        detr: false,
    },
    Weight {
        id: "tree-photo",
        key: "vit",
        name: "DINOv2",
        repo: "Maximaxou2/french-trees-vit-small",
        file: "model.onnx",
        bytes: 43477373,
        detr: false,
    },
    Weight {
        id: "megadetector-mit",
        key: "mit",
        name: "MegaDetector V6 MIT",
        repo: "PyTorchWildlife",
        file: "megadetector-mit.onnx",
        bytes: 29_205_894,
        detr: false,
    },
    Weight {
        id: "rfdetr-medium",
        key: "medium",
        name: "RF-DETR Medium",
        repo: "ConservationDronesAI/DroneMegaDetector",
        file: "rfdetr-medium.onnx",
        bytes: 123_117_408,
        detr: false,
    },
    Weight {
        id: "wildlife-na",
        key: "rgb",
        name: "UWyo · Wildlife",
        repo: "UWyo/wildlife-north-american-wildlife",
        file: "yolo26s_finetuned_26-wildlife-class_by_J.Gong_uwyo_2026-05-28.onnx",
        bytes: 38_159_204,
        detr: false,
    },
    Weight {
        id: "forest-smoke",
        key: "rgb",
        name: "YOLO26s · Wildfire Smoke",
        repo: "kenantabak/yolo26s-wildfire-smoke-early-detection-tr",
        file: "best.onnx",
        bytes: 38_054_802,
        detr: false,
    },
    Weight {
        id: "forest-smoke-nano",
        key: "rgb",
        name: "YOLO11n · FireSmockDetect",
        repo: "TianchenGuan/FireSmockDetect-models",
        file: "v6A_y11n/v6A_y11n.onnx",
        bytes: 11_108_812,
        detr: false,
    },
    Weight {
        id: "thermal-fire",
        key: "thermal",
        name: "YOLO26 · Thermal Fire",
        repo: "lukasiktar11/thremal-fire-detector",
        file: "best.onnx",
        bytes: 38_167_504,
        detr: false,
    },
    Weight {
        id: "bird-photo",
        key: "int8",
        name: "ConvNeXt INT8",
        repo: BIRDS,
        file: "onnx/model_int8.onnx",
        bytes: 33_842_006,
        detr: false,
    },
    Weight {
        id: "bird-photo",
        key: "fp32",
        name: "ConvNeXt FP32",
        repo: BIRDS,
        file: HF,
        bytes: 111_512_129,
        detr: false,
    },
];
pub(super) fn reference_specs() -> impl Iterator<Item = ModelSpec> {
    WEIGHTS.iter().filter_map(|w| w.spec(&w.reference()?))
}
pub fn weights(id: &str) -> impl Iterator<Item = Weight> + '_ {
    WEIGHTS.iter().copied().filter(move |w| w.id == id)
}
pub fn source(id: &str) -> Option<Weight> {
    weights(id).next()
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Receipt {
    key: String,
    revision: String,
    sha256: String,
    size: u64,
}
impl Receipt {
    fn valid(&self) -> bool {
        (self.revision == MODELS_TAG
            || self.revision == "models-2026.12.1"
            || hex(&self.revision, 40))
            && hex(&self.sha256, 64)
            && (1..=MAX_BYTES).contains(&self.size)
    }
}
#[derive(Default, Serialize, Deserialize)]
struct Local {
    active: String,
    entries: Vec<Receipt>,
}
impl Local {
    fn read(dir: &Path, id: &str) -> Self {
        let path = dir.join(format!("{id}.weights.json"));
        let read = || {
            let m = path.symlink_metadata().ok()?;
            if !m.is_file() || m.len() > 16384 {
                return None;
            }
            let mut l: Self = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
            l.entries.retain(|r| weights(id).any(|w| w.accepts(r)));
            Some(l)
        };
        read().unwrap_or_default()
    }
    fn save(&self, dir: &Path, id: &str) -> Result<(), String> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(err)?;
        serde_json::to_writer(&mut tmp, self).map_err(err)?;
        tmp.as_file().sync_all().map_err(err)?;
        tmp.persist(dir.join(format!("{id}.weights.json")))
            .map_err(err)?;
        Ok(())
    }
    fn entry(&self, w: Weight) -> Option<&Receipt> {
        self.entries.iter().find(|r| r.key == w.key)
    }
    fn spec(&self, w: Weight) -> Option<ModelSpec> {
        if let Some(r) = self.entry(w) {
            return w.spec(r);
        }
        if source(w.id) != Some(w) {
            return None;
        }
        manifest::builtin_manifest()
            .models
            .into_iter()
            .find(|m| m.id == w.id)
    }
}
fn err(e: impl ToString) -> String {
    e.to_string()
}
pub(in crate::detect) fn resolve(dir: &Path, id: &str) -> Option<ModelSpec> {
    source(id)?;
    let local = Local::read(dir, id);
    let active = weights(id).find(|w| w.key == local.active)?;
    active.spec(local.entry(active)?)
}
pub struct Installed {
    pub weight: Weight,
    pub active: bool,
    pub revision: Option<String>,
    pub bytes: u64,
    /// Local file name: it changes exactly when the published ONNX changes.
    pub file: String,
    /// Only `audit` reads the entire file. A fast inventory never claims a hash check.
    pub availability: Option<manifest::Availability>,
}
/// Collected on discovery, never per repaint. Inactive files are verified
/// again before they can replace the selected model.
pub fn inventory(dir: &Path) -> Vec<Installed> {
    scan(dir, None)
}

/// Check every installed variant, including inactive weights and stale receipts.
/// A library with every model can exceed a gigabyte. Run on a worker thread.
pub fn audit(dir: &Path) -> Vec<Installed> {
    scan(dir, Some((None, &mut |_| true)))
}

/// The same check for one family, hearing each chunk read; `false` stops it.
pub fn audit_family(dir: &Path, id: &str, seen: &mut dyn FnMut(usize) -> bool) -> Vec<Installed> {
    scan(dir, Some((Some(id), seen)))
}

type Verify<'a> = (Option<&'a str>, &'a mut dyn FnMut(usize) -> bool);

fn scan(dir: &Path, mut verify: Option<Verify>) -> Vec<Installed> {
    let mut result = Vec::new();
    for &id in SOURCES {
        let local = Local::read(dir, id);
        let selected = weights(id)
            .find(|w| w.key == local.active)
            .or_else(|| source(id));
        if verify
            .as_ref()
            .is_some_and(|(only, _)| only.is_some_and(|o| o != id))
        {
            continue;
        }
        for w in weights(id) {
            let Some(s) = local.spec(w) else { continue };
            let path = dir.join(&s.file);
            let metadata = path.symlink_metadata().ok();
            let bytes = metadata.as_ref().filter(|m| m.is_file()).map(|m| m.len());
            if verify.is_some() {
                if metadata.is_none() && local.entry(w).is_none() {
                    continue;
                }
            } else if !bytes.is_some_and(|len| len > 0 && s.size_bytes.is_none_or(|n| n == len)) {
                continue;
            }
            result.push(Installed {
                weight: w,
                active: Some(w) == selected,
                revision: local.entry(w).map(|r| r.revision.clone()),
                bytes: bytes.unwrap_or_default(),
                availability: verify
                    .as_mut()
                    .map(|(_, seen)| manifest::verify_observed(&path, &s, *seen)),
                file: s.file,
            });
        }
    }
    result
}
pub fn activate(w: Weight) -> Result<(), String> {
    let dir = manifest::models_dir();
    let mut local = Local::read(&dir, w.id);
    let s = local.spec(w).ok_or(INVALID)?;
    if !manifest::verify(&dir.join(&s.file), &s).is_available() {
        return Err(MISMATCH.into());
    }
    local.active = w.key.into();
    local.save(&dir, w.id)
}

/// Borra el peso descargado de `w`: su `.onnx` local y su recibo. Si era el
/// activo, pasa el testigo a otro peso instalado o deja el modelo sin selección.
pub fn remove(w: Weight) -> Result<(), String> {
    let result = remove_in(&manifest::models_dir(), w);
    match &result {
        Ok(()) => crate::logbuf::info("models", &format!("remove_ok id={}", w.id)),
        Err(e) => crate::logbuf::warn("models", &format!("remove_failed id={} err=\"{e}\"", w.id)),
    }
    result
}

pub fn remove_in(dir: &Path, w: Weight) -> Result<(), String> {
    if !SOURCES.contains(&w.id) {
        return Err(INVALID.into());
    }
    let mut local = Local::read(dir, w.id);
    // La ruta sale del recibo (si lo hay) o del manifiesto del peso por defecto.
    let file = local.spec(w).map(|s| dir.join(&s.file));
    local.entries.retain(|r| r.key != w.key);
    if let Some(path) = file {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("no se pudo borrar {}: {e}", path.display())),
        }
    }
    if local.active == w.key {
        local.active = weights(w.id)
            .filter(|&other| other != w)
            .find(|other| {
                local
                    .spec(*other)
                    .is_some_and(|s| dir.join(&s.file).is_file())
            })
            .map(|other| other.key.to_string())
            .unwrap_or_default();
    }
    let manifest_path = dir.join(format!("{}.weights.json", w.id));
    if local.entries.is_empty() && local.active.is_empty() {
        match std::fs::remove_file(&manifest_path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(err(e)),
        }
        return Ok(());
    }
    local.save(dir, w.id)
}
pub(super) fn select_import(dir: &Path, s: &ModelSpec) -> Result<(), String> {
    let Some(default) = source(&s.id) else {
        return Ok(());
    };
    let reference = weights(&s.id).find_map(|w| {
        let r = w.reference()?;
        (s.sha256.as_ref() == Some(&r.sha256)).then_some((w, r))
    });
    let w = reference.as_ref().map_or(default, |(w, _)| *w);
    let mut local = Local::read(dir, w.id);
    local.entries.retain(|r| r.key != w.key);
    if let Some((_, r)) = reference {
        local.entries.push(r);
    }
    local.active = w.key.into();
    local.save(dir, w.id)
}
#[derive(Deserialize)]
struct Repository {
    id: String,
    sha: String,
    siblings: Vec<File>,
}
#[derive(Deserialize)]
struct File {
    rfilename: String,
    size: Option<u64>,
    lfs: Option<Blob>,
}
#[derive(Deserialize)]
struct Blob {
    size: u64,
    sha256: String,
}
fn resolve_head(w: Weight, bytes: &[u8]) -> Result<Receipt, String> {
    let repo: Repository = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if repo.id != w.repo {
        return Err(INVALID.into());
    }
    let mut files = repo.siblings.into_iter().filter(|f| f.rfilename == w.file);
    let file = files.next().ok_or(INVALID)?;
    let blob = file.lfs.ok_or(INVALID)?;
    let r = Receipt {
        key: w.key.into(),
        revision: repo.sha,
        sha256: blob.sha256,
        size: blob.size,
    };
    if files.next().is_some() || w.is_export() || !w.accepts(&r) || file.size != Some(r.size) {
        return Err(INVALID.into());
    }
    Ok(r)
}
/// A first download selects its size; an update keeps the size in use, and an empty
/// choice means the default size, so updating that one must select it.
fn selects(first: bool, active: &str, w: Weight) -> bool {
    first || active == w.key || (active.is_empty() && source(w.id) == Some(w))
}
/// Verify before replacing even an unreadable local copy. In particular a
/// failed download must never remove a file in a user's existing model folder.
fn install_staged(
    tmp: tempfile::TempPath,
    spec: ModelSpec,
    dest: &Path,
    progress: &Transfer,
) -> Result<(), String> {
    progress.check()?;
    if !manifest::verify(&tmp, &spec).is_available() {
        return Err(MISMATCH.into());
    }
    progress.check()?;
    let known = manifest::builtin_manifest()
        .models
        .into_iter()
        .any(|m| m.id == spec.id && m.sha256 == spec.sha256);
    if !known {
        let staged = manifest::Discovered {
            spec,
            path: tmp.to_path_buf(),
            available: manifest::Availability::Available,
        };
        super::measure(&staged, &crate::demo::gradient_frame(320,192))
            .map_err(|e|format!("No se pudo validar este peso con ONNX Runtime. Se conserva el modelo anterior. · {e}"))?;
    }
    progress.check()?;
    tmp.persist(dest).map_err(err)
}

/// Query the publisher on each click for upstream ONNX models. For conversions
/// use only the immutable digest and length compiled into the application.
/// Keep the previous receipt in place
/// throughout transfer, hashing and local inference for a new revision.
pub async fn download(w: Weight, progress: &Transfer) -> Result<(), String> {
    crate::logbuf::info(
        "models",
        &format!("download_start id={} bytes={}", w.id, w.bytes),
    );
    let result = progress
        .run(download_in(w, progress, &manifest::models_dir()))
        .await;
    match &result {
        Ok(()) => crate::logbuf::info("models", &format!("download_ok id={}", w.id)),
        Err(e) => crate::logbuf::warn(
            "models",
            &format!("download_failed id={} err=\"{e}\"", w.id),
        ),
    }
    result
}

async fn download_in(w: Weight, progress: &Transfer, dir: &Path) -> Result<(), String> {
    if !weights(w.id).any(|item| item == w) {
        return Err(INVALID.into());
    }
    let client = transfer::client()?;
    let r = if w.is_export() {
        w.reference().ok_or(INVALID)?
    } else {
        let url = format!("https://huggingface.co/api/models/{}?blobs=true", w.repo);
        let res = client
            .get(url)
            .header("Cache-Control", "no-cache")
            .send()
            .await
            .map_err(|_| NETWORK)?;
        resolve_head(w, &transfer::limited(res, 4_000_000).await?)?
    };
    let spec = w.spec(&r).ok_or(INVALID)?;
    let final_path = dir.join(&spec.file);
    let mut local = Local::read(dir, w.id);
    // Files imported before store support have no receipt. Do not remove them
    // when installing a newer, separately named conversion.
    let previous = local.entry(w).and_then(|r| w.spec(r)).map(|s| s.file);
    // A second size stays inactive until the user explicitly selects it, but a
    // corrupt active weight does not count as a working selection.
    let first = !inventory(dir).into_iter().any(|i| {
        i.weight.id == w.id
            && i.active
            && local
                .entry(i.weight)
                .and_then(|r| i.weight.spec(r))
                .is_some_and(|s| manifest::verify(&dir.join(&s.file), &s).is_available())
    });
    progress.total.store(r.size, Relaxed);
    if !manifest::verify(&final_path, &spec).is_available() {
        std::fs::create_dir_all(dir).map_err(err)?;
        if fs2::available_space(dir).is_ok_and(|n| n < r.size + 100_000) {
            return Err("Espacio insuficiente".into());
        }
        let url = w.asset_url(&r);
        let mut res = client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| e.without_url().to_string())?;
        if res.content_length().is_some_and(|len| len != r.size) {
            return Err(MISMATCH.into());
        }
        let mut tmp = tempfile::Builder::new()
            .prefix(".download-")
            .suffix(".part")
            .tempfile_in(dir)
            .map_err(err)?;
        let mut received = 0;
        while let Some(chunk) = res.chunk().await.map_err(|_| NETWORK)? {
            progress.check()?;
            received += chunk.len() as u64;
            if received > r.size {
                return Err(MISMATCH.into());
            }
            tmp.write_all(&chunk).map_err(err)?;
            progress.received.store(received, Relaxed);
        }
        if received != r.size {
            return Err(MISMATCH.into());
        }
        tmp.as_file().sync_all().map_err(err)?;
        // Close the write handle before ONNX Runtime opens the model on Windows.
        install_staged(tmp.into_temp_path(), spec, &final_path, progress)?;
    } else {
        progress.check()?;
    }

    // No cancellation point between publishing the verified file and its receipt.
    progress.received.store(r.size, Relaxed);
    local.entries.retain(|entry| entry.key != w.key);
    local.entries.push(r);
    if selects(first, &local.active, w) {
        local.active = w.key.into();
    }
    local.save(dir, w.id)?;
    if let Some(old) = previous.map(|f| dir.join(f)).filter(|p| *p != final_path) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// Capacity is advisory. Only a measured run can establish latency on this host.
#[derive(Clone, Copy)]
pub struct Capacity {
    pub free: u64,
    pub threads: usize,
}
impl Capacity {
    pub fn read() -> Self {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        let mut free = sys.available_memory();
        if cfg!(target_os = "macos") && free == 0 && sys.used_memory() > 0 {
            // sysinfo subtracts compressed pages from inactive + free on macOS.
            // That estimate can saturate at zero even with reclaimable pages.
            // Its "used" figure already accounts for compressed memory.
            free = sys
                .free_memory()
                .max(sys.total_memory().saturating_sub(sys.used_memory()));
        }
        Self {
            free,
            threads: std::thread::available_parallelism().map_or(0, usize::from),
        }
    }
    pub fn advice(self, w: Weight) -> &'static str {
        if self.free == 0 || self.threads == 0 {
            return "Sin estimación · puedes probarlo";
        }
        if self.free < w.bytes * 3 + 250_000_000 {
            return "Poca memoria libre · puedes probarlo";
        }
        if self.threads >= 4
            && self.free > w.bytes * 6 + 600_000_000
            && (w.bytes <= 85_000_000 || self.threads >= 8)
        {
            "Recomendado · recursos suficientes"
        } else {
            "Viable · prueba su rendimiento"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_listed_files_with_exact_lengths_hashes_and_revision() {
        let w = source(RGB).unwrap();
        let blob = serde_json::json!({"sha256":"a".repeat(64),"size":10});
        let ok = serde_json::json!({"id":w.repo,"sha":"b".repeat(40),"siblings":[{"rfilename":w.file,"size":10,"lfs":blob}]});
        let parse = |v: &serde_json::Value| resolve_head(w, &serde_json::to_vec(v).unwrap());
        assert!(parse(&ok).is_ok());
        for (ptr, bad) in [
            ("/id", "evil".into()),
            ("/sha", "../x".into()),
            ("/siblings/0/rfilename", "../../other.onnx".into()),
            ("/siblings/0/size", 11.into()),
            ("/siblings/0/lfs/sha256", "bad".into()),
        ] {
            let mut value = ok.clone();
            *value.pointer_mut(ptr).unwrap() = bad;
            assert!(parse(&value).is_err());
        }
    }
    #[test]
    fn rgb_sizes_have_distinct_verified_exports_and_stable_keys() {
        let all: Vec<_> = weights(RGB).collect();
        assert_eq!(all.len(), 10);
        assert_eq!(source(RGB).unwrap().key, "n");
        for tier in ["n", "s", "m", "l", "x"] {
            for precision in ["FP16", "FP32"] {
                let mut matching = all
                    .iter()
                    .filter(|w| w.key.starts_with(tier) && w.rgb_precision() == Some(precision));
                let w = *matching.next().unwrap();
                assert!(matching.next().is_none());
                assert_eq!(all.iter().filter(|v| v.key == w.key).count(), 1);
                assert_eq!(
                    all.iter()
                        .filter(|v| v.repo == w.repo && v.file == w.file)
                        .count(),
                    1
                );
                let r = Receipt {
                    key: w.key.into(),
                    revision: "a".repeat(40),
                    sha256: "b".repeat(64),
                    size: w.bytes,
                };
                let spec = w.spec(&r).unwrap();
                assert_eq!(spec.imgsz, 640);
                assert_eq!(spec.size_bytes, Some(w.bytes));
                if w.key == "n" {
                    assert_eq!(spec.output_format, "yolo-coco80");
                } else {
                    assert_eq!(spec.output_format, "detr-coco80");
                    assert_eq!(w.file, if precision == "FP16" { HF16 } else { HF });
                }
            }
        }
    }

    #[test]
    fn a_download_selects_a_first_size_or_the_one_in_use_only() {
        let n = source(RGB).unwrap();
        let s = weights(RGB).nth(1).unwrap();
        assert!(selects(true, "", s), "nothing of this model in use yet");
        assert!(
            selects(false, "", n),
            "updating the default while nothing was chosen"
        );
        assert!(
            !selects(false, "", s),
            "a second size waits for «Usar este peso»"
        );
        assert!(selects(false, "s", s), "updating the size in use");
        assert!(!selects(false, "n", s));
    }
    /// Monta dos pesos instalados del modelo RGB (`n` y `s`) en `dir` y los deja
    /// activos según `active`. Devuelve sus rutas .onnx.
    fn install_two(dir: &Path, active: &str) -> (Weight, Weight) {
        let n = source(RGB).unwrap();
        let s = weights(RGB).nth(1).unwrap();
        let receipt = |w: Weight, byte: char| Receipt {
            key: w.key.into(),
            revision: byte.to_string().repeat(40),
            sha256: byte.to_string().repeat(64),
            size: 10,
        };
        let mut local = Local::read(dir, RGB);
        for (w, byte) in [(n, 'a'), (s, 'b')] {
            let r = receipt(w, byte);
            let spec = w.spec(&r).unwrap();
            std::fs::write(dir.join(&spec.file), b"0123456789").unwrap();
            local.entries.retain(|e| e.key != w.key);
            local.entries.push(r);
        }
        local.active = active.into();
        local.save(dir, RGB).unwrap();
        (n, s)
    }

    #[test]
    fn removing_an_inactive_weight_keeps_the_active_one() {
        let dir = tempfile::tempdir().unwrap();
        let (n, s) = install_two(dir.path(), "n");
        let installed = inventory(dir.path());
        assert_eq!(installed.len(), 2);
        remove_in(dir.path(), s).unwrap();
        let installed = inventory(dir.path());
        assert_eq!(
            installed.len(),
            1,
            "{:?}",
            installed.iter().map(|i| i.weight.key).collect::<Vec<_>>()
        );
        assert_eq!(installed[0].weight, n);
        assert!(installed[0].active);
        let local = Local::read(dir.path(), RGB);
        assert_eq!(local.active, n.key);
        assert!(local.entry(s).is_none());
    }

    #[test]
    fn audit_reports_inactive_corruption_truncation_and_missing_files() {
        use manifest::Availability::*;
        let dir = tempfile::tempdir().unwrap();
        let (_, s) = install_two(dir.path(), "n");
        let all = inventory(dir.path());
        assert!(all.iter().all(|i| i.availability.is_none()));
        let inactive = all.iter().find(|i| i.weight == s).unwrap();
        let path = dir.path().join(&inactive.file);
        let check = || {
            let mut rows = audit(dir.path());
            assert_eq!(rows.len(), 2);
            let row = rows.pop().unwrap();
            assert!(!row.active);
            assert_eq!(row.weight, s);
            row.availability.unwrap()
        };
        assert!(matches!(check(), BadHash { .. }));
        // Checking one family hears every byte, and stops when told to.
        let mut read = 0;
        audit_family(dir.path(), RGB, &mut |n| {
            read += n;
            true
        });
        assert_eq!(read as u64, all.iter().map(|i| i.bytes).sum::<u64>());
        let mut chunks = 0;
        audit_family(dir.path(), RGB, &mut |_| {
            chunks += 1;
            false
        });
        assert_eq!(chunks, all.len());
        assert!(audit_family(dir.path(), "tree-photo", &mut |_| true).is_empty());
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            check(),
            BadSize {
                expected: 10,
                actual: 3
            }
        );
        std::fs::remove_file(path).unwrap();
        assert_eq!(check(), Missing);
    }

    #[test]
    fn previous_pack_keeps_exact_weights_and_flags_only_changed_exports() {
        let dir = tempfile::tempdir().unwrap();
        for id in ["megadetector-mit", "rfdetr-medium"] {
            let w = source(id).unwrap();
            let mut r = w.previous().unwrap();
            Local {
                active: r.key.clone(),
                entries: vec![r.clone()],
            }
            .save(dir.path(), id)
            .unwrap();
            let old = resolve(dir.path(), id).unwrap();
            assert_eq!(w.update_available(&old), id == "rfdetr-medium");
            assert!(old.file.contains(&r.sha256[..20]));
            r.size += 1;
            assert!(w.spec(&r).is_none());
        }
    }

    #[test]
    fn conversions_have_a_fixed_download_and_keep_legacy_imports() {
        let dir = tempfile::tempdir().unwrap();
        for id in ["megadetector-mit", "rfdetr-medium"] {
            let w = source(id).unwrap();
            let mut r = w.reference().unwrap();
            assert_eq!(
                w.asset_url(&r),
                format!(
                    "https://github.com/josete734/cometa/releases/download/{MODELS_TAG}/{id}.onnx"
                )
            );
            let default = Local::default().spec(w).unwrap();
            let new = w.spec(&r).unwrap();
            assert_ne!(default.file, new.file);
            assert_ne!(default.sha256, new.sha256);
            assert_eq!(new.size_bytes, Some(w.bytes));
            assert!(super::super::can_import(&default));
            assert!(super::super::can_import(&new));
            select_import(dir.path(), &new).unwrap();
            assert_eq!(resolve(dir.path(), id).unwrap().file, new.file);
            select_import(dir.path(), &default).unwrap();
            assert!(resolve(dir.path(), id).is_none());
            r.sha256 = "f".repeat(64);
            assert!(w.spec(&r).is_none(), "local receipt cannot change digest");
        }
    }

    #[test]
    fn every_weight_has_a_unique_source_and_handled_task() {
        use crate::detect::{DetectMode, Task};
        let mut keys = std::collections::BTreeSet::new();
        for &w in WEIGHTS {
            assert!(keys.insert((w.id, w.key)));
            assert!(SOURCES.contains(&w.id));
            assert!(w.page().starts_with("https://"));
            assert!((1..=MAX_BYTES).contains(&w.bytes));
        }
        for &id in SOURCES {
            let w = source(id).unwrap();
            let spec = Local::default().spec(w).unwrap();
            assert!(super::super::can_import(&spec));
            if w.is_export() {
                assert!(w.reference().is_some());
            } else {
                assert_eq!(spec.size_bytes, Some(w.bytes));
            }
            if spec.task == Task::Detect {
                let expected = match id {
                    "forest-smoke" | "forest-smoke-nano" | "forest-fire" | "thermal-fire" => {
                        DetectMode::Fire
                    }
                    "forest-crowns" => DetectMode::Census,
                    _ => DetectMode::Surveillance,
                };
                for mode in DetectMode::ALL {
                    let mut classes = Vec::new();
                    super::super::class_map(&spec, mode, &mut classes);
                    assert_eq!(!classes.is_empty(), mode == expected, "{id} in {mode:?}");
                }
            } else {
                assert_eq!(spec.task, Task::Classify);
                assert_eq!(spec.preprocess, manifest::Preprocess::CenterImagenet);
            }
        }
    }

    #[test]
    fn removing_the_active_weight_falls_back_to_another_installed_one() {
        let dir = tempfile::tempdir().unwrap();
        let (n, s) = install_two(dir.path(), "s");
        remove_in(dir.path(), s).unwrap();
        let local = Local::read(dir.path(), RGB);
        assert_eq!(local.active, n.key, "el testigo pasa al peso que queda");
        let resolved = resolve(dir.path(), RGB);
        assert_eq!(resolved.and_then(|m| m.sha256), Some("a".repeat(64)));
    }

    #[test]
    fn removing_the_only_active_weight_clears_selection_and_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let (n, _) = install_two(dir.path(), "s");
        remove_in(dir.path(), n).unwrap(); // inactivo: sigue habiendo `s`
        let s = weights(RGB).nth(1).unwrap();
        remove_in(dir.path(), s).unwrap(); // ahora sí el único que quedaba
        assert!(inventory(dir.path()).is_empty());
        assert!(!dir.path().join(format!("{RGB}.weights.json")).exists());
    }

    #[test]
    fn removing_a_weight_that_was_never_downloaded_is_clean() {
        let dir = tempfile::tempdir().unwrap();
        let n = source(RGB).unwrap();
        // Sin manifiesto ni archivo: no es error y no crea restos.
        remove_in(dir.path(), n).unwrap();
        assert!(!dir.path().join(format!("{RGB}.weights.json")).exists());
        // Con el otro peso instalado, el activo cae al que queda.
        let (n, s) = install_two(dir.path(), "s");
        remove_in(dir.path(), n).unwrap();
        assert_eq!(Local::read(dir.path(), RGB).active, s.key);
        // Repetir el borrado del ya borrado sigue siendo idempotente.
        remove_in(dir.path(), n).unwrap();
        assert_eq!(inventory(dir.path()).len(), 1);
    }

    #[test]
    fn cancelled_or_bad_replacement_preserves_original_and_drops_partial_file() {
        let root = tempfile::tempdir().unwrap();
        let spec = super::super::rgb_spec();
        let dest = root.path().join(&spec.file);
        std::fs::write(&dest, b"existing").unwrap();
        for cancelled in [false, true] {
            let tx = Transfer::default();
            let mut tmp = tempfile::NamedTempFile::new_in(root.path()).unwrap();
            tmp.write_all(b"truncated").unwrap();
            let path = tmp.path().to_owned();
            if cancelled {
                tx.cancel();
            }
            let error = install_staged(tmp.into_temp_path(), spec.clone(), &dest, &tx).unwrap_err();
            assert_eq!(
                error,
                if cancelled {
                    transfer::CANCELLED
                } else {
                    MISMATCH
                }
            );
            assert_eq!(std::fs::read(&dest).unwrap(), b"existing");
            assert!(!path.exists());
        }
    }

    #[test]
    fn empty_install_and_optimistic_advice() {
        let dir = tempfile::tempdir().unwrap();
        assert!(inventory(dir.path()).is_empty());
        assert!(resolve(dir.path(), RGB).is_none());
        for &w in WEIGHTS {
            assert!(Capacity {
                free: 0,
                threads: 0
            }
            .advice(w)
            .contains("probarlo"));
            assert!(Capacity {
                free: 32_000_000_000,
                threads: 12
            }
            .advice(w)
            .starts_with("Recomendado"));
        }
    }
    fn frame(file: &str) -> crate::video::RgbFrame {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../cometa/assets/demo")
            .join(file);
        let img = image::open(path).unwrap().into_rgb8();
        crate::video::RgbFrame {
            width: img.width(),
            height: img.height(),
            rgb: img.into_raw().into(),
        }
    }

    /// Check the live detector and class mapping, not just the raw ONNX tensors.
    /// Prepend a class to simulate simultaneous operation with the RGB model.
    fn example(model: &manifest::Discovered) {
        use crate::detect::{DetectMode, Detector, SafeDetector};
        let (mode, image, expected) = match model.spec.id.as_str() {
            "wildlife-na" => (DetectMode::Surveillance, "frame-13.jpg", "Bison"),
            "forest-smoke" | "forest-smoke-nano" => (DetectMode::Fire, "frame-27.jpg", "humo"),
            "bird-photo" => {
                let result = super::super::measure(model, &frame("great-tit.jpg")).unwrap();
                println!("  {:?}", result.predictions);
                assert_eq!(result.predictions[0].0, "Great tit");
                return;
            }
            _ => return,
        };
        let image = frame(image);
        let mut classes = vec!["animal".into()];
        let detector =
            SafeDetector::configured(&model.spec, model.path.clone(), mode, &mut classes);
        assert!(detector.load(), "{}", detector.reason());
        let boxes = detector
            .detect(
                &image.rgb,
                image.width,
                image.height,
                model.spec.conf_threshold,
            )
            .unwrap();
        println!(
            "  {} {:?}",
            model.spec.id,
            boxes
                .iter()
                .map(|b| (&classes[b[5] as usize], b[4]))
                .collect::<Vec<_>>()
        );
        assert!(boxes.iter().any(|b| classes[b[5] as usize] == expected));
    }

    #[test]
    #[ignore = "local check using previously installed detection and classification models"]
    fn store_offline_examples() {
        let catalog = crate::detect::Catalog::load();
        for id in [
            "wildlife-na",
            "forest-smoke",
            "forest-smoke-nano",
            "bird-photo",
        ] {
            let model = catalog.by_id(id).unwrap();
            assert!(model.is_available(), "{id} not installed");
            example(model);
        }
    }

    #[test]
    #[ignore = "local release verification: COMETA_TEST_ONNX_DIR contains the ONNX files to import"]
    fn store_offline_imports() {
        let input = std::env::var_os("COMETA_TEST_ONNX_DIR").unwrap();
        let dir = manifest::models_dir();
        assert!(dir.ends_with("store-imports"));
        let mut count = 0;
        for file in std::fs::read_dir(input).unwrap() {
            let file = file.unwrap().path();
            if file.extension().is_none_or(|ext| ext != "onnx") {
                continue;
            }
            let id = super::super::import(&file).unwrap();
            let cat = crate::detect::Catalog::load();
            let model = cat.by_id(&id).unwrap();
            assert!(model.is_available());
            assert_eq!(manifest::sha256_file(&file), model.spec.sha256);
            let result =
                super::super::measure(model, &crate::demo::gradient_frame(320, 192)).unwrap();
            if model.spec.task == crate::detect::Task::Classify {
                assert_eq!(result.predictions.len(), 3);
            }
            println!(
                "{id} {} {:.1} ms {}",
                model.spec.file, result.ms, result.provider
            );
            count += 1;
        }
        assert!(count > 0);
        assert!(audit(&dir)
            .iter()
            .all(|i| i.availability.as_ref().is_some_and(|s| s.is_available())));
    }

    #[test]
    #[ignore = "explicit network test for ONNX exports in a scratch directory"]
    fn store_round_trip() {
        let dir = manifest::models_dir();
        assert!(dir.ends_with("store-round-trip") || dir.ends_with("e2e-models"));
        let filter = std::env::var("COMETA_TEST_MODELS").ok();
        let include = |id: &str| {
            filter
                .as_ref()
                .is_none_or(|ids| ids.split(',').any(|v| v == id))
        };
        let selected_weights: Vec<_> = WEIGHTS.iter().copied().filter(|w| include(w.id)).collect();
        assert!(!selected_weights.is_empty());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Real aerial frame with bison: every RGB weight must find the animals the
        // validated end-to-end YOLO26n finds, at the same place (detr decode check).
        let bison = frame("frame-13.jpg");
        let animals = |b: &Vec<[f64; 6]>| {
            b.iter()
                .filter(|r| (14..=23).contains(&(r[5] as i64)))
                .copied()
                .collect::<Vec<_>>()
        };
        let iou = |a: &[f64; 6], b: &[f64; 6]| {
            let i = (a[2].min(b[2]) - a[0].max(b[0])).max(0.)
                * (a[3].min(b[3]) - a[1].max(b[1])).max(0.);
            i / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - i)
        };
        let mut reference: Vec<[f64; 6]> = Vec::new();
        for &w in &selected_weights {
            let progress = Transfer::default();
            rt.block_on(download(w, &progress))
                .unwrap_or_else(|e| panic!("{} {e}", w.name));
            let (done, total) = progress.progress();
            assert!(done == total && done > 0);
            // Only the first size of a model is selected by its download.
            let selected = inventory(&dir).iter().any(|i| i.weight == w && i.active);
            assert_eq!(selected, source(w.id) == Some(w), "{}", w.name);
            activate(w).unwrap();
            let cat = crate::detect::Catalog::load();
            let m = cat.by_id(w.id).unwrap();
            assert!(m.is_available());
            assert!(inventory(&dir).iter().any(|i| i.weight == w && i.active));
            let result = super::super::measure(m, &crate::demo::gradient_frame(320, 192)).unwrap();
            println!(
                "{} {} bytes {:.1} ms {}",
                w.name, done, result.ms, result.provider
            );
            example(m);
            if w.id == RGB {
                let found = animals(&super::super::measure(m, &bison).unwrap().boxes);
                println!(
                    "  {} animals {:?}",
                    found.len(),
                    found
                        .iter()
                        .map(|r| (r[5], (r[4] * 100.).round()))
                        .collect::<Vec<_>>()
                );
                if reference.is_empty() {
                    reference = found;
                    assert!(!reference.is_empty());
                } else {
                    assert!(
                        reference
                            .iter()
                            .all(|r| found.iter().any(|f| iou(r, f) > 0.5)),
                        "{} misplaces the bison",
                        w.name
                    );
                }
            }
        }
        for &id in SOURCES.iter().filter(|id| include(id)) {
            activate(source(id).unwrap()).unwrap();
        }
        assert_eq!(inventory(&dir).len(), selected_weights.len());
        assert!(audit(&dir)
            .iter()
            .all(|i| i.availability.as_ref().is_some_and(|s| s.is_available())));
    }
}
