//! The assistant: questions about the flight, answered here first. What leaves
//! this computer is chosen on the page and can be read before it goes.
use super::*;
use crate::bridge::{slice, tone, Answer, Args, Zone, DONE};
use crate::i18n::text;
use cometa_core::llm::ChatRole;
use cometa_core::settings::LlmProvider;
use cometa_core::sync::lock;
use cometa_core::transfer::Transfer;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("assistant", 80, assistant)],
    command,
    #[cfg(test)]
    scenes,
};

/// Questions of the empty chat. Each one is answered by a local reading in all
/// seven languages.
const PROMPTS: [&str; 4] = [
    "¿Qué tiempo hace?",
    "¿Hay espacio aéreo restringido?",
    "¿Hay tráfico cerca?",
    "¿Cuál fue el último vuelo?",
];

/// The names the page and the settings give each provider.
const PROVIDERS: [(&str, LlmProvider); 6] = [
    ("none", LlmProvider::None),
    ("ollama", LlmProvider::Ollama),
    ("openai", LlmProvider::Openai),
    ("anthropic", LlmProvider::Anthropic),
    ("qdiv0", LlmProvider::Qdiv0),
    ("nan", LlmProvider::Nan),
];

/// The published file of the pinned voice model; its size and digest are checked.
const VOICE_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin";
/// A button held on screen must be said again this often, so a page that dies
/// cannot leave the microphone open.
const HOLD: Duration = Duration::from_millis(1200);

type Outcome<T> = Arc<Mutex<Option<Result<T, String>>>>;

/// A model listing: asked only on a press. Replaced, never cleared, so a slow
/// answer of another provider has nowhere to land.
#[derive(Default)]
struct Models(Option<Outcome<Vec<String>>>);

impl Models {
    fn loading(&self) -> bool {
        self.0.as_ref().is_some_and(|slot| lock(slot).is_none())
    }

    fn fetch(&mut self, provider: LlmProvider, key_env: String) {
        if self.loading() {
            return;
        }
        let slot: Outcome<Vec<String>> = Default::default();
        let out = slot.clone();
        let spawned = std::thread::Builder::new()
            .name("cometa-llm-models".into())
            .spawn(move || {
                let list = cometa_core::runtime::io()
                    .and_then(|rt| rt.block_on(cometa_core::llm::list_models(provider, &key_env)));
                *lock(&out) = Some(list);
            });
        if let Err(error) = spawned {
            *lock(&slot) = Some(Err(error.to_string()));
        }
        self.0 = Some(slot);
    }
}

struct Download {
    progress: Arc<Transfer>,
    done: Outcome<()>,
}

/// What the assistant page needs beyond the chat and the microphone.
#[derive(Default)]
pub(crate) struct Desk {
    models: Models,
    /// Whether there is a key, and for whom: the disk is read once per change.
    key: Option<(LlmProvider, bool)>,
    /// The last question needs a provider.
    pub(super) needs: bool,
    held: Option<Instant>,
    download: Option<Download>,
    download_error: Option<String>,
}

impl Desk {
    /// The talk button of the page is down.
    pub(super) fn holding(&self) -> bool {
        self.held.is_some_and(|at| at.elapsed() < HOLD)
    }

    fn has_key(&mut self, provider: LlmProvider, key_env: &str) -> bool {
        match self.key {
            Some((of, has)) if of == provider => has,
            _ => {
                let has = cometa_core::llm::has_key_file(provider)
                    || cometa_core::llm::provider_ready(provider, key_env)
                        && cometa_core::llm::provider_needs_key(provider);
                self.key = Some((provider, has));
                has
            }
        }
    }

    fn poll_download(&mut self) {
        let done = self.download.as_ref().and_then(|d| lock(&d.done).take());
        if let Some(result) = done {
            self.download = None;
            self.download_error = result
                .err()
                .filter(|e| e != cometa_core::transfer::CANCELLED);
        }
    }
}

