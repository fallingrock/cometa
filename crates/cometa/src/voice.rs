//! Push-to-talk del asistente. F12 solo se atiende con la pestaña del asistente
//! en foco: en el resto de la ventana la tecla no se consume. El audio no se
//! escribe en disco, en el informe ni en el diagnóstico.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cometa_core::voice::{self, BlockReason, Gates, Speech, Stop, Turn};

use crate::app::CometaApp;
use crate::i18n::t;
use crate::menu::Tab;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Idle,
    Listening,
    Transcribing,
    Consent,
    InFlight,
    NoModel,
    BadModel,
    // Built when cpal is compiled. Kept in the enum so the UI strings exist
    // even if the feature is off for a given build.
    #[allow(dead_code)]
    NoMic,
    #[allow(dead_code)]
    MicPermission,
    #[allow(dead_code)]
    MicBusy,
    #[allow(dead_code)]
    MicFailed,
    NotCompiled,
    Silence,
    Failed,
}

pub fn status_text(status: Status) -> &'static str {
    match status {
        Status::Idle => "",
        Status::Listening => t("Escuchando"),
        Status::Transcribing => t("Pasando la voz a texto en este equipo"),
        Status::Consent => {
            t("La voz local está apagada. Actívala aquí si quieres usar el micrófono.")
        }
        Status::InFlight => {
            t("La voz está desactivada en vuelo. En tierra y en el simulador sí puedes usarla.")
        }
        Status::NoModel => {
            t("No hay modelo de voz. Colócalo en la carpeta whisper de los datos de Cometa.")
        }
        Status::BadModel => t("El modelo de voz no supera la comprobación. No lo cargo."),
        Status::NoMic => t("No encuentro un micrófono."),
        Status::MicPermission => permission_text(),
        Status::MicBusy => t("El micrófono está ocupado."),
        Status::MicFailed => t("No pude abrir el micrófono."),
        Status::NotCompiled => {
            t("La captura de voz no está compilada en esta versión. Escribe la pregunta.")
        }
        Status::Silence => t("No oí ninguna pregunta."),
        Status::Failed => t("No pude transcribir. Escribe la pregunta."),
    }
}

fn permission_text() -> &'static str {
    if cfg!(windows) {
        t("Windows no muestra un aviso de micrófono. Revisa la privacidad del micrófono.")
    } else if cfg!(target_os = "macos") {
        t("macOS no ha dado permiso al micrófono.")
    } else {
        t("No hay permiso para usar el micrófono.")
    }
}

pub fn speech_text(speech: Speech) -> &'static str {
    match speech {
        Speech::Demo => t("En el simulador no consulto datos reales."),
        Speech::Enaire("off") => t("Las zonas del mapa están apagadas."),
        Speech::Enaire("review") => t("Hay zonas que conviene revisar. No es una autorización."),
        Speech::Enaire("published") => t("Hay una zona publicada cerca. No es una autorización."),
        Speech::Enaire("incomplete") => {
            t("La capa de zonas está incompleta. No es una autorización.")
        }
        Speech::Enaire(_) => t("Zonas sin comprobar. No es una autorización."),
        Speech::Weather("off") => t("El tiempo está apagado."),
        Speech::Weather("calm") => t("El viento está en calma."),
        Speech::Weather("advisory") => t("El viento pide atención."),
        Speech::Weather("limit") => t("El viento está en el límite de vuelo del Neo."),
        Speech::Weather(_) => t("No hay datos de tiempo."),
        Speech::Adsb("off") => t("El tráfico aéreo está apagado."),
        Speech::Adsb("some") => {
            t("Hay aviones cercanos en la recepción local. No es anticolisión.")
        }
        Speech::Adsb("clear") => t("No hay aviones cercanos en la recepción local."),
        Speech::Adsb(_) => t("No hay recepción de tráfico local."),
        Speech::Flight("none") => t("No hay un vuelo guardado."),
        Speech::Flight(_) => t("Hay un vuelo guardado."),
        Speech::Settings => t("Ajustes leídos, sin claves ni direcciones."),
    }
}

