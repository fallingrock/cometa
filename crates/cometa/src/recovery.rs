//! Offline recovery of the original stream. Never run a modal file picker or
//! FFmpeg on the frame loop, and let an already started conversion finish.
use crate::{
    app::{open_path, CometaApp},
    i18n::t,
    theme::{Tone, AMB, CONTROL_H_SM, GRN, MUT},
    widgets::{self, Kind},
};
use futures::{future::BoxFuture, FutureExt};
use std::{path::PathBuf, thread::JoinHandle, time::Duration};

const TITLE: &str = "Recuperar MP4";
const OFFLINE: &str = "Desconecta el dron y la capturadora para recuperar vídeo.";
const FAILED: &str = "No se pudo crear el MP4. Comprueba el HEVC y el espacio disponible.";
const EXISTS: &str = "La copia recuperada ya existe. Se ha conservado.";
const SAVED: &str = "MP4 guardado junto al original.";

#[derive(Default)]
pub struct Recovery {
    picker: Option<BoxFuture<'static, Option<PathBuf>>>,
    worker: Option<JoinHandle<Result<PathBuf, &'static str>>>,
    result: Option<Result<PathBuf, &'static str>>,
}

fn available(app: &CometaApp) -> bool {
    app.controller.idle_for_demo()
        && !app.snapshot.recording
        && !app.recorder.active()
        && app.capture.is_none()
}

fn recover(path: PathBuf) -> Result<PathBuf, &'static str> {
    cometa_core::decode::recover_hevc(&path).map_err(|_| {
        if path
            .with_extension("recovered.mp4")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file())
        {
            EXISTS
        } else {
            FAILED
        }
    })
}

impl Recovery {
    fn poll(&mut self, offline: bool) -> Option<(&'static str, Tone)> {
        if let Some(picker) = &mut self.picker {
            let path = picker.as_mut().now_or_never()?;
            self.picker = None;
            let path = path?;
            if !offline {
                self.result = Some(Err(OFFLINE));
                return Some((OFFLINE, Tone::Warn));
            }
            match std::thread::Builder::new()
                .name("cometa-recover".into())
                .spawn(move || recover(path))
            {
                Ok(worker) => self.worker = Some(worker),
                Err(_) => {
                    self.result = Some(Err(FAILED));
                    return Some((FAILED, Tone::Warn));
                }
            }
        }
        if self.worker.as_ref().is_some_and(|job| job.is_finished()) {
            self.finish();
            return Some(match self.result.as_ref()? {
                Ok(_) => (SAVED, Tone::Ok),
                Err(reason) => (*reason, Tone::Warn),
            });
        }
        None
    }

    pub fn finish(&mut self) {
        self.picker = None;
        if let Some(job) = self.worker.take() {
            self.result = Some(job.join().unwrap_or(Err(FAILED)));
        }
    }
}

pub fn tick(app: &mut CometaApp, ctx: &egui::Context) {
    if app.recovery.picker.is_none() && app.recovery.worker.is_none() {
        return;
    }
    if let Some((message, tone)) = app.recovery.poll(available(app)) {
        app.toast(t(message), tone);
    } else {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

pub fn settings(app: &mut CometaApp, ui: &mut egui::Ui) {
    let offline = available(app);
    let task = &mut app.recovery;
    widgets::section(ui, TITLE, |ui| {
        if task.worker.is_some() {
            ui.label(t("Creando MP4…"));
            return;
        }
        if !offline {
            ui.colored_label(MUT, t(OFFLINE));
            return;
        }
        ui.label(t("Elige un .hevc de Cometa. Se guardará una copia .recovered.mp4 a 30 fps en la misma carpeta."));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if widgets::pill_button(ui, "Elegir .hevc…", Kind::Normal, task.picker.is_none())
                .clicked()
            {
                task.result = None;
                task.picker = Some(
                    rfd::AsyncFileDialog::new()
                        .set_title(t(TITLE))
                        .add_filter("HEVC", &["hevc"])
                        .pick_file()
                        .map(|file| file.map(|f| f.path().to_owned()))
                        .boxed(),
                );
            }
            match &task.result {
                Some(Ok(path)) => {
                    ui.colored_label(GRN, t(SAVED));
                    if let Some(dir) = path.parent() {
                        if widgets::pill_button(ui, "Abrir carpeta", Kind::Ghost, true).clicked() {
                            open_path(dir);
                        }
                    }
                }
                Some(Err(message)) => {
                    ui.colored_label(AMB, t(message));
                }
                None => {}
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_picker_or_new_live_session_cannot_launch_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("flight.hevc");
        std::fs::write(&path, b"recording").unwrap();
        let mut task = Recovery {
            picker: Some(std::future::ready(None).boxed()),
            ..Default::default()
        };
        assert_eq!(task.poll(true), None);
        assert!(task.picker.is_none() && task.worker.is_none());
        task.picker = Some(std::future::ready(Some(path.clone())).boxed());
        assert_eq!(task.poll(false), Some((OFFLINE, Tone::Warn)));
        assert!(task.worker.is_none());
        assert_eq!(std::fs::read(path).unwrap(), b"recording");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    #[ignore = "requires FFmpeg CLI with libx265"]
    fn recover_closed_hevc_via_the_offline_worker() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("Vídeo de prueba.HEVC");
        assert!(std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=128x72:rate=30:duration=1",
                "-c:v",
                "libx265",
                "-x265-params",
                "log-level=none:bframes=0",
                "-f",
                "hevc"
            ])
            .arg(&src)
            .status()
            .unwrap()
            .success());
        let raw = std::fs::read(&src).unwrap();
        let mut task = Recovery {
            picker: Some(std::future::ready(Some(src.clone())).boxed()),
            ..Default::default()
        };
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while task.poll(true).is_none() {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        let out = task.result.unwrap().unwrap();
        assert_eq!(out, src.with_extension("recovered.mp4"));
        assert_eq!(std::fs::read(&src).unwrap(), raw);
        // Equal frame counts alone miss replacements or reordering. Decode
        // every frame without allowing ffmpeg to duplicate or discard any.
        let decode = |path: &std::path::Path| {
            let result = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-xerror", "-i"])
                .arg(path)
                .args([
                    "-fps_mode",
                    "passthrough",
                    "-pix_fmt",
                    "yuv420p",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap();
            assert!(result.status.success() && result.stderr.is_empty());
            assert_eq!(result.stdout.len(), 30 * 128 * 72 * 3 / 2);
            result.stdout
        };
        assert!(decode(&src) == decode(&out), "recovered frames changed");
        let check = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=nb_read_frames",
                "-of",
                "csv=p=0",
            ])
            .arg(out)
            .output()
            .unwrap();
        assert!(check.status.success() && check.stderr.is_empty());
        assert_eq!(String::from_utf8_lossy(&check.stdout).trim(), "30");
    }

    #[test]
    fn exit_waits_for_confirmed_conversion_and_preserves_a_previous_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("flight.hevc");
        let copy = path.with_extension("recovered.mp4");
        std::fs::write(&path, b"original").unwrap();
        std::fs::write(&copy, b"previous").unwrap();
        let mut task = Recovery {
            picker: Some(std::future::ready(Some(path.clone())).boxed()),
            ..Default::default()
        };
        task.poll(true);
        task.finish();
        assert_eq!(task.result, Some(Err(EXISTS)));
        assert_eq!(std::fs::read(copy).unwrap(), b"previous");
        assert_eq!(std::fs::read(path).unwrap(), b"original");
    }
}
