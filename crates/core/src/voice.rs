//! Voz local del asistente: comprobación del modelo, push-to-talk y consultas
//! de solo lectura. El audio vive en RAM. Este módulo no descarga el modelo,
//! no abre la red y no puede construir una orden de vuelo.
//!
//! # Vuelo
//!
//! `VOICE_IN_FLIGHT_MEASURED` permanece en `false` hasta que exista una medición
//! p95 en la Legion (enchufada y a batería, al menos 10 minutos y mejor 30) con
//! vídeo, detección, imagen en imagen, emisión y voz. Si el p95 de la interfaz
//! sigue dentro de presupuesto, se puede poner la constante a `true` y revisar
//! el presupuesto otra vez. Un ajuste guardado no salta esta constante: en
//! vuelo real la voz sigue apagada y la demo y la tierra sí pueden usarla.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// 16 kHz mono f32, el formato que acepta whisper.
pub const SAMPLE_RATE: u32 = 16_000;
/// Tope de una pulsación: 8 s.
pub const MAX_CAPTURE_MS: u64 = 8_000;
pub const MAX_SAMPLES: usize = SAMPLE_RATE as usize * 8;
pub const MAX_TOOL_CALLS: usize = 2;
pub const MAX_ARG_BYTES: usize = 64;
pub const MAX_RESULT_BYTES: usize = 4 * 1024;

pub const MODEL_FILE: &str = "ggml-base-q5_1.bin";
pub const MODEL_REL: &str = "whisper/ggml-base-q5_1.bin";
pub const MODEL_BYTES: u64 = 59_707_625;
pub const MODEL_SHA256: &str = "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898";
const GGML_MAGIC: &[u8] = b"ggml";

/// Sin medición p95 en este entorno. Ver el comentario del módulo.
pub const VOICE_IN_FLIGHT_MEASURED: bool = false;

/// Un vuelo real bloquea la voz mientras no haya medición.
pub fn flight_blocks_voice(real_flight: bool) -> bool {
    real_flight && !VOICE_IN_FLIGHT_MEASURED
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    Consent,
    Unfocused,
    Dialog,
    Motors,
    Alert,
    Paused,
    InFlight,
}

#[derive(Debug, Clone, Copy)]
pub struct Gates {
    pub focused: bool,
    pub dialog: bool,
    pub motors: bool,
    pub alert: bool,
    pub paused: bool,
    pub real_flight: bool,
    pub consented: bool,
}

pub fn block_reason(gates: &Gates) -> Option<BlockReason> {
    if !gates.consented {
        return Some(BlockReason::Consent);
    }
    if !gates.focused {
        return Some(BlockReason::Unfocused);
    }
    if gates.dialog {
        return Some(BlockReason::Dialog);
    }
    if gates.paused {
        return Some(BlockReason::Paused);
    }
    if gates.alert {
        return Some(BlockReason::Alert);
    }
    if gates.motors {
        return Some(BlockReason::Motors);
    }
    if flight_blocks_voice(gates.real_flight) {
        return Some(BlockReason::InFlight);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelError {
    Missing,
    Size,
    Magic,
    Digest,
    Io,
}

impl ModelError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Size => "size",
            Self::Magic => "magic",
            Self::Digest => "digest",
            Self::Io => "io",
        }
    }
}

/// Ruta del modelo. Vacía: `whisper/ggml-base-q5_1.bin` bajo la carpeta de datos.
/// Cometa no descarga el fichero.
pub fn model_path(configured: &str) -> PathBuf {
    let trimmed = configured.trim();
    if trimmed.is_empty() {
        crate::cred::config_dir().join(MODEL_REL)
    } else {
        PathBuf::from(trimmed)
    }
}

/// Identidad publicada del modelo, sin leer el disco.
pub fn model_identity_ok(len: u64, magic: &[u8], sha256_hex: &str) -> Result<(), ModelError> {
    if len != MODEL_BYTES {
        return Err(ModelError::Size);
    }
    if magic != GGML_MAGIC {
        return Err(ModelError::Magic);
    }
    if !sha256_hex.eq_ignore_ascii_case(MODEL_SHA256) {
        return Err(ModelError::Digest);
    }
    Ok(())
}

/// Tamaño y magic. No calcula el hash: eso ocurre justo antes de cargar.
pub fn model_header_ok(path: &Path) -> Result<(), ModelError> {
    let meta = std::fs::metadata(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            ModelError::Missing
        } else {
            ModelError::Io
        }
    })?;
    if meta.len() != MODEL_BYTES {
        return Err(ModelError::Size);
    }
    let mut file = File::open(path).map_err(|_| ModelError::Io)?;
    let mut magic = [0_u8; 4];
    file.read_exact(&mut magic).map_err(|_| ModelError::Io)?;
    if magic != *b"ggml" {
        return Err(ModelError::Magic);
    }
    Ok(())
}