fn provider_name(provider: LlmProvider) -> &'static str {
    PROVIDERS
        .iter()
        .find(|(_, p)| *p == provider)
        .map_or("none", |(name, _)| name)
}

fn voice_view(app: &mut CometaApp) -> Value {
    use crate::voice::Status;
    let on = app.settings.voice_enabled;
    let status = app.voice.status();
    let listening = app.voice.holding();
    let state = match status {
        Status::Listening => "listening",
        Status::Transcribing => "transcribing",
        Status::Idle | Status::Consent => "idle",
        _ => "problem",
    };
    // Consent is the switch itself: nothing to add.
    let note = match status {
        // The page offers the download: say where, not which folder.
        Status::NoModel if app.settings.whisper_model.trim().is_empty() => {
            t("Falta el archivo de voz. Descárgalo en «Voz».").to_owned()
        }
        Status::Listening | Status::Transcribing | Status::Idle | Status::Consent => String::new(),
        other => crate::voice::status_text(other).to_owned(),
    };
    let download = app.assistant.download.as_ref().map(|d| {
        let (done, total) = d.progress.progress();
        json!({"done": done, "total": total})
    });
    json!({
        "on": on,
        "state": state,
        "note": note,
        "flying": app.maybe_flying(),
        "level": if listening { (app.voice.level() * 100.0).round() / 100.0 } else { 0.0 },
        "seconds": if listening { app.voice.seconds() } else { 0 },
        "limit": cometa_core::voice::MAX_CAPTURE_MS / 1000,
        "model": if app.voice.model_ready() { "ready" } else { "missing" },
        "modelBytes": cometa_core::voice::MODEL_BYTES,
        // A path chosen by hand is the pilot's file: nothing is written over it.
        "canDownload": app.settings.whisper_model.trim().is_empty(),
        "download": download,
        "downloadError": app.assistant.download_error.clone().map(text),
        "compiled": cfg!(feature = "local-voice"),
    })
}

fn assistant(app: &mut CometaApp) -> Value {
    app.assistant.poll_download();
    let provider = app.settings.llm_provider;
    let has_key = app
        .assistant
        .has_key(provider, &app.settings.llm_api_key_env);
    let needs_key = cometa_core::llm::provider_needs_key(provider);
    let model = app.settings.llm_model.trim().to_owned();
    let listed = app
        .assistant
        .models
        .0
        .as_ref()
        .and_then(|slot| lock(slot).clone());
    let messages: Vec<Value> = app
        .chat
        .history
        .iter()
        .map(|line| json!({"mine": line.role == ChatRole::User, "text": line.text}))
        .collect();
    let voice = voice_view(app);
    json!({
        "prompts": PROMPTS.map(t),
        "provider": provider_name(provider),
        "model": model,
        "needsKey": needs_key,
        "hasKey": needs_key && has_key,
        "ready": provider != LlmProvider::None && (!needs_key || has_key) && !model.is_empty(),
        "models": {
            "loading": app.assistant.models.loading(),
            "list": listed.as_ref().and_then(|r| r.as_ref().ok()),
            "error": listed.as_ref().and_then(|r| r.as_ref().err()).cloned().map(text),
        },
        "share": {
            "telemetry": app.chat.share_telemetry,
            "archive": app.chat.share_archive,
            "history": app.chat.share_history,
        },
        "messages": messages,
        "partial": app.chat.streaming().then(|| app.chat.partial()),
        "error": app.chat.last_error.clone().map(|e| {
            json!({"text": text(e), "tone": tone(Tone::Warn)})
        }),
        "needsProvider": app.assistant.needs,
        "demo": app.demo.is_some(),
        "voice": voice,
    })
}

/// Puts a downloaded file in its place only if it is exactly the pinned model.
fn accept_model(part: &Path, dest: &Path) -> Result<(), String> {
    let checked = cometa_core::voice::verify_model(part)
        .map_err(|_| "El archivo descargado no es el modelo esperado.".to_string())
        .and_then(|()| std::fs::rename(part, dest).map_err(|e| e.to_string()));
    if checked.is_err() {
        let _ = std::fs::remove_file(part);
    }
    checked
}

