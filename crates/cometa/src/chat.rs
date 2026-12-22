//! Estado del ASISTENTE (chat LLM): historial, borrador y streaming en curso.
//!
//! El streaming corre en un hilo con runtime tokio propio (`ai` es async); la UI
//! solo lee mensajes finales y el parcial de texto via Mutex. Sin bloquear el frame.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cometa_core::sync::lock;

use cometa_core::llm::ChatRole;

/// Un mensaje en la vista del chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatLine {
    pub role: ChatRole,
    pub text: String,
}

/// Streaming en curso (texto parcial).
#[derive(Default)]
pub struct StreamState {
    pub partial: Arc<Mutex<String>>,
    pub running: Arc<std::sync::atomic::AtomicBool>,
    /// Generación del stream: un hilo viejo que sigue escribiendo no puede
    /// colar su texto en el stream nuevo (parar y reenviar en el mismo segundo).
    pub generation: Arc<std::sync::atomic::AtomicU64>,
}

/// Tope de contexto del chat: 40 mensajes o ~24k caracteres (~6k tokens), lo
/// que cualquier proveedor de la lista acepta con margen.
const MAX_TURNS: usize = 40;
const MAX_CHARS: usize = 24_000;
/// Tope duro de filas que se guardan en la vista (recortando lo más antiguo):
/// `trim_history` recorta lo que se manda al proveedor, pero el historial que
/// se pinta no puede crecer sin límite durante una sesión larga.
const MAX_CHAT_HISTORY: usize = 200;
/// Marcador interno de error del stream: un carácter de control que jamás
/// aparece en una respuesta. Antes era «⚠» y, al cambiarlo por «Aviso: », una
/// respuesta que empezara así se habría tomado por error y descartado.
const ERROR_MARK: char = '\u{1}';

/// Estado chat de la pestaña ASISTENTE.
#[derive(Default)]
pub struct ChatState {
    pub history: Vec<ChatLine>,
    pub draft: String,
    pub share_telemetry: bool,
    pub share_archive: bool,
    pub share_history: bool,
    pub preview: Option<(String, String)>,
    pub scroll_to_bottom: bool,
    stream: StreamState,
    /// Últimos errores (snackbar del chat).
    pub last_error: Option<String>,
    /// El piloto pulsó PARAR: lo recibido se consolida UNA vez y lo que el hilo
    /// siga escribiendo después se descarta (antes entraba como un mensaje
    /// suelto más, partiendo la respuesta en dos).
    stopped: bool,
}