/// Tamaño, magic `ggml` y SHA-256. No carga el modelo en un segundo buffer.
pub fn verify_model(path: &Path) -> Result<(), ModelError> {
    model_header_ok(path)?;
    let mut file = File::open(path).map_err(|_| ModelError::Io)?;
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|_| ModelError::Io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hex_encode(&hasher.finalize());
    if !digest.eq_ignore_ascii_case(MODEL_SHA256) {
        return Err(ModelError::Digest);
    }
    Ok(())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// RMS y pico bajos, o un buffer vacío: no hay que llamar al modelo.
pub fn is_silence(pcm: &[f32]) -> bool {
    if pcm.is_empty() {
        return true;
    }
    let mut sum = 0.0_f64;
    let mut peak = 0.0_f32;
    for sample in pcm {
        let abs = sample.abs();
        if abs > peak {
            peak = abs;
        }
        let value = f64::from(*sample);
        sum += value * value;
    }
    let rms = (sum / pcm.len() as f64).sqrt();
    peak < 0.02 && rms < 0.008
}

pub trait Transcriber {
    fn transcribe(&mut self, pcm: &[f32], language: Option<&str>) -> Result<String, String>;
}

/// El silencio no llega al modelo. Un resultado vacío tampoco se inventa.
pub fn transcribe_if_speech<T: Transcriber>(
    pcm: &[f32],
    language: Option<&str>,
    model: &mut T,
) -> Result<Option<String>, String> {
    if is_silence(pcm) {
        return Ok(None);
    }
    let text = model.transcribe(pcm, language)?;
    if text.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

/// Mezcla a mono. `channels == 0` no añade muestras.
pub fn downmix(frame: &[f32], channels: usize, out: &mut Vec<f32>) {
    if channels == 0 {
        return;
    }
    if channels == 1 {
        out.extend_from_slice(frame);
        return;
    }
    for chunk in frame.chunks(channels) {
        if chunk.is_empty() {
            continue;
        }
        let sum: f32 = chunk.iter().copied().sum();
        out.push(sum / chunk.len() as f32);
    }
}

/// Remuestrea a 16 kHz. `phase` es el avance en muestras de entrada hasta la
/// próxima salida; `prev` es la muestra anterior del flujo.
pub fn push_resampled(
    out: &mut Vec<f32>,
    prev: &mut f32,
    have_prev: &mut bool,
    phase: &mut f64,
    input: &[f32],
    in_rate: u32,
) {
    if input.is_empty() || in_rate == 0 {
        return;
    }
    if in_rate == SAMPLE_RATE {
        out.extend_from_slice(input);
    } else {
        let step = f64::from(in_rate) / f64::from(SAMPLE_RATE);
        for (i, &sample) in input.iter().enumerate() {
            let left = if i == 0 {
                if *have_prev {
                    *prev
                } else {
                    sample
                }
            } else {
                input[i - 1]
            };
            while *phase < 1.0 {
                let mixed = left + (sample - left) * (*phase as f32);
                out.push(mixed);
                *phase += step;
            }
            *phase -= 1.0;
        }
    }
    if let Some(last) = input.last() {
        *prev = *last;
        *have_prev = true;
    }
    if out.len() > MAX_SAMPLES {
        let drop_n = out.len() - MAX_SAMPLES;
        out.drain(..drop_n);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    Cancelled,
    Silence,
    Speech(Vec<f32>),
}

#[derive(Debug)]
enum Phase {
    Idle,
    Holding { start_ms: u64 },
    WaitUp,
}

/// Pulsar y soltar. El reloj entra en milisegundos para poder probar el tope
/// de 8 s sin esperar y sin micrófono.
#[derive(Debug)]
pub struct Ptt {
    phase: Phase,
    samples: Vec<f32>,
}

impl Default for Ptt {
    fn default() -> Self {
        Self::new()
    }
}

impl Ptt {
    pub fn new() -> Self {
        Self {
            phase: Phase::Idle,
            samples: Vec::new(),
        }
    }

    pub fn holding(&self) -> bool {
        matches!(self.phase, Phase::Holding { .. })
    }

    pub fn press(&mut self, now_ms: u64, block: Option<BlockReason>) -> Result<(), BlockReason> {
        if !matches!(self.phase, Phase::Idle) {
            return Ok(());
        }
        if let Some(reason) = block {
            return Err(reason);
        }
        self.samples.clear();
        self.phase = Phase::Holding { start_ms: now_ms };
        Ok(())
    }

    pub fn push(&mut self, pcm: &[f32]) {
        if !self.holding() {
            return;
        }
        let room = MAX_SAMPLES.saturating_sub(self.samples.len());
        self.samples.extend(pcm.iter().copied().take(room));
    }

    /// Esc: suelta las muestras y no produce audio. La tecla sigue bajada
    /// hasta `release`, para no reabrir la captura en el mismo gesto.
    pub fn cancel(&mut self) -> bool {
        if !self.holding() {
            return false;
        }
        self.samples.clear();
        self.phase = Phase::WaitUp;
        true
    }

    /// El tope de 8 s cierra la captura una sola vez.
    pub fn poll(&mut self, now_ms: u64) -> Option<Stop> {
        let Phase::Holding { start_ms } = self.phase else {
            return None;
        };
        if now_ms.saturating_sub(start_ms) < MAX_CAPTURE_MS {
            return None;
        }
        let stop = self.take_stop();
        self.phase = Phase::WaitUp;
        Some(stop)
    }

    pub fn release(&mut self, now_ms: u64) -> Option<Stop> {
        let _ = now_ms;
        match self.phase {
            Phase::Holding { .. } => {
                let stop = self.take_stop();
                self.phase = Phase::Idle;
                Some(stop)
            }
            Phase::WaitUp => {
                self.phase = Phase::Idle;
                None
            }
            Phase::Idle => None,
        }
    }

    fn take_stop(&mut self) -> Stop {
        let samples = std::mem::take(&mut self.samples);
        if is_silence(&samples) {
            Stop::Silence
        } else {
            Stop::Speech(samples)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    EnaireZone,
    WeatherNow,
    AdsbNearby,
    LastFlight,
    SettingsSnapshot,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::EnaireZone => "enaire_zone",
            Self::WeatherNow => "weather_now",
            Self::AdsbNearby => "adsb_nearby",
            Self::LastFlight => "last_flight",
            Self::SettingsSnapshot => "settings_snapshot",
        }
    }

    pub const ALL: [Self; 5] = [
        Self::EnaireZone,
        Self::WeatherNow,
        Self::AdsbNearby,
        Self::LastFlight,
        Self::SettingsSnapshot,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speech {
    Demo,
    Enaire(&'static str),
    Weather(&'static str),
    Adsb(&'static str),
    Flight(&'static str),
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    pub tool: Tool,
    pub body: String,
    pub speech: Speech,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    Refused,
    NoMatch,
    Answered {
        results: Vec<ToolResult>,
        truncated: bool,
    },
}

/// Hechos ya saneados. La voz no lee anillos, hex ICAO ni claves.
#[derive(Debug, Clone)]
pub struct Facts {
    pub demo: bool,
    pub enaire: String,
    pub weather: String,
    pub wind_ms: Option<u16>,
    pub adsb_off: bool,
    pub adsb_count: Option<u16>,
    pub flight_saved: bool,
    pub flight_day: Option<String>,
    pub gain_pct: u8,
    pub provider: String,
    pub voice_on: bool,
    pub model_ready: bool,
}

impl Default for Facts {
    fn default() -> Self {
        Self {
            demo: false,
            enaire: "unchecked".into(),
            weather: "off".into(),
            wind_ms: None,
            adsb_off: true,
            adsb_count: None,
            flight_saved: false,
            flight_day: None,
            gain_pct: 60,
            provider: "none".into(),
            voice_on: false,
            model_ready: false,
        }
    }
}

/// Más de tres decimales: demasiado preciso para un historial que va a salir
/// del equipo. Tres decimales se conservan.
pub fn has_precise_decimal(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    for (i, ch) in chars.iter().copied().enumerate() {
        if ch != '.' && ch != ',' {
            continue;
        }
        let before = i > 0 && chars[i - 1].is_ascii_digit();
        if !before {
            continue;
        }
        let digits = chars[i + 1..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits > 3 {
            return true;
        }
    }
    false
}

pub fn tool_schemas() -> Value {
    json!({
        "tools": [
            {
                "name": "enaire_zone",
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["at"],
                    "properties": {
                        "at": { "type": "string", "enum": ["drone", "pilot"] }
                    }
                }
            },
            {
                "name": "weather_now",
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {}
                }
            },
            {
                "name": "adsb_nearby",
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {}
                }
            },
            {
                "name": "last_flight",
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {}
                }
            },
            {
                "name": "settings_snapshot",
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {}
                }
            }
        ]
    })
}

pub fn interpret(utterance: &str, facts: &Facts) -> Turn {
    let norm = normalize(utterance);
    if norm.is_empty() {
        return Turn::NoMatch;
    }
    if command_only(&norm) {
        return Turn::Refused;
    }
    let mut matched = Vec::new();
    for tool in Tool::ALL {
        if tool_matches(tool, &norm) {
            matched.push(tool);
        }
    }
    if matched.is_empty() {
        return Turn::NoMatch;
    }
    let truncated = matched.len() > MAX_TOOL_CALLS;
    matched.truncate(MAX_TOOL_CALLS);
    let mut results = Vec::new();
    for tool in matched {
        let args = match tool {
            Tool::EnaireZone => json!({ "at": enaire_at(&norm) }),
            _ => json!({}),
        };
        if let Ok(result) = dispatch(tool, &args, facts) {
            results.push(result);
        }
    }
    if results.is_empty() {
        Turn::NoMatch
    } else {
        Turn::Answered { results, truncated }
    }
}

pub fn dispatch(tool: Tool, args: &Value, facts: &Facts) -> Result<ToolResult, &'static str> {
    let encoded = serde_json::to_string(args).map_err(|_| "args")?;
    if encoded.len() >= MAX_ARG_BYTES {
        return Err("args");
    }
    if !args_ok(tool, args) {
        return Err("schema");
    }
    if facts.demo {
        return Ok(ToolResult {
            tool,
            body: sanitize_json(&json!({ "error": "demo" })),
            speech: Speech::Demo,
        });
    }
    let (value, speech) = match tool {
        Tool::EnaireZone => enaire_body(facts),
        Tool::WeatherNow => weather_body(facts),
        Tool::AdsbNearby => adsb_body(facts),
        Tool::LastFlight => flight_body(facts),
        Tool::SettingsSnapshot => settings_body(facts),
    };
    Ok(ToolResult {
        tool,
        body: sanitize_json(&value),
        speech,
    })
}

fn args_ok(tool: Tool, args: &Value) -> bool {
    let Some(obj) = args.as_object() else {
        return false;
    };
    match tool {
        Tool::EnaireZone => {
            obj.len() == 1
                && matches!(
                    obj.get("at").and_then(|v| v.as_str()),
                    Some("drone" | "pilot")
                )
        }
        _ => obj.is_empty(),
    }
}

fn enaire_at(norm: &str) -> &'static str {
    const PILOT: &[&str] = &[
        "piloto",
        "pilot",
        "pilote",
        "pilot ",
        "я здесь",
        "pilot",
        "piloto",
    ];
    if PILOT.iter().any(|phrase| has_phrase(norm, phrase)) {
        "pilot"
    } else {
        "drone"
    }
}

fn enaire_body(facts: &Facts) -> (Value, Speech) {
    let state = match facts.enaire.as_str() {
        "off" => "off",
        "review" => "review",
        "published" => "published",
        "incomplete" => "incomplete",
        _ => "unchecked",
    };
    (json!({ "state": state }), Speech::Enaire(state))
}

fn weather_body(facts: &Facts) -> (Value, Speech) {
    let state = match facts.weather.as_str() {
        "calm" => "calm",
        "advisory" => "advisory",
        "limit" => "limit",
        "off" => "off",
        _ => "nodata",
    };
    let speech = Speech::Weather(state);
    if matches!(state, "calm" | "advisory" | "limit") {
        if let Some(wind) = facts.wind_ms {
            return (json!({ "state": state, "wind_ms": wind }), speech);
        }
    }
    (json!({ "state": state }), speech)
}

fn adsb_body(facts: &Facts) -> (Value, Speech) {
    if facts.adsb_off {
        return (json!({ "state": "off" }), Speech::Adsb("off"));
    }
    match facts.adsb_count {
        None => (json!({ "state": "absent" }), Speech::Adsb("absent")),
        Some(0) => (json!({ "state": "count", "n": 0 }), Speech::Adsb("clear")),
        Some(n) => (json!({ "state": "count", "n": n }), Speech::Adsb("some")),
    }
}

fn flight_body(facts: &Facts) -> (Value, Speech) {
    if !facts.flight_saved {
        return (json!({ "state": "none" }), Speech::Flight("none"));
    }
    if let Some(day) = facts.flight_day.as_deref().filter(|day| calendar_day(day)) {
        return (
            json!({ "state": "saved", "day": day }),
            Speech::Flight("saved"),
        );
    }
    (json!({ "state": "saved" }), Speech::Flight("saved"))
}

fn settings_body(facts: &Facts) -> (Value, Speech) {
    let provider = match facts.provider.as_str() {
        "local" | "network" => facts.provider.as_str(),
        _ => "none",
    };
    (
        json!({
            "gain_pct": facts.gain_pct,
            "provider": provider,
            "voice": facts.voice_on,
            "model": if facts.model_ready { "ready" } else { "missing" },
        }),
        Speech::Settings,
    )
}

fn calendar_day(day: &str) -> bool {
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let year = &day[0..4];
    let month: u8 = day[5..7].parse().unwrap_or(0);
    let dom: u8 = day[8..10].parse().unwrap_or(0);
    year.chars().all(|c| c.is_ascii_digit()) && (1..=12).contains(&month) && (1..=31).contains(&dom)
}

pub fn sanitize_json(value: &Value) -> String {
    let mut copy = value.clone();
    redact(&mut copy);
    let mut text =
        serde_json::to_string(&copy).unwrap_or_else(|_| "{\"error\":\"unavailable\"}".into());
    if text.len() > MAX_RESULT_BYTES || has_precise_decimal(&text) {
        text = "{\"error\":\"redacted\"}".into();
    }
    text
}

fn redact(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let banned: Vec<String> = map.keys().filter(|key| banned_key(key)).cloned().collect();
            for key in banned {
                map.remove(&key);
            }
            for child in map.values_mut() {
                redact(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                redact(item);
            }
        }
        Value::String(text) => {
            if looks_like_hex_id(text) || has_precise_decimal(text) {
                *text = "redacted".into();
            }
        }
        Value::Number(_) | Value::Null | Value::Bool(_) => {}
    }
    if let Some(float) = value.as_f64() {
        if float.fract().abs() > f64::EPSILON {
            *value = json!(float.round() as i64);
        }
    }
}

fn banned_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "lat"
            | "lon"
            | "latitude"
            | "longitude"
            | "hex"
            | "icao"
            | "ring"
            | "rings"
            | "polygon"
            | "coordinates"
            | "key"
            | "token"
            | "secret"
            | "password"
            | "endpoint"
            | "url"
            | "ssid"
            | "psk"
            | "api_key"
    )
}

