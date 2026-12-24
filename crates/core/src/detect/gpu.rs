//! The engine that runs the models on the graphics card, on Windows. The package brings the
//! ONNX Runtime of the processor; the one with DirectML has a licence of Microsoft that does
//! not fit in it, so it comes from PyPI when the user asks for it. A bad graphics driver takes
//! down the process that uses it: before Cometa trusts it, it has to work in one of its own.
use super::{library::MISMATCH, Catalog, Detector, OnnxDetector};
use crate::transfer::{self, Transfer};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering::Relaxed},
    OnceLock,
};
use std::time::Duration;

/// `onnxruntime-directml` 1.24.4 for Python 3.12: all of them bring the same two libraries.
const URL: &str = "https://files.pythonhosted.org/packages/88/ea/33814eb0ec96775eda4c1d30b0d86e91d7d2cd0d84c66d3915aef0e06fa3/onnxruntime_directml-1.24.4-cp312-cp312-win_amd64.whl";
const SHA256: &str = "f2ecb68b7b7b259d2ef3112ae760149f9b5a1e7c0fbb73d539da6250a648a614";
pub const BYTES: u64 = 25_111_930;
pub const LICENSE: &str = "https://www.nuget.org/packages/Microsoft.AI.DirectML/1.15.4/License";
/// How Cometa calls itself to try the engine.
pub const FLAG: &str = "--try-gpu";

const FILES: [&str; 4] = [
    "onnxruntime/capi/onnxruntime.dll",
    "onnxruntime/capi/DirectML.dll",
    "onnxruntime/LICENSE",
    "onnxruntime/ThirdPartyNotices.txt",
];
const DLL: &str = "onnxruntime.dll";
/// Written once the engine has worked. Without it the folder does not count.
const MARK: &str = "ready";
/// Side of the picture of the trial.
const SIDE: u32 = 32;
const MAX_FILE: usize = 64 * 1024 * 1024;
const HERE: bool = cfg!(all(windows, target_arch = "x86_64"));
/// How long the trial may take before it counts as hung.
const LIMIT: Duration = Duration::from_secs(120);
const FAILED: &str = "La tarjeta gráfica no ha pasado la prueba. La visión sigue en el procesador.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gpu {
    /// The processor does all the work.
    Off,
    On,
    /// It has been put or taken away with the other engine running: there is one per process.
    Restart,
}

fn dir() -> PathBuf {
    crate::cred::config_dir().join("directml")
}

fn engine_in(dir: &Path) -> Option<PathBuf> {
    dir.join(MARK).is_file().then(|| dir.join(DLL))
}

/// What the disk says, kept here: the page asks from the thread that flies.
static OFFERED: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
/// Whether this process runs the downloaded engine. Empty until one of the two loads.
pub(super) static RUNS: OnceLock<bool> = OnceLock::new();

/// When Cometa opens: looks for the engine and clears what a download cut short, or one
/// removed while it was running, left behind.
pub fn start() {
    if !HERE {
        return;
    }
    let dir = dir();
    sweep_in(&dir);
    READY.store(engine_in(&dir).is_some(), Relaxed);
    OFFERED.store(!by_hand(), Relaxed);
}

/// Somebody has already chosen the engine: with the variable or with one next to the program.
fn by_hand() -> bool {
    std::env::var_os("ORT_DYLIB_PATH").is_some()
        || std::env::current_exe().is_ok_and(|exe| uses_directml(&exe.with_file_name(DLL)))
}

/// Whether the ONNX Runtime at `engine` was put there to use DirectML. Updating brings back
/// the one of the processor and leaves a `DirectML.dll` that somebody copied by hand.
fn uses_directml(engine: &Path) -> bool {
    const NAME: &[u8] = b"DirectML.dll";
    // The library is only read where that other one is: it takes 20 MB.
    engine.with_file_name("DirectML.dll").is_file()
        && std::fs::read(engine).is_ok_and(|all| {
            all.windows(NAME.len())
                .any(|at| at.eq_ignore_ascii_case(NAME))
        })
}

/// Nothing outside Windows, or where somebody has already chosen the engine by hand.
pub fn state() -> Option<Gpu> {
    let now = || state_of(READY.load(Relaxed), RUNS.get().copied());
    OFFERED.load(Relaxed).then(now)
}

fn state_of(ready: bool, runs: Option<bool>) -> Gpu {
    match runs {
        Some(runs) if runs != ready => Gpu::Restart,
        _ if ready => Gpu::On,
        _ => Gpu::Off,
    }
}

/// The downloaded engine, to use instead of the one of the package. One that no longer loads
/// goes away: the button to download it comes back.
pub(super) fn load() -> Option<ort::environment::EnvironmentBuilder> {
    let engine = HERE.then(dir).filter(|_| !by_hand());
    let engine = engine.and_then(|dir| engine_in(&dir))?;
    ort::init_from(&engine)
        .inspect_err(|e| {
            crate::logbuf::warn("detect", &format!("gpu_engine_removed err=\"{e}\""));
            remove();
        })
        .ok()
}