enum Pending {
    Text(String),
    Silence,
    Failed,
    NotCompiled,
    BadModel,
}

pub struct VoiceUi {
    ptt: voice::Ptt,
    status: Status,
    t0: Instant,
    pending: Arc<Mutex<Option<Pending>>>,
    cancel: Arc<AtomicBool>,
    working: bool,
    model_ok: bool,
    /// Where and when `model_ok` was last read from disk.
    model_checked: Option<(std::path::PathBuf, Instant)>,
    allow_hardware: bool,
    injected: Vec<f32>,
    /// Loudness of the last chunk heard, 0…1, and when the capture started.
    level: f32,
    since: Instant,
    #[cfg(feature = "local-voice")]
    mic: Option<MicSession>,
}

impl Default for VoiceUi {
    fn default() -> Self {
        Self {
            ptt: voice::Ptt::new(),
            status: Status::Idle,
            t0: Instant::now(),
            pending: Arc::new(Mutex::new(None)),
            cancel: Arc::new(AtomicBool::new(false)),
            working: false,
            model_ok: false,
            model_checked: None,
            allow_hardware: !cfg!(test),
            injected: Vec::new(),
            level: 0.0,
            since: Instant::now(),
            #[cfg(feature = "local-voice")]
            mic: None,
        }
    }
}

impl VoiceUi {
    pub fn status(&self) -> Status {
        self.status
    }