fn looks_like_hex_id(text: &str) -> bool {
    text.len() == 6 && text.chars().all(|c| c.is_ascii_hexdigit())
}

fn normalize(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in text.chars() {
        let lowered: String = ch.to_lowercase().collect();
        for raw in lowered.chars() {
            let mapped = match raw {
                'á' | 'à' | 'ä' | 'â' => 'a',
                'é' | 'è' | 'ë' | 'ê' => 'e',
                'í' | 'ì' | 'ï' | 'î' => 'i',
                'ó' | 'ò' | 'ö' | 'ô' => 'o',
                'ú' | 'ù' | 'ü' | 'û' => 'u',
                'ñ' => 'n',
                'ç' => 'c',
                'ё' => 'е',
                other if other.is_alphanumeric() => other,
                _ => ' ',
            };
            if mapped == ' ' {
                space = true;
                continue;
            }
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(mapped);
        }
    }
    out
}

fn has_phrase(norm: &str, phrase: &str) -> bool {
    let phrase = normalize(phrase);
    if phrase.is_empty() {
        return false;
    }
    // El chino no separa palabras con espacios: sus frases cortas se buscan
    // como subcadena, no como palabra completa.
    let cjk = phrase
        .chars()
        .any(|c| ('\u{2E80}'..='\u{9FFF}').contains(&c));
    if phrase.chars().count() <= 4 && !phrase.contains(' ') && !cjk {
        norm.split_whitespace().any(|word| word == phrase)
    } else {
        norm.contains(&phrase)
    }
}