/// Downloads the engine, tries it on this computer and leaves it ready.
pub async fn download(progress: &Transfer, in_use: &[String]) -> Result<(), String> {
    let wheel = progress
        .run(async {
            let res = transfer::client()?.get(URL).send().await;
            transfer::tracked(
                res.map_err(|_| transfer::NETWORK)?,
                BYTES as usize,
                progress,
            )
            .await
        })
        .await?;
    genuine(&wheel)?;
    install(&dir(), &wheel, |dll| try_out(dll, in_use, progress))?;
    READY.store(true, Relaxed);
    Ok(())
}

fn genuine(wheel: &[u8]) -> Result<(), String> {
    if crate::update::sha256_hex(wheel) == SHA256 {
        Ok(())
    } else {
        Err(MISMATCH.into())
    }
}

fn install(
    dir: &Path,
    wheel: &[u8],
    works: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let put = || {
        std::fs::create_dir_all(dir).map_err(err)?;
        for path in FILES {
            let file = crate::enaire::unzip(wheel, MAX_FILE, |name| name == path.as_bytes());
            let name = path.rsplit('/').next().unwrap_or(path);
            std::fs::write(dir.join(name), file.ok().flatten().ok_or(MISMATCH)?).map_err(err)?;
        }
        works(&dir.join(DLL))?;
        std::fs::write(dir.join(MARK), SHA256).map_err(err)
    };
    let result = put();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(dir);
    }
    result
}

fn remove_in(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MARK));
    sweep_in(dir);
}

/// Back to the processor. Windows keeps the files of the engine that runs until Cometa closes.
pub fn remove() {
    READY.store(false, Relaxed);
    remove_in(&dir());
}