async fn fetch_model(part: &Path, progress: &Transfer) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::Ordering::Relaxed;
    let size = cometa_core::voice::MODEL_BYTES;
    progress.total.store(size, Relaxed);
    let network = |_| cometa_core::transfer::NETWORK.to_string();
    let mut response = cometa_core::transfer::client()?
        .get(VOICE_URL)
        .send()
        .await
        .map_err(network)?
        .error_for_status()
        .map_err(network)?;
    let disk = |e: std::io::Error| e.to_string();
    let mut file = std::fs::File::create(part).map_err(disk)?;
    let mut received = 0;
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        progress.check()?;
        received += chunk.len() as u64;
        if received > size {
            return Err("El archivo descargado no es el modelo esperado.".into());
        }
        file.write_all(&chunk).map_err(disk)?;
        progress.received.store(received, Relaxed);
    }
    file.sync_all().map_err(disk)
}

fn download_model(dest: PathBuf) -> Download {
    let progress = Arc::new(Transfer::default());
    let done: Outcome<()> = Default::default();
    let (running, out) = (progress.clone(), done.clone());
    let spawned = std::thread::Builder::new()
        .name("cometa-voice-model".into())
        .spawn(move || {
            let part = dest.with_extension("part");
            let result = std::fs::create_dir_all(dest.parent().unwrap_or(Path::new(".")))
                .map_err(|e| e.to_string())
                .and_then(|()| cometa_core::runtime::io())
                .and_then(|rt| rt.block_on(running.run(fetch_model(&part, &running))))
                .and_then(|()| accept_model(&part, &dest));
            if result.is_err() {
                let _ = std::fs::remove_file(&part);
            }
            cometa_core::logbuf::info("voice", &format!("model_download ok={}", result.is_ok()));
            *lock(&out) = Some(result);
        });
    if let Err(error) = spawned {
        *lock(&done) = Some(Err(error.to_string()));
    }
    Download { progress, done }
}