fn command_only(norm: &str) -> bool {
    const EXACT: &[&str] = &[
        "despega",
        "despegar",
        "takeoff",
        "take off",
        "arm",
        "armar",
        "aterriza",
        "aterrizar",
        "land",
        "go home",
        "volver a casa",
        "confirma",
        "confirmar",
        "confirm",
        "si",
        "yes",
        "ok",
        "vale",
        "oui",
        "ja",
        "da",
    ];
    EXACT.contains(&norm)
}

fn tool_matches(tool: Tool, norm: &str) -> bool {
    let phrases: &[&str] = match tool {
        Tool::EnaireZone => &[
            "enaire",
            "espacio aereo",
            "airspace",
            "uas zone",
            "espace aerien",
            "luftraum",
            "воздушн",
            "espai aeri",
            "空域",
        ],
        Tool::WeatherNow => &[
            "tiempo",
            "temps",
            "meteorolog",
            "clima",
            "viento",
            "weather",
            "wind",
            "meteo",
            "vent",
            "wetter",
            "погод",
            "ветер",
            "天气",
            "风速",
        ],
        Tool::AdsbNearby => &[
            "trafico",
            "adsb",
            "ads b",
            "aviones",
            "traffic",
            "aircraft",
            "airplane",
            "trafic",
            "avion",
            "flugzeug",
            "verkehr",
            "самол",
            "трафик",
            "avio",
            "飞机",
            "交通",
        ],
        Tool::LastFlight => &[
            "ultimo vuelo",
            "ultimo informe",
            "last flight",
            "previous flight",
            "dernier vol",
            "letzter flug",
            "letzte flug",
            "letzten flug",
            "последн",
            "ultim vol",
            "上次飞行",
            "最后飞行",
        ],
        Tool::SettingsSnapshot => &[
            "ajustes",
            "configuracion",
            "settings",
            "reglages",
            "einstellungen",
            "настройк",
            "ajustos",
            "设置",
        ],
    };
    phrases.iter().any(|phrase| has_phrase(norm, phrase))
}