    pub fn holding(&self) -> bool {
        self.ptt.holding()
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// How long the current capture has been going on.
    pub fn seconds(&self) -> u64 {
        self.since.elapsed().as_secs()
    }

    pub fn busy(&self) -> bool {
        self.ptt.holding() || self.working
    }

    pub fn model_ready(&self) -> bool {
        self.model_ok
    }

    #[cfg(test)]
    pub(crate) fn test_hold(&mut self) {
        self.model_ok = true;
        self.ptt.press(0, None).ok();
        self.status = Status::Listening;
    }

    #[cfg(test)]
    pub(crate) fn inject(&mut self, pcm: &[f32]) {
        self.injected.extend_from_slice(pcm);
    }

    fn cancel_work(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.ptt.cancel();
        self.stop_mic();
        self.injected.clear();
        *self.pending.lock().unwrap_or_else(|err| err.into_inner()) = None;
        self.working = false;
    }

    pub fn reset(&mut self) {
        self.cancel_work();
        let _ = self.ptt.release(self.now_ms());
        self.status = Status::Idle;
    }

    pub fn on_keys(
        &mut self,
        f12: bool,
        esc: bool,
        block: Option<BlockReason>,
        model_path: &std::path::Path,
    ) -> bool {
        // Runs every frame: read the file only for a new path, a fresh F12 press or every 2 s.
        let stale = self.model_checked.as_ref().is_none_or(|(p, at)| {
            p != model_path || at.elapsed() >= std::time::Duration::from_secs(2)
        });
        if stale || (f12 && !self.ptt.holding()) {
            self.refresh_model(model_path);
        }
        let now = self.now_ms();
        if esc && self.busy() {
            self.cancel_work();
            let _ = self.ptt.release(now);
            self.status = Status::Idle;
            cometa_core::logbuf::info("voice", &voice::technical_log("cancelled"));
            return true;
        }
        if let Some(reason) = block {
            if self.busy() {
                self.cancel_work();
                let _ = self.ptt.release(now);
                cometa_core::logbuf::info("voice", &voice::technical_log("cancelled"));
            }
            self.status = status_from(Some(reason));
            return false;
        }
        if self.ptt.holding() {
            if !self.model_ok {
                self.cancel_work();
                let _ = self.ptt.release(now);
                self.status = Status::NoModel;
                return false;
            }
            self.push_audio();
            if let Some(stop) = self.ptt.poll(now) {
                self.finish(stop, model_path);
            } else if !f12 {
                if let Some(stop) = self.ptt.release(now) {
                    self.finish(stop, model_path);
                }
                self.stop_mic();
            }
            return false;
        }
        if !f12 {
            let _ = self.ptt.release(now);
            self.stop_mic();
            return false;
        }
        if !self.model_ok {
            self.status = match voice::model_header_ok(model_path) {
                Err(voice::ModelError::Magic) | Err(voice::ModelError::Digest) => Status::BadModel,
                _ => Status::NoModel,
            };
            return false;
        }
        if self.working {
            return false;
        }
        if self.ptt.press(now, None).is_ok() {
            self.status = Status::Listening;
            self.level = 0.0;
            self.since = Instant::now();
            cometa_core::logbuf::info("voice", &voice::technical_log("capture_started"));
            if let Err(fault) = self.start_mic() {
                self.ptt.cancel();
                let _ = self.ptt.release(now);
                self.status = fault;
                cometa_core::logbuf::warn("voice", &voice::technical_log("capture_failed"));
            }
        }
        false
    }

    pub fn take_text(&mut self) -> Option<Result<String, Status>> {
        let pending = self.pending.lock().ok()?.take()?;
        self.working = false;
        match pending {
            Pending::Text(text) => {
                self.status = Status::Idle;
                Some(Ok(text))
            }
            Pending::Silence => {
                self.status = Status::Silence;
                Some(Err(Status::Silence))
            }
            Pending::NotCompiled => {
                self.status = Status::NotCompiled;
                Some(Err(Status::NotCompiled))
            }
            Pending::BadModel => {
                self.status = Status::BadModel;
                Some(Err(Status::BadModel))
            }
            Pending::Failed => {
                self.status = Status::Failed;
                Some(Err(Status::Failed))
            }
        }
    }

    fn append_mic(&mut self, pcm: &mut Vec<f32>) {
        #[cfg(feature = "local-voice")]
        if let Some(mic) = &self.mic {
            pcm.extend(mic.drain());
            if mic.fault() == Some(MicFault::Permission) {
                self.status = Status::MicPermission;
            }
        }
        #[cfg(not(feature = "local-voice"))]
        let _ = pcm;
    }

    fn refresh_model(&mut self, path: &std::path::Path) {
        self.model_ok = voice::model_header_ok(path).is_ok();
        self.model_checked = Some((path.to_path_buf(), Instant::now()));
    }

    fn now_ms(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }

    fn push_audio(&mut self) {
        let mut pcm = std::mem::take(&mut self.injected);
        self.append_mic(&mut pcm);
        if !pcm.is_empty() {
            let power = pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len() as f32;
            // Speech sits far below full scale.
            self.level = (power.sqrt() * 6.0).min(1.0);
        }
        self.ptt.push(&pcm);
    }

    fn finish(&mut self, stop: Stop, model_path: &std::path::Path) {
        self.stop_mic();
        match stop {
            Stop::Cancelled => {
                self.status = Status::Idle;
            }
            Stop::Silence => {
                self.status = Status::Silence;
                cometa_core::logbuf::info("voice", &voice::technical_log("silence"));
            }
            Stop::Speech(pcm) => {
                if voice::is_silence(&pcm) {
                    self.status = Status::Silence;
                    cometa_core::logbuf::info("voice", &voice::technical_log("silence"));
                    return;
                }
                self.spawn_transcribe(pcm, model_path.to_path_buf());
            }
        }
    }

    fn spawn_transcribe(&mut self, pcm: Vec<f32>, path: std::path::PathBuf) {
        self.status = Status::Transcribing;
        self.working = true;
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&self.cancel);
        let slot = Arc::clone(&self.pending);
        let language = crate::i18n::language_code().to_string();
        std::thread::Builder::new()
            .name("cometa-voice".into())
            .spawn(move || {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let outcome = if voice::is_silence(&pcm) {
                    Pending::Silence
                } else {
                    match voice::transcribe_pcm_with_cancel(
                        &path,
                        &pcm,
                        Some(language.as_str()),
                        Some(cancel.as_ref()),
                    ) {
                        Err(err) if err == "cancelled" => return,
                        Ok(text) if text.trim().is_empty() => Pending::Silence,
                        Ok(text) => Pending::Text(text),
                        Err(err) if err == "silence" => Pending::Silence,
                        Err(err) if err == "not_compiled" => Pending::NotCompiled,
                        Err(err) if err.starts_with("model_rejected") => Pending::BadModel,
                        Err(_) => Pending::Failed,
                    }
                };
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                cometa_core::logbuf::info("voice", &voice::technical_log("capture_finished"));
                if let Ok(mut guard) = slot.lock() {
                    if !cancel.load(Ordering::SeqCst) {
                        *guard = Some(outcome);
                    }
                }
            })
            .ok();
    }