fn command(app: &mut CometaApp, _ctx: &egui::Context, name: &str, args: &Args) -> Answer {
    match name {
        "assistant.send" => {
            let question = args.str("text")?;
            // While an answer arrives the question stays on the page.
            if !app.chat.streaming() {
                app.chat.draft = question.to_owned();
                app.submit_assistant();
            }
        }
        "assistant.stop" => app.chat.stop(),
        "assistant.clear" => {
            app.chat.clear();
            app.assistant.needs = false;
        }
        "assistant.share" => {
            let on = args.bool("on")?;
            match args.str("what")? {
                "telemetry" => app.chat.share_telemetry = on,
                "archive" => app.chat.share_archive = on,
                "history" => app.chat.share_history = on,
                other => return Err(other.into()),
            }
            app.chat.preview = None;
        }
        "assistant.preview" => {
            app.chat.draft = args.str("text")?.to_owned();
            let system = app.build_assistant_system_prompt();
            app.chat.preview_request(system);
            app.chat.draft.clear();
            let payload = app.chat.preview.as_ref().map(|(_, payload)| payload);
            return Ok(Some(json!({"text": payload})));
        }
        "assistant.provider" => {
            let to = args.str("to")?;
            let (_, provider) = PROVIDERS.into_iter().find(|(n, _)| *n == to).ok_or(to)?;
            let before = app.settings.llm_provider;
            if provider != before {
                if provider.uses_network() && !before.uses_network() {
                    app.chat.scrub_precise();
                }
                app.chat.stop();
                app.edit_settings(|s| {
                    s.llm_provider = provider;
                    s.llm_model.clear();
                });
                app.assistant.models = Models::default();
                app.assistant.needs = false;
                app.chat.last_error = None;
            }
        }
        "assistant.model" => {
            let id = args.str("id")?.trim().to_owned();
            app.edit_settings(|s| s.llm_model = id);
            app.assistant.needs = false;
        }
        "assistant.models" => {
            let provider = app.settings.llm_provider;
            let env = app.settings.llm_api_key_env.clone();
            app.assistant.models.fetch(provider, env);
        }
        "assistant.key" => {
            let provider = app.settings.llm_provider;
            let key = args.str("key")?.trim();
            if key.is_empty() || !cometa_core::llm::provider_needs_key(provider) {
                return Err("key".into());
            }
            match cometa_core::llm::save_key_file(provider, key) {
                Ok(()) => {
                    app.chat.reset_sharing();
                    app.assistant.models = Models::default();
                }
                Err(error) => app.toast(
                    fill("No se pudo guardar la clave: ~", &[&error]),
                    Tone::Danger,
                ),
            }
            app.assistant.key = None;
        }
        "assistant.key.remove" => {
            if let Err(error) = cometa_core::llm::remove_key_file(app.settings.llm_provider) {
                app.toast(
                    fill("No se pudo quitar la clave: ~", &[&error]),
                    Tone::Danger,
                );
            }
            app.assistant.key = None;
        }
        "voice.enable" => {
            let on = args.bool("on")?;
            app.edit_settings(|s| s.voice_enabled = on);
            if !on {
                app.voice.reset();
            }
        }
        "voice.hold" => app.assistant.held = args.bool("on")?.then(Instant::now),
        "voice.cancel" => {
            app.assistant.held = None;
            app.voice.reset();
        }
        "voice.download" => {
            app.assistant.poll_download();
            let path = app.settings.whisper_model.trim();
            if app.assistant.download.is_none() && path.is_empty() {
                app.assistant.download_error = None;
                app.assistant.download = Some(download_model(cometa_core::voice::model_path("")));
            }
        }
        "voice.download.cancel" => {
            if let Some(download) = &app.assistant.download {
                download.progress.cancel();
            }
        }
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
fn scenes() -> Vec<CometaApp> {
    let empty = super::interaction::isolated_app().0;
    let mut full = super::interaction::isolated_app().0;
    full.settings.llm_provider = LlmProvider::Ollama;
    full.chat
        .push_exchange("¿Qué tiempo hace?".into(), "Calma.".into());
    full.chat.last_error = Some("respuesta vacía del proveedor".into());
    full.assistant.models = Models(Some(Arc::new(Mutex::new(Some(Ok(vec!["llama".into()]))))));
    full.assistant.download = Some(Download {
        progress: Default::default(),
        done: Default::default(),
    });
    full.voice.test_hold();
    let mut failed = super::interaction::isolated_app().0;
    failed.assistant.models = Models(Some(Arc::new(Mutex::new(Some(Err("HTTP 401".into()))))));
    failed.assistant.download_error = Some("x".into());
    vec![empty, full, failed]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::interaction::isolated_app;

    fn ask(app: &mut CometaApp, ctx: &egui::Context, name: &str, args: Value) -> Value {
        command(app, ctx, name, &Args::of(args)).unwrap().unwrap()
    }

    #[test]
    fn suggestions_answer_with_local_readings_in_every_language() {
        let raw = include_str!("../../assets/i18n/menu.tsv");
        let facts = cometa_core::voice::Facts::default();
        for prompt in PROMPTS {
            let row = raw
                .lines()
                .find(|line| line.split('\t').next() == Some(prompt))
                .unwrap_or_else(|| panic!("falta {prompt:?} en menu.tsv"));
            let cells: Vec<&str> = row.split('\t').collect();
            assert_eq!(cells.len(), 7);
            for (lang, text) in cells.iter().enumerate() {
                let turn = cometa_core::voice::interpret(text, &facts);
                assert!(
                    matches!(turn, cometa_core::voice::Turn::Answered { .. }),
                    "idioma {lang}: {text:?}"
                );
            }
        }
    }

    #[test]
    fn a_question_without_a_local_reading_says_a_provider_is_needed() {
        let (mut app, ctx) = isolated_app();
        ask(
            &mut app,
            &ctx,
            "assistant.send",
            json!({"text": "Cuéntame un cuento"}),
        );
        assert!(app.assistant.needs && app.chat.history.len() == 2 && !app.chat.streaming());
        ask(
            &mut app,
            &ctx,
            "assistant.send",
            json!({"text": PROMPTS[0]}),
        );
        assert!(!app.assistant.needs);
        ask(&mut app, &ctx, "assistant.clear", json!({}));
        assert!(app.chat.history.is_empty());
    }

    #[test]
    fn the_key_is_written_once_and_never_shown_again() {
        let (mut app, ctx) = isolated_app();
        ask(
            &mut app,
            &ctx,
            "assistant.provider",
            json!({"to": "openai"}),
        );
        app.chat.share_telemetry = true;
        ask(
            &mut app,
            &ctx,
            "assistant.key",
            json!({"key": "sk-very-secret-value"}),
        );
        let seen = assistant(&mut app);
        assert_eq!(seen["hasKey"], true);
        assert!(!seen.to_string().contains("very-secret"));
        assert!(!serde_json::to_string(&app.settings)
            .unwrap()
            .contains("very-secret"));
        assert!(
            !app.chat.share_telemetry,
            "a new key starts from nothing shared"
        );
        ask(&mut app, &ctx, "assistant.key.remove", json!({}));
        assert_eq!(assistant(&mut app)["hasKey"], false);
        ask(&mut app, &ctx, "assistant.provider", json!({"to": "none"}));
        assert!(command(
            &mut app,
            &ctx,
            "assistant.key",
            &Args::of(json!({"key": "x"}))
        )
        .is_err());
    }

    #[test]
    fn preview_shows_only_what_was_allowed() {
        let (mut app, ctx) = isolated_app();
        ask(
            &mut app,
            &ctx,
            "assistant.provider",
            json!({"to": "anthropic"}),
        );
        app.chat
            .push_exchange("Antes".into(), "Respuesta anterior".into());
        app.snapshot.batt = Some(cometa_core::flight::Battery {
            voltage_mv: 7600,
            current_ma: -900,
            full_mah: 2000,
            remain_mah: 1000,
            temp_raw: 250,
            cells: 2,
            soc: 50,
        });
        let text = |v: Value| v["text"].as_str().unwrap().to_owned();
        let closed = text(ask(
            &mut app,
            &ctx,
            "assistant.preview",
            json!({"text": "Hola"}),
        ));
        assert!(
            closed.contains("Hola") && !closed.contains("batería") && !closed.contains("Antes")
        );
        for what in ["telemetry", "history"] {
            ask(
                &mut app,
                &ctx,
                "assistant.share",
                json!({"what": what, "on": true}),
            );
        }
        assert!(app.chat.preview.is_none());
        let open = text(ask(
            &mut app,
            &ctx,
            "assistant.preview",
            json!({"text": "Hola"}),
        ));
        assert!(open.contains("batería") && open.contains("Antes"));
        // Nothing to ask yet: what would go along with any question.
        let none = text(ask(
            &mut app,
            &ctx,
            "assistant.preview",
            json!({"text": ""}),
        ));
        assert!(none.contains("batería") && !none.contains("Hola"));
    }

    #[test]
    fn the_button_on_screen_lets_go_by_itself() {
        let (mut app, ctx) = isolated_app();
        ask(&mut app, &ctx, "voice.hold", json!({"on": true}));
        assert!(app.assistant.holding());
        app.assistant.held = Instant::now().checked_sub(HOLD);
        assert!(!app.assistant.holding());
        ask(&mut app, &ctx, "voice.enable", json!({"on": true}));
        assert!(app.settings.voice_enabled);
    }

    #[test]
    fn a_file_that_is_not_the_voice_model_is_not_installed() {
        let dir = std::env::temp_dir().join(format!("cometa-voice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (part, dest) = (dir.join("model.part"), dir.join("model.bin"));
        std::fs::write(&part, b"ggml but too short").unwrap();
        assert!(accept_model(&part, &dest).is_err());
        assert!(!part.exists() && !dest.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