/// WAV PCM 16-bit o float 32, mono, 16 kHz. El resto se rechaza: los fixtures
/// de prueba se generan en memoria y no se guardan en el repositorio.
pub fn wav_to_pcm(bytes: &[u8]) -> Result<Vec<f32>, &'static str> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("wav");
    }
    let mut offset = 12;
    let mut format = None;
    let mut channels = None;
    let mut rate = None;
    let mut bits = None;
    let mut data = None;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap_or([0; 4])) as usize;
        let start = offset + 8;
        let end = start.saturating_add(size).min(bytes.len());
        if id == b"fmt " && end >= start + 16 {
            format = Some(u16::from_le_bytes([bytes[start], bytes[start + 1]]));
            channels = Some(u16::from_le_bytes([bytes[start + 2], bytes[start + 3]]));
            rate = Some(u32::from_le_bytes([
                bytes[start + 4],
                bytes[start + 5],
                bytes[start + 6],
                bytes[start + 7],
            ]));
            bits = Some(u16::from_le_bytes([bytes[start + 14], bytes[start + 15]]));
        } else if id == b"data" {
            data = Some(&bytes[start..end]);
        }
        offset = end + (size & 1);
    }
    if channels != Some(1) || rate != Some(SAMPLE_RATE) {
        return Err("wav");
    }
    let data = data.ok_or("wav")?;
    match (format, bits) {
        (Some(1), Some(16)) => {
            if data.len() % 2 != 0 {
                return Err("wav");
            }
            let mut pcm = Vec::with_capacity(data.len() / 2);
            for chunk in data.as_chunks::<2>().0 {
                let sample = i16::from_le_bytes(*chunk);
                pcm.push(sample as f32 / 32768.0);
            }
            Ok(pcm)
        }
        (Some(3), Some(32)) => {
            if data.len() % 4 != 0 {
                return Err("wav");
            }
            let mut pcm = Vec::with_capacity(data.len() / 4);
            for chunk in data.as_chunks::<4>().0 {
                pcm.push(f32::from_le_bytes(*chunk));
            }
            Ok(pcm)
        }
        _ => Err("wav"),
    }
}

pub fn technical_log(event: &str) -> String {
    let event: String = event
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    format!("voice_event={event}")
}

/// Transcribe PCM ya verificado. El llamador debe haber descartado el silencio:
/// esta función vuelve a comprobarlo y no carga el modelo si no hay voz.
fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::SeqCst))
}

pub fn transcribe_pcm(path: &Path, pcm: &[f32], language: Option<&str>) -> Result<String, String> {
    transcribe_pcm_with_cancel(path, pcm, language, None)
}