    fn start_mic(&mut self) -> Result<(), Status> {
        if !self.allow_hardware {
            return Ok(());
        }
        #[cfg(feature = "local-voice")]
        {
            self.mic = Some(MicSession::start().map_err(status_from_fault)?);
            Ok(())
        }
        #[cfg(not(feature = "local-voice"))]
        {
            Err(Status::NotCompiled)
        }
    }

    fn stop_mic(&mut self) {
        #[cfg(feature = "local-voice")]
        {
            self.mic = None;
        }
    }
}

fn status_from(reason: Option<BlockReason>) -> Status {
    match reason {
        Some(BlockReason::InFlight) => Status::InFlight,
        Some(BlockReason::Consent) => Status::Consent,
        Some(BlockReason::Motors)
        | Some(BlockReason::Alert)
        | Some(BlockReason::Paused)
        | Some(BlockReason::Dialog)
        | Some(BlockReason::Unfocused)
        | None => Status::Idle,
    }
}

pub fn gates(app: &CometaApp, focused: bool) -> Option<BlockReason> {
    voice::block_reason(&Gates {
        focused,
        dialog: app.confirm.is_some() || app.send_diag.is_some() || app.stream.confirming(),
        motors: app.demo.is_none() && app.snapshot.motors_running(),
        alert: app.voice_alert(),
        paused: app.demo_paused,
        real_flight: app.maybe_flying(),
        consented: app.settings.voice_enabled,
    })
}

pub fn assistant_surface(app: &CometaApp) -> bool {
    app.menu_open && app.menu_tab == Tab::Assistant && !app.map_studio.open
}

/// La frase que se lee es una plantilla traducida, no texto libre del modelo.
pub fn reply_template(turn: &Turn) -> String {
    match turn {
        Turn::Refused => t("No puedo pilotar ni confirmar una acción. Solo leo datos.").to_string(),
        Turn::NoMatch => t(
            "No reconocí una consulta de solo lectura. Prueba con el tiempo, las zonas, el tráfico, el último vuelo o los ajustes.",
        )
        .to_string(),
        Turn::Answered { results, truncated } => {
            let mut lines: Vec<&str> = results.iter().map(|result| speech_text(result.speech)).collect();
            let off = |one: Speech| matches!(one, Speech::Enaire("off") | Speech::Weather("off") | Speech::Adsb("off"));
            if results.iter().any(|result| off(result.speech)) {
                lines.push(t("Se enciende en Ajustes, Espacio aéreo."));
            }
            if *truncated {
                lines.push(t("Solo consulto dos cosas a la vez."));
            }
            lines.join(" ")
        }
    }
}