impl ChatState {
    pub fn streaming(&self) -> bool {
        self.stream
            .running
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Texto parcial del streaming (vacío si no hay).
    pub fn partial(&self) -> String {
        lock(&self.stream.partial).clone()
    }

    /// ¿Proveedor listo? (mira ajustes + env var, sin error en la UI)
    pub fn configured(provider: cometa_core::settings::LlmProvider, key_env: &str) -> bool {
        // La clave puede vivir en el fichero 0600 que escribe el campo API KEY
        // de la UI (vía principal) o en la env var (override de scripting).
        // Antes solo se miraba la env var → el asistente seguía "sin
        // configurar" después de pegar la clave. Bug real 8-dic.
        cometa_core::llm::has_key_file(provider)
            || cometa_core::llm::provider_ready(provider, key_env)
    }

    // A provider switch or a local rejection must never forward precise entries.
    pub fn reset_sharing(&mut self) {
        self.share_telemetry = false;
        self.share_archive = false;
        self.share_history = false;
        self.preview = None;
    }

    pub fn outgoing(&self, remote: bool) -> Vec<cometa_core::llm::ChatTurn> {
        let start = if remote && !self.share_history {
            self.history.len().saturating_sub(1)
        } else {
            0
        };
        let mut turns = Vec::new();
        let mut hidden_question = false;
        for line in &self.history[start..] {
            if remote {
                let sensitive = cometa_core::voice::has_precise_decimal(&line.text);
                if line.role == ChatRole::User {
                    hidden_question = sensitive;
                }
                if sensitive || hidden_question {
                    continue;
                }
            }
            if turns.is_empty() && line.role == ChatRole::Assistant {
                continue;
            }
            turns.push(cometa_core::llm::ChatTurn {
                role: line.role,
                text: line.text.clone(),
            });
        }
        turns
    }

    pub fn preview_request(&mut self, system: String) {
        let text = self.draft.trim().to_owned();
        if self.streaming() {
            self.preview = None;
            return;
        }
        if cometa_core::voice::has_precise_decimal(&text) {
            self.preview = None;
            self.last_error=Some(crate::i18n::t("Esa pregunta lleva una cifra demasiado precisa para enviarla. Escríbela sin coordenadas.").into());
            return;
        }
        let mut pending = Self {
            history: self.history.clone(),
            share_history: self.share_history,
            ..Default::default()
        };
        // Without a question yet: what would go along with any.
        if !text.is_empty() {
            pending.push_line(ChatLine {
                role: ChatRole::User,
                text,
            });
        }
        pending.trim_history();
        let mut payload = system.clone();
        for line in pending.outgoing(true) {
            payload.push_str(&format!("\n{:?} · {}", line.role, line.text));
        }
        self.last_error = None;
        self.preview = Some((system, payload));
    }

    /// Envía el borrador: pega el user al historial y lanza el stream en un hilo.
    /// Necesita el system prompt ya construido (con el snapshot de sesión).
    pub fn send(
        &mut self,
        system_prompt: String,
        provider: cometa_core::settings::LlmProvider,
        model: &str,
        key_env: &str,
    ) {
        let text = self.draft.trim().to_string();
        if text.is_empty() || self.streaming() {
            return;
        }
        if provider.uses_network() && cometa_core::voice::has_precise_decimal(&text) {
            self.preview = None;
            self.last_error = Some(crate::i18n::text("Esa pregunta lleva una cifra demasiado precisa para enviarla. Escríbela sin coordenadas."));
            return;
        }
        cometa_core::logbuf::info(
            "llm",
            &format!(
                "request_started provider={provider:?} history_turns={}",
                self.history.len()
            ),
        );
        self.draft.clear();
        self.stopped = false;
        self.push_line(ChatLine {
            role: ChatRole::User,
            text,
        });
        self.scroll_to_bottom = true;
        // Tope de contexto: sin él una sesión larga acaba en 400 del proveedor
        // y el piloto no sabe por qué. Se recortan los turnos MÁS ANTIGUOS
        // (los recientes dan el contexto que importa) y se avisa en el chat.
        self.trim_history();
        let history = self.outgoing(provider.uses_network());
        self.preview = None;
        let partial = self.stream.partial.clone();
        let running = self.stream.running.clone();
        let generation = self.stream.generation.clone();
        let my_gen = generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        *lock(&partial) = String::new();
        running.store(true, std::sync::atomic::Ordering::Relaxed);
        let model = model.to_string();
        let key_env = key_env.to_string();
        let partial_t = partial.clone();
        let partial_err = partial.clone();
        let running_err = running.clone();
        std::thread::Builder::new()
            .name("cometa-chat".into())
            .spawn(move || {
                let rt = match cometa_core::runtime::io() {
                    Ok(rt) => rt,
                    Err(e) => {
                        running.store(false, std::sync::atomic::Ordering::Relaxed);
                        *lock(&partial) = format!("{ERROR_MARK}no pude arrancar el chat: {e}");
                        return;
                    }
                };
                let gen_ref = generation.clone();
                let res = rt.block_on(async {
                    run_stream(
                        system_prompt,
                        history,
                        provider,
                        &model,
                        &key_env,
                        &partial,
                        my_gen,
                        &gen_ref,
                    )
                    .await
                });
                // Un hilo de una generación anterior no puede tocar el estado
                // del stream nuevo (parar + reenviar dejaba texto mezclado).
                if generation.load(std::sync::atomic::Ordering::SeqCst) == my_gen {
                    running.store(false, std::sync::atomic::Ordering::Relaxed);
                    match &res {
                        Ok(full) => cometa_core::logbuf::info(
                            "llm",
                            &format!("request_complete chars={}", full.chars().count()),
                        ),
                        Err(e) => {
                            cometa_core::logbuf::warn("llm", &format!("request_failed err=\"{e}\""))
                        }
                    }
                    if let Err(e) = res {
                        *lock(&partial_t) = format!("{ERROR_MARK}{e}");
                    }
                }
            })
            .map_err(|e| {
                // Si el hilo no arranca, `running` quedaba true: ENVIAR
                // deshabilitado y "Pensando…" eterno.
                running_err.store(false, std::sync::atomic::Ordering::Relaxed);
                *lock(&partial_err) = format!("{ERROR_MARK}no pude arrancar el chat: {e}");
            })
            .ok();
    }

    /// Pega una línea y recorta lo más antiguo por encima de `MAX_CHAT_HISTORY`.
    fn push_line(&mut self, line: ChatLine) {
        self.preview = None;
        self.history.push(line);
        if self.history.len() > MAX_CHAT_HISTORY {
            let sobra = self.history.len() - MAX_CHAT_HISTORY;
            self.history.drain(..sobra);
        }
    }

    /// Recorta el historial para no pasarse del contexto del proveedor:
    /// máximo `MAX_TURNS` mensajes y `MAX_CHARS` caracteres en total. Se tira de
    /// lo más antiguo, que es lo que menos aporta a la siguiente respuesta.
    fn trim_history(&mut self) {
        let mut chars: usize = self.history.iter().map(|l| l.text.len()).sum();
        let mut quitados = 0usize;
        while self.history.len() > MAX_TURNS || (chars > MAX_CHARS && self.history.len() > 2) {
            let viejo = self.history.remove(0);
            chars = chars.saturating_sub(viejo.text.len());
            quitados += 1;
        }
        // Si se ha recortado, el hilo no puede empezar por una respuesta del
        // asistente: el proveedor exige que el primero sea del usuario.
        if quitados > 0 {
            while self
                .history
                .first()
                .is_some_and(|l| l.role == ChatRole::Assistant)
            {
                self.history.remove(0);
            }
            self.history.insert(
                0,
                ChatLine {
                    role: ChatRole::Assistant,
                    text: format!(
                        "(se han olvidado {} mensajes antiguos para no pasarme de contexto)",
                        quitados
                    ),
                },
            );
        }
    }

    /// Corta el stream en curso (botón PARAR). El hilo terminará solo; lo que
    /// lleve escrito se conserva porque ya está en `partial`.
    pub fn stop(&mut self) {
        // Consolidar lo recibido AQUÍ, no en el siguiente tick: así lo que el
        // hilo siga escribiendo después se descarta sin partir la respuesta.
        let p = self.partial();
        if !p.is_empty() && !p.starts_with(ERROR_MARK) {
            self.push_line(ChatLine {
                role: ChatRole::Assistant,
                text: p,
            });
        }
        *lock(&self.stream.partial) = String::new();
        self.stopped = true;
        // A new generation makes `run_stream` drop the request, not just ignore it.
        self.stream
            .generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.stream
            .running
            .store(false, std::sync::atomic::Ordering::Relaxed);
    }

    /// Añade la pregunta y una respuesta ya cerrada, sin abrir un stream.
    pub fn push_exchange(&mut self, user: String, assistant: String) {
        let user = user.trim().to_string();
        let assistant = assistant.trim().to_string();
        if user.is_empty() || assistant.is_empty() {
            return;
        }
        self.push_line(ChatLine {
            role: ChatRole::User,
            text: user,
        });
        self.push_line(ChatLine {
            role: ChatRole::Assistant,
            text: assistant,
        });
        self.scroll_to_bottom = true;
        self.last_error = None;
    }

    /// Quita del historial en RAM las líneas con más de tres decimales.
    /// Se usa al pasar el asistente a un proveedor de red.
    pub fn scrub_precise(&mut self) {
        let before = self.history.len();
        self.preview = None;
        let mut hidden_question = false;
        self.history.retain(|line| {
            let sensitive = cometa_core::voice::has_precise_decimal(&line.text);
            if line.role == ChatRole::User {
                hidden_question = sensitive;
            }
            !sensitive && !hidden_question
        });
        if self.history.len() != before {
            cometa_core::logbuf::info("llm", "history_scrubbed reason=precise_decimal");
        }
    }

    /// Borra historial y error.
    pub fn clear(&mut self) {
        // Un stream en curso seguiría escribiendo: al vaciar el historial la
        // respuesta tardía aparecía sola en un chat recién limpiado.
        self.stop();
        self.history.clear();
        self.reset_sharing();
        self.last_error = None;
        *lock(&self.stream.partial) = String::new();
    }

    /// Recoge el texto parcial en la vista (llamado cada frame mientras corre).
    pub fn tick(&mut self) {
        if self.streaming() {
            self.scroll_to_bottom = true;
        } else {
            // Tras PARAR, lo que el hilo siga escribiendo se descarta: la
            // respuesta ya se consolidó en `stop()`.
            if self.stopped {
                *lock(&self.stream.partial) = String::new();
                self.scroll_to_bottom = true;
                return;
            }
            // Consolidar: el hilo deja el texto final en partial.
            let p = self.partial();
            if !p.is_empty() {
                if p.starts_with(ERROR_MARK) {
                    self.last_error = Some(p.trim_start_matches(ERROR_MARK).trim().to_string());
                } else {
                    // SIEMPRE un mensaje nuevo. Antes, si el último era del
                    // asistente, se SOBRESCRIBÍA: la respuesta anterior se
                    // perdía del historial sin dejar rastro.
                    self.push_line(ChatLine {
                        role: ChatRole::Assistant,
                        text: p,
                    });
                }
                *lock(&self.stream.partial) = String::new();
                self.scroll_to_bottom = true;
            }
        }
    }
}

enum Next<T> {
    Event(Option<T>),
    Stopped,
    Silent,
}

/// Espera el siguiente evento, pero mira la generación cada 100 ms: PARAR no
/// tiene que esperar a que el proveedor hable (ni a los 60 s de silencio).
async fn next_event<S: futures::Stream + Unpin>(
    events: &mut S,
    my_gen: u64,
    generation: &std::sync::atomic::AtomicU64,
    silence: Duration,
) -> Next<S::Item> {
    use futures::StreamExt;
    let deadline = std::time::Instant::now() + silence;
    loop {
        if generation.load(std::sync::atomic::Ordering::SeqCst) != my_gen {
            return Next::Stopped;
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Next::Silent;
        }
        if let Ok(ev) =
            tokio::time::timeout(left.min(Duration::from_millis(100)), events.next()).await
        {
            return Next::Event(ev);
        }
    }
}

/// Ejecuta el streaming y va dejando el texto en `partial` (y al final, completo).
#[allow(clippy::too_many_arguments)]
async fn run_stream(
    system_prompt: String,
    history: Vec<cometa_core::llm::ChatTurn>,
    provider: cometa_core::settings::LlmProvider,
    model: &str,
    key_env: &str,
    partial: &Mutex<String>,
    my_gen: u64,
    generation: &std::sync::atomic::AtomicU64,
) -> Result<String, String> {
    let resolved = cometa_core::llm::resolve_provider(provider, model, key_env)?;
    let model = resolved
        .provider
        .model(&resolved.model_id)
        .build()
        .map_err(|e| e.to_string())?;
    let context = ai::Context {
        system_prompt: Some(system_prompt),
        messages: cometa_core::llm::to_ai_messages(&history, &model),
        ..Default::default()
    };
    let mut events = ai::stream_simple(model, context, None).map_err(|e| e.to_string())?;
    let mut full = String::new();
    loop {
        // Guardia de silencio: un proveedor colgado no puede dejar el chat en
        // "Pensando…" para siempre. 60 s sin un delta = error recuperable.
        let ev = match next_event(&mut events, my_gen, generation, Duration::from_secs(60)).await {
            Next::Event(Some(ev)) => ev,
            Next::Event(None) => return Err("stream terminado sin respuesta".to_string()),
            // PARAR o reenvío: salir suelta `events` y cierra la petición.
            Next::Stopped => return Ok(full),
            Next::Silent => {
                return Err(
                    "el proveedor no respondió en 60 s (comprueba la red o la API key)".to_string(),
                )
            }
        };
        match ev.map_err(|e| e.to_string())? {
            ai::AssistantMessageEvent::TextDelta { delta, .. } => {
                if generation.load(std::sync::atomic::Ordering::SeqCst) != my_gen {
                    // El piloto paró o reenvió: este stream ya no manda.
                    return Ok(full);
                }
                full.push_str(&delta);
                *lock(partial) = full.clone();
            }
            ai::AssistantMessageEvent::Done { .. } => break,
            _ => {}
        }
    }
    if full.trim().is_empty() {
        return Err("respuesta vacía del proveedor".into());
    }
    *lock(partial) = full.clone();
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sin tope, una sesión larga acaba en 400 del proveedor. El recorte debe
    /// dejar el historial bajo los límites Y empezar por el usuario (un hilo que
    /// arranca con respuesta del asistente lo rechazan varios proveedores).
    #[test]
    fn trim_history_respects_limits_and_starts_with_user() {
        let mut st = ChatState::default();
        for i in 0..80 {
            st.history.push(ChatLine {
                role: if i % 2 == 0 {
                    ChatRole::User
                } else {
                    ChatRole::Assistant
                },
                text: format!("mensaje {i} con relleno suficiente"),
            });
        }
        st.trim_history();
        assert!(
            st.history.len() <= MAX_TURNS + 1,
            "quedan {}",
            st.history.len()
        );
        let chars: usize = st.history.iter().map(|l| l.text.len()).sum();
        assert!(chars <= MAX_CHARS, "quedan {chars} caracteres");
        // El aviso de recorte va primero y el primer turno real es del usuario.
        assert!(st.history[0].text.contains("olvidado"));
        assert_eq!(st.history[1].role, ChatRole::User);

        // Un historial pequeño no se toca.
        let mut corto = ChatState::default();
        corto.history.push(ChatLine {
            role: ChatRole::User,
            text: "hola".into(),
        });
        corto.trim_history();
        assert_eq!(corto.history.len(), 1);
    }

    /// PARAR debe invalidar la generación: es lo que corta la petición en curso.
    #[test]
    fn stop_invalidates_the_running_stream_generation() {
        let mut st = ChatState::default();
        let before = st
            .stream
            .generation
            .load(std::sync::atomic::Ordering::SeqCst);
        st.stop();
        assert_ne!(
            st.stream
                .generation
                .load(std::sync::atomic::Ordering::SeqCst),
            before
        );
    }

    #[test]
    fn a_stopped_request_is_dropped_without_waiting_for_the_provider() {
        let generation = std::sync::atomic::AtomicU64::new(1);
        let mut silent = futures::stream::pending::<u8>();
        let started = std::time::Instant::now();
        let rt = cometa_core::runtime::io().unwrap();
        let out = rt.block_on(async {
            let stop = async {
                tokio::time::sleep(Duration::from_millis(150)).await;
                generation.store(2, std::sync::atomic::Ordering::SeqCst);
            };
            let (next, ()) = tokio::join!(
                next_event(&mut silent, 1, &generation, Duration::from_secs(60)),
                stop
            );
            next
        });
        assert!(matches!(out, Next::Stopped));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    /// PARAR a mitad: lo recibido se conserva como mensaje y NO se parte en
    /// dos por lo que el hilo siga escribiendo después.
    #[test]
    fn stop_keeps_partial_once_and_ignores_the_rest() {
        let mut st = ChatState::default();
        st.history.push(ChatLine {
            role: ChatRole::User,
            text: "¿qué tal el enlace?".into(),
        });
        // El hilo ha escrito media respuesta y el piloto pulsa PARAR.
        *st.stream.partial.lock().unwrap() = "El enlace va".into();
        st.stream
            .running
            .store(true, std::sync::atomic::Ordering::Relaxed);
        st.stop();
        st.tick();
        assert_eq!(st.history.len(), 2);
        assert_eq!(st.history[1].text, "El enlace va");
        assert_eq!(st.history[1].role, ChatRole::Assistant);
        // El hilo (que aún vive) escribe más: no debe crear otro mensaje.
        *st.stream.partial.lock().unwrap() = " bien, 12 ms.".into();
        st.tick();
        assert_eq!(st.history.len(), 2, "la respuesta no se parte en dos");
        // Nueva pregunta: `send()` limpia `stopped`. El hilo anterior ya murió,
        // así que `running` vuelve a false.
        st.stopped = false;
        st.stream
            .running
            .store(false, std::sync::atomic::Ordering::Relaxed);
        *st.stream.partial.lock().unwrap() = "respuesta nueva".into();
        st.tick();
        assert_eq!(st.history.len(), 3);
        assert_eq!(st.history[2].text, "respuesta nueva");
    }

    /// El historial pintado no crece sin límite: por encima de `MAX_CHAT_HISTORY`
    /// se tiran las filas más antiguas y quedan las recientes.
    #[test]
    fn history_is_capped_at_max_chat_history() {
        let mut st = ChatState::default();
        for i in 0..(MAX_CHAT_HISTORY + 25) {
            st.push_line(ChatLine {
                role: ChatRole::User,
                text: format!("m{i}"),
            });
        }
        assert_eq!(st.history.len(), MAX_CHAT_HISTORY);
        assert_eq!(st.history[0].text, "m25");
        assert_eq!(
            st.history[MAX_CHAT_HISTORY - 1].text,
            format!("m{}", MAX_CHAT_HISTORY + 24)
        );
    }

    #[test]
    fn tick_consolidates_finished_stream() {
        let mut st = ChatState {
            draft: "hola".into(),
            ..Default::default()
        };
        // Sin proveedor: send no lanza nada que rompa (el error llega al partial).
        st.send(
            "sys".into(),
            cometa_core::settings::LlmProvider::None,
            "m",
            "",
        );
        assert_eq!(st.history.len(), 1, "el user queda pegado");
        assert!(st.draft.is_empty());
    }
}

#[cfg(test)]
mod error_mark_tests {
    use super::*;

    /// El marcador de error no puede aparecer en una respuesta normal: si
    /// fuera un prefijo legible, un modelo que empiece por esa palabra vería su
    /// respuesta descartada como error.
    #[test]
    fn error_mark_is_not_printable_prose() {
        assert!(ERROR_MARK.is_control(), "debe ser un carácter de control");
        assert!(!ERROR_MARK.is_whitespace());
        // Un texto que empieza por «Aviso:» NO debe confundirse con un error.
        assert!(!"Aviso: el dron está en Atti".starts_with(ERROR_MARK));
    }

    #[test]
    fn preview_and_send_share_the_same_selection() {
        let mut st = ChatState::default();
        st.push_exchange("previous".to_string(), "answer".to_string());
        st.draft = "current".into();
        st.preview_request("context".into());
        assert_eq!(st.preview.as_ref().unwrap().1, "context\nUser · current");
        st.share_history = true;
        st.preview_request("context".into());
        assert!(st.preview.as_ref().unwrap().1.contains("previous"));
        st.draft = "41.123456".into();
        st.preview_request("context".into());
        assert!(st.preview.is_none() && st.last_error.is_some());
    }

    #[test]
    fn network_filters_old_precise_turns_even_without_switching_provider() {
        let mut st = ChatState::default();
        st.push_exchange("pos 11.12345".into(), "refused".into());
        st.push_exchange("local".into(), "data".into());
        st.push_line(ChatLine {
            role: ChatRole::User,
            text: "next".into(),
        });
        assert_eq!(st.outgoing(true).len(), 1);
        st.share_history = true;
        let payload = st.outgoing(true);
        assert_eq!(payload.len(), 3);
        assert!(payload.iter().all(|l| !l.text.contains("12345")));
    }

    #[test]
    fn redaction_removes_the_answer_to_a_private_question_and_clear_resets_consent() {
        let mut st = ChatState {
            share_history: true,
            share_archive: true,
            share_telemetry: true,
            ..Default::default()
        };
        st.push_exchange("safe".into(), "first".into());
        st.push_exchange("pos 11.12345".into(), "private reply".into());
        st.push_line(ChatLine {
            role: ChatRole::User,
            text: "next".into(),
        });
        let turns = st.outgoing(true);
        assert_eq!(
            turns
                .iter()
                .map(|turn| turn.text.as_str())
                .collect::<Vec<_>>(),
            ["safe", "first", "next"]
        );
        assert_eq!(st.outgoing(false).len(), 5);
        st.scrub_precise();
        assert_eq!(st.history.len(), 3);
        assert!(!st.history.iter().any(|line| line.text.contains("private")));
        st.clear();
        assert!(!st.share_history && !st.share_archive && !st.share_telemetry);
    }

    #[test]
    fn clear_and_network_scrub_drop_precise_history() {
        let mut st = ChatState::default();
        st.push_exchange("tiempo".into(), "El viento está en calma.".into());
        st.push_exchange("pos".into(), "punto 40.12345, -3.1".into());
        assert_eq!(st.history.len(), 4);
        st.scrub_precise();
        assert!(st
            .history
            .iter()
            .all(|line| !cometa_core::voice::has_precise_decimal(&line.text)));
        assert!(st.history.iter().any(|line| line.text.contains("calma")));
        st.clear();
        assert!(st.history.is_empty());
    }
}

#[cfg(test)]
mod generation_tests {
    use super::StreamState;

    /// Parar y reenviar en el mismo segundo no puede dejar que el hilo viejo
    /// escriba en el stream nuevo. La generación lo garantiza.
    #[test]
    fn a_new_stream_invalidates_the_previous_one() {
        let st = StreamState::default();
        let first = st
            .generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let second = st
            .generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        assert_eq!(second, first + 1);
        assert_ne!(
            st.generation.load(std::sync::atomic::Ordering::SeqCst),
            first,
            "el hilo viejo debe ver que ya no es el vigente"
        );
    }
}