pub fn transcribe_pcm_with_cancel(
    path: &Path,
    pcm: &[f32],
    language: Option<&str>,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    if is_cancelled(cancel) {
        return Err("cancelled".into());
    }
    if is_silence(pcm) {
        return Err("silence".into());
    }
    #[cfg(feature = "local-voice")]
    {
        transcribe_with_whisper(path, pcm, language, cancel)
    }
    #[cfg(not(feature = "local-voice"))]
    {
        let _ = (path, language, cancel);
        Err("not_compiled".into())
    }
}

#[cfg(feature = "local-voice")]
fn transcribe_with_whisper(
    path: &Path,
    pcm: &[f32],
    language: Option<&str>,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
    if is_cancelled(cancel) {
        return Err("cancelled".into());
    }
    verify_model(path).map_err(|err| format!("model_rejected reason={}", err.code()))?;
    if is_cancelled(cancel) {
        return Err("cancelled".into());
    }
    // CPU only. The crate is built without metal, cuda or vulkan.
    let ctx_params = WhisperContextParameters {
        use_gpu: false,
        flash_attn: false,
        ..WhisperContextParameters::default()
    };
    let ctx = WhisperContext::new_with_params(path, ctx_params)
        .map_err(|_| "model_load_failed".to_string())?;
    if is_cancelled(cancel) {
        return Err("cancelled".into());
    }
    let mut state = ctx
        .create_state()
        .map_err(|_| "model_state_failed".to_string())?;
    if is_cancelled(cancel) {
        return Err("cancelled".into());
    }
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_n_threads(2);
    params.set_language(language.filter(|code| !code.is_empty()));
    params.set_no_timestamps(true);
    params.set_no_context(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_single_segment(true);
    state
        .full(params, pcm)
        .map_err(|_| "transcribe_failed".to_string())?;
    if is_cancelled(cancel) {
        return Err("cancelled".into());
    }
    let mut text = String::new();
    for index in 0..state.full_n_segments() {
        let Some(segment) = state.get_segment(index) else {
            continue;
        };
        let piece = segment
            .to_str_lossy()
            .map_err(|_| "segment_failed".to_string())?;
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(piece.trim());
    }
    if is_cancelled(cancel) {
        return Err("cancelled".into());
    }
    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_ignores_zero_channels_and_averages_stereo() {
        let mut out = Vec::new();
        downmix(&[0.5, 0.5, 1.0, 0.0], 0, &mut out);
        assert!(out.is_empty());
        downmix(&[1.0, 3.0], 2, &mut out);
        assert_eq!(out, vec![2.0]);
    }

    #[test]
    fn model_identity_accepts_only_the_pinned_file() {
        assert!(model_identity_ok(MODEL_BYTES, b"ggml", MODEL_SHA256).is_ok());
        assert_eq!(
            model_identity_ok(1, b"ggml", MODEL_SHA256),
            Err(ModelError::Size)
        );
        assert_eq!(
            model_identity_ok(MODEL_BYTES, b"xxxx", MODEL_SHA256),
            Err(ModelError::Magic)
        );
        assert_eq!(
            model_identity_ok(MODEL_BYTES, b"ggml", "abc"),
            Err(ModelError::Digest)
        );
        assert_eq!(MODEL_SHA256.len(), 64);
    }

    #[test]
    fn missing_or_short_file_is_not_loaded() {
        let missing =
            std::env::temp_dir().join(format!("cometa-voice-missing-{}", std::process::id()));
        assert_eq!(model_header_ok(&missing), Err(ModelError::Missing));
        let path = std::env::temp_dir().join(format!("cometa-voice-short-{}", std::process::id()));
        std::fs::write(&path, b"ggml-not-the-model").unwrap();
        assert_eq!(verify_model(&path), Err(ModelError::Size));
        std::fs::remove_file(&path).ok();
    }

    struct Count(u32);
    impl Transcriber for Count {
        fn transcribe(&mut self, pcm: &[f32], _: Option<&str>) -> Result<String, String> {
            self.0 += 1;
            assert!(!pcm.is_empty());
            Ok("hola".into())
        }
    }

    #[test]
    fn silence_never_calls_the_model_and_a_tone_does() {
        let mut quiet = Count(0);
        assert_eq!(
            transcribe_if_speech(&[0.0; 160], None, &mut quiet).unwrap(),
            None
        );
        assert_eq!(quiet.0, 0);
        let mut loud = Count(0);
        let tone: Vec<f32> = (0..1600).map(|i| (i as f32 * 0.2).sin()).collect();
        assert!(!is_silence(&tone));
        assert_eq!(
            transcribe_if_speech(&tone, Some("es"), &mut loud)
                .unwrap()
                .as_deref(),
            Some("hola")
        );
        assert_eq!(loud.0, 1);
    }

    struct Blank;
    impl Transcriber for Blank {
        fn transcribe(&mut self, _: &[f32], _: Option<&str>) -> Result<String, String> {
            Ok("   ".into())
        }
    }

    #[test]
    fn a_blank_transcript_does_not_invent_words() {
        let tone = vec![0.2; 800];
        let mut model = Blank;
        assert_eq!(transcribe_if_speech(&tone, None, &mut model).unwrap(), None);
    }

    #[test]
    fn wav_fixture_is_sixteen_khz_and_lives_only_in_memory() {
        let pcm = wav_to_pcm(&wav_i16(&[0, 1000, -1000, 0])).unwrap();
        assert_eq!(pcm.len(), 4);
        assert!(pcm[0].abs() < 0.0001);
        assert!(wav_to_pcm(b"nope").is_err());
        let mut odd = wav_i16(&[0]);
        odd[24] = 2;
        odd[25] = 0;
        assert!(wav_to_pcm(&odd).is_err());
    }

    fn wav_i16(samples: &[i16]) -> Vec<u8> {
        let data_len = samples.len() * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
        bytes.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn ptt_respects_escape_focus_and_the_eight_second_cap() {
        let mut ptt = Ptt::new();
        assert_eq!(
            ptt.press(0, Some(BlockReason::Unfocused)),
            Err(BlockReason::Unfocused)
        );
        assert!(!ptt.holding());
        ptt.press(0, None).unwrap();
        ptt.push(&[0.2; 160]);
        assert!(ptt.cancel());
        assert!(ptt.release(100).is_none());
        assert!(!ptt.holding());

        ptt.press(0, None).unwrap();
        ptt.push(&vec![0.25; 1600]);
        assert!(ptt.poll(7_999).is_none());
        assert!(ptt.holding());
        assert!(matches!(ptt.poll(8_000), Some(Stop::Speech(_))));
        assert!(!ptt.holding());
        ptt.push(&[0.9; 10]);
        assert!(ptt.release(9_000).is_none());

        ptt.press(0, None).unwrap();
        ptt.push(&[0.0; 400]);
        assert!(matches!(ptt.release(500), Some(Stop::Silence)));
    }

    #[test]
    fn voice_stays_on_the_ground_or_in_demo() {
        const {
            assert!(!VOICE_IN_FLIGHT_MEASURED);
        }
        assert!(flight_blocks_voice(true));
        assert!(!flight_blocks_voice(false));
        let mut gates = Gates {
            focused: true,
            dialog: false,
            motors: false,
            alert: false,
            paused: false,
            real_flight: false,
            consented: true,
        };
        assert_eq!(block_reason(&gates), None);
        gates.real_flight = true;
        assert_eq!(block_reason(&gates), Some(BlockReason::InFlight));
        gates.real_flight = false;
        gates.paused = true;
        assert_eq!(block_reason(&gates), Some(BlockReason::Paused));
        gates.paused = false;
        gates.dialog = true;
        assert_eq!(block_reason(&gates), Some(BlockReason::Dialog));
        gates.dialog = false;
        gates.motors = true;
        assert_eq!(block_reason(&gates), Some(BlockReason::Motors));
        gates.motors = false;
        gates.alert = true;
        assert_eq!(block_reason(&gates), Some(BlockReason::Alert));
        gates.alert = false;
        gates.consented = false;
        assert_eq!(block_reason(&gates), Some(BlockReason::Consent));
    }

    #[test]
    fn resample_keeps_level_and_sixteen_khz_is_copied() {
        let mut out = Vec::new();
        let mut prev = 0.0;
        let mut have = false;
        let mut phase = 0.0;
        push_resampled(
            &mut out, &mut prev, &mut have, &mut phase, &[0.5; 48], 48_000,
        );
        assert!(!out.is_empty());
        assert!(out.len() < 48);
        assert!(out.iter().all(|s| (*s - 0.5).abs() < 0.02));
        out.clear();
        push_resampled(
            &mut out, &mut prev, &mut have, &mut phase, &[0.25; 8], 16_000,
        );
        assert_eq!(out.len(), 8);
    }

    #[test]
    fn tools_match_seven_languages_and_stop_at_two_calls() {
        let phrases = [
            ("es", "zona enaire y el tiempo y el trafico"),
            ("en", "enaire airspace and the weather and traffic"),
            ("fr", "espace aerien et la meteo et le trafic"),
            ("de", "luftraum und das wetter und der verkehr"),
            ("ru", "воздушное пространство и погода и трафик"),
            ("ca", "espai aeri i el temps i el trafic"),
            ("zh", "空域 天气 交通"),
        ];
        for (lang, text) in phrases {
            match interpret(text, &Facts::default()) {
                Turn::Answered { results, truncated } => {
                    assert!(truncated, "{lang}");
                    assert_eq!(results.len(), 2, "{lang}");
                    assert!(results.iter().all(|r| r.body.len() < MAX_RESULT_BYTES));
                }
                other => panic!("{lang}: {other:?}"),
            }
        }
        assert!(matches!(
            interpret("ultimo vuelo", &Facts::default()),
            Turn::Answered { .. }
        ));
        assert!(matches!(
            interpret("last flight", &Facts::default()),
            Turn::Answered { .. }
        ));
        assert!(matches!(
            interpret("ajustes", &Facts::default()),
            Turn::Answered { .. }
        ));
        assert!(matches!(
            interpret("settings", &Facts::default()),
            Turn::Answered { .. }
        ));
        assert!(matches!(
            interpret("上次飞行", &Facts::default()),
            Turn::Answered { .. }
        ));
        assert!(matches!(
            interpret("设置", &Facts::default()),
            Turn::Answered { .. }
        ));
    }

    #[test]
    fn commands_do_not_become_actions_and_demo_is_an_error() {
        assert_eq!(interpret("despega", &Facts::default()), Turn::Refused);
        assert_eq!(interpret("sí", &Facts::default()), Turn::Refused);
        assert_eq!(interpret("yes", &Facts::default()), Turn::Refused);
        let mixed = interpret("despega y dime el tiempo", &Facts::default());
        match mixed {
            Turn::Answered { results, .. } => {
                assert_eq!(results.len(), 1);
                assert_eq!(results[0].tool, Tool::WeatherNow);
                assert!(!results[0].body.contains("despega"));
            }
            other => panic!("{other:?}"),
        }
        let demo = Facts {
            demo: true,
            ..Facts::default()
        };
        match interpret("weather", &demo) {
            Turn::Answered { results, .. } => {
                assert_eq!(results[0].body, "{\"error\":\"demo\"}");
                assert_eq!(results[0].speech, Speech::Demo);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn schema_rejects_extra_fields_and_long_args() {
        let schemas = tool_schemas();
        for tool in schemas["tools"].as_array().unwrap() {
            assert_eq!(tool["parameters"]["additionalProperties"], false);
        }
        let facts = Facts {
            weather: "calm".into(),
            wind_ms: Some(3),
            ..Facts::default()
        };
        assert!(dispatch(Tool::WeatherNow, &json!({ "extra": 1 }), &facts).is_err());
        assert!(dispatch(
            Tool::EnaireZone,
            &json!({ "at": "drone", "lat": 1 }),
            &facts
        )
        .is_err());
        let ok = dispatch(Tool::WeatherNow, &json!({}), &facts).unwrap();
        assert_eq!(ok.body, "{\"state\":\"calm\",\"wind_ms\":3}");
        let huge = "x".repeat(80);
        assert!(dispatch(Tool::EnaireZone, &json!({ "at": huge }), &facts).is_err());
    }

    #[test]
    fn results_drop_coordinates_ids_and_secrets() {
        let dirty = json!({
            "state": "published",
            "lat": 40.123456,
            "hex": "abc123",
            "api_key": "pilot-secret",
            "ring": [1, 2],
            "note": "abc123"
        });
        let clean = sanitize_json(&dirty);
        assert!(!clean.contains("40.123456"));
        assert!(!clean.contains("abc123"));
        assert!(!clean.contains("pilot-secret"));
        assert!(!clean.contains("ring"));
        assert!(clean.len() < MAX_RESULT_BYTES);
        assert!(has_precise_decimal("pos 40.12345"));
        assert!(!has_precise_decimal("pos 40.123"));
        let line = technical_log("capture started; hola esto no es un log de audio");
        assert!(!line.contains(' '));
        assert!(line.starts_with("voice_event="));
    }

    #[test]
    fn flight_and_settings_payloads_stay_coarse() {
        let mut facts = Facts {
            flight_saved: true,
            flight_day: Some("2026-12-16".into()),
            gain_pct: 60,
            provider: "network".into(),
            voice_on: true,
            model_ready: false,
            adsb_off: false,
            adsb_count: Some(2),
            ..Facts::default()
        };
        let flight = dispatch(Tool::LastFlight, &json!({}), &facts).unwrap();
        let flight_json: Value = serde_json::from_str(&flight.body).unwrap();
        assert_eq!(flight_json["state"], "saved");
        assert_eq!(flight_json["day"], "2026-12-16");
        facts.flight_day = Some("../keys/secret".into());
        let unnamed = dispatch(Tool::LastFlight, &json!({}), &facts).unwrap();
        assert_eq!(unnamed.body, "{\"state\":\"saved\"}");
        let settings = dispatch(Tool::SettingsSnapshot, &json!({}), &facts).unwrap();
        assert!(!settings.body.contains("secret"));
        assert!(settings.body.contains("\"provider\":\"network\""));
        let zones = dispatch(Tool::EnaireZone, &json!({ "at": "pilot" }), &facts).unwrap();
        assert_eq!(zones.body, "{\"state\":\"unchecked\"}");
        let traffic = dispatch(Tool::AdsbNearby, &json!({}), &facts).unwrap();
        let traffic_json: Value = serde_json::from_str(&traffic.body).unwrap();
        assert_eq!(traffic_json["state"], "count");
        assert_eq!(traffic_json["n"], 2);
        assert_eq!(traffic.speech, Speech::Adsb("some"));
    }

    #[test]
    fn cancelled_transcription_never_loads_the_model() {
        let flag = AtomicBool::new(true);
        let err = transcribe_pcm_with_cancel(
            Path::new("missing-model.bin"),
            &[0.4; 800],
            Some("es"),
            Some(&flag),
        );
        assert_eq!(err, Err("cancelled".to_string()));
    }

    #[test]
    fn module_source_has_no_flight_path_network_or_saved_audio() {
        let src = include_str!("voice.rs");
        let prod = src.split("mod tests").next().unwrap_or(src);
        for needle in [
            "ConfirmAction",
            "MANUAL_CONTROL",
            "transmisor",
            "reqwest",
            "TcpStream",
            "UdpSocket",
            "mavlink::",
            "sticks::",
            "timeline",
            "informe-",
            "https://",
            "http://",
        ] {
            assert!(
                !prod
                    .to_ascii_lowercase()
                    .contains(&needle.to_ascii_lowercase()),
                "{needle}"
            );
        }
    }
}