pub fn speak_template(text: &str) {
    if cfg!(test) || std::env::var_os("COMETA_NO_AUDIO").is_some() {
        return;
    }
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 400 {
        return;
    }
    if text
        .chars()
        .any(|ch| matches!(ch, '$' | '`' | '"' | '\n' | '\r' | ';'))
    {
        return;
    }
    cometa_core::logbuf::info(
        "voice",
        &format!("tts_started chars={}", text.chars().count()),
    );
    #[cfg(target_os = "macos")]
    {
        let _ = cometa_core::proc::command("say")
            .arg(text)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let escaped = text.replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('{escaped}')"
        );
        let _ = cometa_core::proc::command("powershell")
            .args(["-NoProfile", "-Command", &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

#[cfg(feature = "local-voice")]
struct MicSession {
    _stream: cpal::Stream,
    acc: Arc<Mutex<Acc>>,
}

#[cfg(feature = "local-voice")]
struct Acc {
    pcm: Vec<f32>,
    prev: f32,
    have_prev: bool,
    phase: f64,
    fault: Option<MicFault>,
}

#[cfg(feature = "local-voice")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum MicFault {
    NoDevice,
    Permission,
    Busy,
    Unsupported,
    Failed,
}

#[cfg(feature = "local-voice")]
impl MicSession {
    fn start() -> Result<Self, MicFault> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or(MicFault::NoDevice)?;
        let supported = device
            .default_input_config()
            .map_err(|err| fault_kind(err.kind()))?;
        let channels = supported.channels() as usize;
        let rate = supported.sample_rate();
        let format = supported.sample_format();
        let acc = Arc::new(Mutex::new(Acc {
            pcm: Vec::new(),
            prev: 0.0,
            have_prev: false,
            phase: 0.0,
            fault: None,
        }));
        let config = supported.config();
        let stream = match format {
            cpal::SampleFormat::F32 => {
                let samples = Arc::clone(&acc);
                let faults = Arc::clone(&acc);
                device.build_input_stream(
                    config,
                    move |data: &[f32], _| push_input(&samples, data, channels, rate),
                    move |err| note_fault(&faults, err),
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let samples = Arc::clone(&acc);
                let faults = Arc::clone(&acc);
                device.build_input_stream(
                    config,
                    move |data: &[i16], _| {
                        let mono: Vec<f32> =
                            data.iter().map(|sample| *sample as f32 / 32768.0).collect();
                        push_input(&samples, &mono, channels, rate);
                    },
                    move |err| note_fault(&faults, err),
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let samples = Arc::clone(&acc);
                let faults = Arc::clone(&acc);
                device.build_input_stream(
                    config,
                    move |data: &[u16], _| {
                        let mono: Vec<f32> = data
                            .iter()
                            .map(|sample| (*sample as f32 - 32768.0) / 32768.0)
                            .collect();
                        push_input(&samples, &mono, channels, rate);
                    },
                    move |err| note_fault(&faults, err),
                    None,
                )
            }
            _ => return Err(MicFault::Unsupported),
        }
        .map_err(|err| fault_kind(err.kind()))?;
        stream.play().map_err(|err| fault_kind(err.kind()))?;
        Ok(Self {
            _stream: stream,
            acc,
        })
    }

    fn drain(&self) -> Vec<f32> {
        self.acc
            .lock()
            .map(|mut guard| std::mem::take(&mut guard.pcm))
            .unwrap_or_default()
    }

    fn fault(&self) -> Option<MicFault> {
        self.acc.lock().ok().and_then(|guard| guard.fault)
    }
}

#[cfg(feature = "local-voice")]
fn push_input(acc: &Arc<Mutex<Acc>>, data: &[f32], channels: usize, rate: u32) {
    let Ok(mut guard) = acc.lock() else {
        return;
    };
    let mut mono = Vec::new();
    voice::downmix(data, channels.max(1), &mut mono);
    let Acc {
        pcm,
        prev,
        have_prev,
        phase,
        fault: _,
    } = &mut *guard;
    voice::push_resampled(pcm, prev, have_prev, phase, &mono, rate);
}

#[cfg(feature = "local-voice")]
fn note_fault(acc: &Arc<Mutex<Acc>>, err: cpal::Error) {
    if let Ok(mut guard) = acc.lock() {
        guard.fault = Some(fault_kind(err.kind()));
    }
}

#[cfg(feature = "local-voice")]
fn fault_kind(kind: cpal::ErrorKind) -> MicFault {
    match kind {
        cpal::ErrorKind::PermissionDenied => MicFault::Permission,
        cpal::ErrorKind::DeviceBusy => MicFault::Busy,
        cpal::ErrorKind::DeviceNotAvailable => MicFault::NoDevice,
        cpal::ErrorKind::UnsupportedConfig | cpal::ErrorKind::UnsupportedOperation => {
            MicFault::Unsupported
        }
        _ => MicFault::Failed,
    }
}

#[cfg(feature = "local-voice")]
fn status_from_fault(fault: MicFault) -> Status {
    match fault {
        MicFault::NoDevice => Status::NoMic,
        MicFault::Permission => Status::MicPermission,
        MicFault::Busy => Status::MicBusy,
        MicFault::Unsupported | MicFault::Failed => Status::MicFailed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_or_escape_cancels_a_pending_transcription() {
        let mut voice = VoiceUi::default();
        voice.test_hold();
        voice.inject(&[0.4; 800]);
        let path = std::path::Path::new("missing-model.bin");
        assert!(!voice.on_keys(false, false, Some(BlockReason::InFlight), path));
        assert!(!voice.busy());
        assert!(voice.take_text().is_none());
        assert_eq!(voice.status(), Status::InFlight);

        voice.test_hold();
        voice.inject(&[0.4; 800]);
        assert!(voice.on_keys(false, true, None, path));
        assert!(!voice.busy());
        assert!(voice.take_text().is_none());
        assert_eq!(voice.status(), Status::Idle);
    }

    /// `on_keys` runs every frame: the model file is not re-read on each one.
    #[test]
    fn model_header_is_not_rechecked_every_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.bin");
        let mut voice = VoiceUi::default();
        voice.on_keys(false, false, None, &path);
        assert!(!voice.model_ready());
        let mut bytes = std::fs::File::create(&path).unwrap();
        std::io::Write::write_all(&mut bytes, b"ggml").unwrap();
        bytes.set_len(voice::MODEL_BYTES).unwrap();
        voice.on_keys(false, false, None, &path);
        assert!(!voice.model_ready(), "re-read the model on a plain frame");
        voice.on_keys(true, false, None, &path);
        assert!(
            voice.model_ready(),
            "F12 must see the model that just appeared"
        );
    }

    #[test]
    fn escape_drops_audio_before_any_reply() {
        let mut voice = VoiceUi::default();
        voice.ptt.press(0, None).unwrap();
        voice.inject(&[0.4; 800]);
        let path = std::path::Path::new("missing-model.bin");
        assert!(voice.on_keys(true, true, None, path));
        assert!(!voice.holding());
        assert!(voice.injected.is_empty());
        assert!(voice.take_text().is_none());
    }

    /// Two services off are one place to go, not two; one that is on needs no directions.
    #[test]
    fn an_answer_about_something_off_says_once_where_it_is_turned_on() {
        use cometa_core::voice::{Tool, ToolResult};
        let answer = |speeches: &[Speech]| {
            let result = |speech: &Speech| ToolResult {
                tool: Tool::SettingsSnapshot,
                body: String::new(),
                speech: *speech,
            };
            reply_template(&Turn::Answered {
                results: speeches.iter().map(result).collect(),
                truncated: false,
            })
        };
        let place = t("Se enciende en Ajustes, Espacio aéreo.");
        let both = answer(&[Speech::Weather("off"), Speech::Adsb("off")]);
        assert_eq!(both.matches(place).count(), 1, "{both}");
        assert!(!answer(&[Speech::Settings]).contains(place));
    }

    #[test]
    fn f12_without_consent_does_not_listen() {
        let mut voice = VoiceUi::default();
        let path = std::path::Path::new("missing-model.bin");
        assert!(!voice.on_keys(true, false, Some(BlockReason::Consent), path));
        assert!(!voice.holding());
        assert_eq!(voice.status(), Status::Consent);
    }
}