fn sweep_in(dir: &Path) {
    if engine_in(dir).is_none() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn try_out(dll: &Path, in_use: &[String], progress: &Transfer) -> Result<(), String> {
    progress.check()?;
    let exe = std::env::current_exe().map_err(err)?;
    let mut command = crate::proc::command(exe);
    command.arg(FLAG).arg(dll).args(in_use);
    command.stdin(std::process::Stdio::piped());
    let ran = crate::wifi::run_until(command, LIMIT, &|| progress.check().is_err());
    // Stopped on purpose is not a failure of the card.
    progress.check()?;
    match ran {
        Ok(end) if end.code == 0 => {
            crate::logbuf::info("detect", &format!("gpu_works {}", end.stdout.trim()));
            Ok(())
        }
        ran => {
            let why = ran.map(|end| format!("code={} {}", end.code, end.stdout.trim()));
            let why = why.unwrap_or_else(|e| e.to_string());
            crate::logbuf::warn("detect", &format!("gpu_failed {why}"));
            Err(FAILED.into())
        }
    }
}

/// The one who asked for the trial holds the other end of its input while it waits. If
/// Cometa closes, or dies, nobody else would end a trial that hangs on a bad driver.
fn end_with_parent() {
    std::thread::spawn(|| {
        let _ = std::io::Read::read(&mut std::io::stdin(), &mut [0]);
        std::process::exit(2);
    });
}

/// The models in use, or the default one, each with a picture of its own: an engine that
/// cannot run one of them is not for this computer.
fn runs(catalog: &Catalog, in_use: &[String]) -> Result<String, String> {
    let chosen = in_use.iter().filter_map(|id| catalog.by_id(id));
    let mut models: Vec<_> = chosen.filter(|model| model.is_available()).collect();
    if models.is_empty() {
        models.extend(catalog.default());
    }
    let lines: Result<Vec<_>, _> = models.into_iter().map(super::blank_frame).collect();
    Ok(lines?.join("; "))
}

/// What the process of the trial does: a picture through the same path as the video, and
/// then the models that are used on this computer, if it has them.
pub fn check(dll: &Path, in_use: &[String]) -> Result<String, String> {
    end_with_parent();
    std::env::set_var("ORT_DYLIB_PATH", dll);
    let model = tempfile::NamedTempFile::new().map_err(err)?;
    let model = model.into_temp_path();
    std::fs::write(&model, probe()).map_err(err)?;
    let detector = OnnxDetector::with_imgsz(Some(model.to_path_buf()), SIDE);
    if !detector.load() {
        return Err(detector.reason());
    }
    if detector.provider() != "DmlExecutionProvider" {
        return Err(format!("provider={}", detector.provider()));
    }
    sees(&detector)?;
    // One session at a time: two of DirectML can take down the driver of an integrated card.
    drop(detector);
    runs(&Catalog::load(), in_use)
}

/// One box in a white picture and none in a black one.
fn sees(detector: &OnnxDetector) -> Result<(), String> {
    for (shade, boxes) in [(255, 1), (0, 0)] {
        let picture = vec![shade; (SIDE * SIDE * 3) as usize];
        let found = detector.detect(&picture, SIDE, SIDE, 0.5)?.len();
        if found != boxes {
            return Err(format!("shade={shade} boxes={found}"));
        }
    }
    Ok(())
}

/// A model whose only box has the brightness of the picture as its score, written the way
/// ONNX files are: the number of each field, its length and its contents.
fn probe() -> Vec<u8> {
    fn field(n: u8, data: &[u8]) -> Vec<u8> {
        let (mut out, mut len) = (vec![n << 3 | 2], data.len());
        while len > 127 {
            out.push(len as u8 | 128);
            len >>= 7;
        }
        out.push(len as u8);
        out.extend(data);
        out
    }
    let number = |n: u8, value: u8| vec![n << 3, value];
    let text = |n, words: &str| field(n, words.as_bytes());
    let node = |op, inputs: &[&str], output| {
        let inputs: Vec<u8> = inputs.iter().flat_map(|name| text(1, name)).collect();
        field(1, &[inputs, text(2, output), text(4, op)].concat())
    };
    let floats = |name, dims: &[u8], values: &[f32]| {
        let dims: Vec<u8> = dims.iter().flat_map(|n| number(1, *n)).collect();
        let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        field(
            5,
            &[dims, number(2, 1), text(8, name), field(9, &raw)].concat(),
        )
    };
    let value = |n, name, dims: &[u8]| {
        let dims: Vec<u8> = dims.iter().flat_map(|n| field(1, &number(1, *n))).collect();
        let tensor = [number(1, 1), field(2, &dims)].concat();
        field(n, &[text(1, name), field(2, &field(1, &tensor))].concat())
    };
    let side = SIDE as f32;
    // Two corners, score and class: three weights for each, one per color.
    let mut weights = [0.; 6 * 3];
    weights[4 * 3..5 * 3].fill(1. / 3.);
    let graph = [
        node("GlobalAveragePool", &["x"], "mean"),
        node("Conv", &["mean", "w", "b"], "row"),
        node("Flatten", &["row"], "y"),
        text(2, "probe"),
        floats("w", &[6, 3, 1, 1], &weights),
        floats("b", &[6], &[0., 0., side, side, 0., 0.]),
        value(11, "x", &[1, 3, SIDE as u8, SIDE as u8]),
        value(12, "y", &[1, 6]),
    ];
    let opset = field(8, &number(2, 17));
    [number(1, 8), field(7, &graph.concat()), opset].concat()
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wheel with these files, without compression.
    fn wheel(files: &[&str]) -> Vec<u8> {
        let (mut zip, mut central) = (Vec::new(), Vec::new());
        for name in files {
            let data = name.as_bytes();
            let (crc, n) = (crate::enaire::crc32(data).to_le_bytes(), data.len() as u32);
            let sizes = [crc, n.to_le_bytes(), n.to_le_bytes()].concat();
            let name_len = (n as u16).to_le_bytes();
            central.extend([0x50, 0x4b, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend([&sizes[..], &name_len, &[0; 12]].concat());
            central.extend((zip.len() as u32).to_le_bytes());
            central.extend(data);
            zip.extend([0x50, 0x4b, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            zip.extend([&sizes[..], &name_len, &[0; 2], data, data].concat());
        }
        let at = (zip.len() as u32).to_le_bytes();
        let count = (files.len() as u16).to_le_bytes();
        let size = (central.len() as u32).to_le_bytes();
        zip.extend(central);
        zip.extend(
            [
                &[0x50, 0x4b, 5, 6, 0, 0, 0, 0][..],
                &count,
                &count,
                &size,
                &at,
                &[0; 2],
            ]
            .concat(),
        );
        zip
    }

    #[test]
    fn the_engine_counts_only_after_it_has_worked() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("directml");
        let all = wheel(&[&["onnxruntime/capi/other.pyd"], &FILES[..]].concat());
        assert_eq!(engine_in(&dir), None);
        install(&dir, &all, |dll| {
            assert_eq!(dll, dir.join(DLL));
            assert_eq!(std::fs::read(dll).unwrap(), FILES[0].as_bytes());
            assert_eq!(engine_in(&dir), None, "nobody may use it yet");
            Ok(())
        })
        .unwrap();
        assert_eq!(engine_in(&dir), Some(dir.join(DLL)));
        // Its two libraries, their licences and the mark: nothing else of the wheel.
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .collect::<Vec<_>>();
        names.sort_by_key(|f| f.file_name());
        let names: Vec<_> = names
            .iter()
            .map(|f| f.file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), FILES.len() + 1, "{names:?}");
        assert_eq!(
            std::fs::read(dir.join("DirectML.dll")).unwrap(),
            FILES[1].as_bytes()
        );
    }

    #[test]
    fn an_engine_that_fails_leaves_nothing_behind() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("directml");
        let failed = install(&dir, &wheel(&FILES), |_| Err("driver".into()));
        assert_eq!(failed, Err("driver".into()));
        assert!(!dir.exists());
        // Half a wheel does not even get to be tried.
        let half = install(&dir, &wheel(&FILES[..1]), |_| panic!("tried"));
        assert!(half.is_err() && !dir.exists());
        assert!(install(&dir, b"not a wheel", |_| panic!("tried")).is_err());
        assert!(genuine(&wheel(&FILES)).is_err(), "only the published file");
    }

    #[test]
    fn removing_it_works_even_with_its_files_in_use() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("directml");
        let put = || install(&dir, &wheel(&FILES), |_| Ok(())).unwrap();
        put();
        sweep_in(&dir);
        assert!(engine_in(&dir).is_some(), "what works stays");
        remove_in(&dir);
        assert!(engine_in(&dir).is_none() && !dir.exists());
        // What Windows did not let go is not an engine, and goes away at the next start.
        put();
        std::fs::remove_file(dir.join(MARK)).unwrap();
        assert_eq!(engine_in(&dir), None);
        sweep_in(&dir);
        assert!(!dir.exists());
    }

    #[test]
    fn a_change_waits_for_a_restart_only_if_the_other_engine_runs() {
        for (ready, runs, state) in [
            (false, None, Gpu::Off),
            (false, Some(false), Gpu::Off),
            (false, Some(true), Gpu::Restart),
            (true, None, Gpu::On),
            (true, Some(true), Gpu::On),
            (true, Some(false), Gpu::Restart),
        ] {
            assert_eq!(state_of(ready, runs), state, "{ready} {runs:?}");
        }
    }

    #[test]
    fn a_directml_library_left_behind_is_not_a_choice() {
        let home = tempfile::tempdir().unwrap();
        let engine = home.path().join(DLL);
        std::fs::write(home.path().join("DirectML.dll"), b"x").unwrap();
        // An update brings back the one of the processor, which does not ask for it.
        std::fs::write(&engine, b"MZ\0KERNEL32.dll\0").unwrap();
        assert!(!uses_directml(&engine));
        std::fs::write(&engine, b"MZ\0DIRECTML.dll\0KERNEL32.dll\0").unwrap();
        assert!(uses_directml(&engine));
        std::fs::remove_file(home.path().join("DirectML.dll")).unwrap();
        assert!(!uses_directml(&engine));
    }

    #[test]
    fn the_trial_ends_if_cometa_goes_away() {
        // This test is also the trial it asks for.
        if std::env::var_os("COMETA_TEST_TRIAL").is_some() {
            end_with_parent();
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        let mut command = crate::proc::command(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "detect::gpu::tests::the_trial_ends_if_cometa_goes_away",
            ])
            .env("COMETA_TEST_TRIAL", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null());
        let mut child = command.spawn().unwrap();
        std::thread::sleep(Duration::from_secs(1));
        assert!(child.try_wait().unwrap().is_none(), "it works while asked");
        drop(child.stdin.take());
        let gone = std::time::Instant::now();
        while child.try_wait().unwrap().is_none() && gone.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let end = child.try_wait().unwrap();
        let _ = child.kill();
        assert_eq!(end.and_then(|end| end.code()), Some(2), "still there");
    }

    #[test]
    fn a_model_in_use_that_does_not_run_fails_the_trial() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("broken.onnx");
        std::fs::write(&path, b"not a model").unwrap();
        let spec = super::super::manifest::builtin_manifest().models.remove(0);
        let id = spec.id.clone();
        let catalog = super::super::Catalog {
            models: vec![super::super::Discovered {
                spec,
                path,
                available: super::super::manifest::Availability::Available,
            }],
            warning: String::new(),
        };
        assert!(runs(&catalog, &[id]).is_err());
        // With no models at all there is nothing to try.
        let none = super::super::Catalog {
            models: Vec::new(),
            warning: String::new(),
        };
        assert!(runs(&none, &[]).is_ok());
    }

    #[test]
    #[ignore = "needs ONNX Runtime in ORT_DYLIB_PATH"]
    fn the_probe_sees_the_light_and_not_the_darkness() {
        let file = tempfile::NamedTempFile::new().unwrap().into_temp_path();
        std::fs::write(&file, probe()).unwrap();
        let detector = OnnxDetector::with_imgsz(Some(file.to_path_buf()), SIDE);
        assert!(detector.load(), "{}", detector.reason());
        sees(&detector).unwrap();
    }
}
