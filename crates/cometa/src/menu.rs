//! Names shared by the menu pages: which page a key opens, the settings
//! sections, the notes of each version and the searches that ignore accents.
use std::sync::{Arc, Mutex};

use cometa_core::sync::lock;

use crate::app::CometaApp;

/// ASISTENTE (AJUSTES): estado del listado remoto de modelos. El fetch corre
/// en un hilo con runtime tokio propio (mismo patrón que el chat): la UI solo
/// lee el Mutex y si falla cae al input manual — nunca un bloqueo duro.
#[derive(Default)]
pub struct LlmModelsState {
    /// Modelos ordenados del proveedor actual; vacío si no cargó o falló.
    pub models: Arc<Mutex<Vec<String>>>,
    /// Una petición en curso (evita lanzar hilos por frame).
    pub loading: Arc<std::sync::atomic::AtomicBool>,
    /// Proveedor del último intento (recargar solo al cambiar de proveedor).
    pub fetched_for: Arc<Mutex<Option<cometa_core::settings::LlmProvider>>>,
    /// Último error del listado ("no pude listar: comprueba la key").
    pub error: Arc<Mutex<Option<String>>>,
    /// A refetch arrived while a request was in flight; rerun on completion.
    pub rerun: Arc<std::sync::atomic::AtomicBool>,
}

impl LlmModelsState {
    /// Lanza el listado si toca (proveedor nuevo o aún sin intento) y no hay
    /// otro en curso. El resultado llega al Mutex; la UI se entera por frame.
    pub fn ensure_fetched(&self, provider: cometa_core::settings::LlmProvider, key_env: &str) {
        if *lock(&self.fetched_for) == Some(provider)
            || self.loading.load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        if self
            .loading
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let models = self.models.clone();
        let error = self.error.clone();
        let fetched_for = self.fetched_for.clone();
        let loading = self.loading.clone();
        let rerun = self.rerun.clone();
        let key_env = key_env.to_string();
        // Copias para el camino de error del spawn (las originales se mueven
        // al hilo). Sin esto `loading` se quedaba true para siempre.
        let loading_err = self.loading.clone();
        let error_err = self.error.clone();
        let fetched_for_err = self.fetched_for.clone();
        let provider_err = provider;
        std::thread::Builder::new()
            .name("cometa-llm-models".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        *lock(&error) = Some(format!("No pude arrancar el listado: {e}"));
                        *lock(&fetched_for) = Some(provider);
                        loading.store(false, std::sync::atomic::Ordering::Relaxed);
                        return;
                    }
                };
                let res = rt.block_on(cometa_core::llm::list_models(provider, &key_env));
                match res {
                    Ok(list) => {
                        *lock(&models) = list;
                        *lock(&error) = None;
                    }
                    Err(e) => {
                        lock(&models).clear();
                        *lock(&error) = Some(e);
                    }
                }
                let pending = rerun.swap(false, std::sync::atomic::Ordering::Relaxed);
                *lock(&fetched_for) = if pending { None } else { Some(provider) };
                loading.store(false, std::sync::atomic::Ordering::Relaxed);
            })
            .map_err(|e| {
                // Sin esto, `loading` se quedaba true y RECARGAR deshabilitado
                // para siempre ("listando modelos…" eterno).
                loading_err.store(false, std::sync::atomic::Ordering::Relaxed);
                *lock(&fetched_for_err) = Some(provider_err);
                *lock(&error_err) = Some(format!("No pude arrancar el listado: {e}"));
            })
            .ok();
    }

    /// Fuerza otra pasada (botón "recargar lista").
    pub fn refetch(&self, provider: cometa_core::settings::LlmProvider, key_env: &str) {
        *lock(&self.fetched_for) = None;
        if self.loading.load(std::sync::atomic::Ordering::Relaxed) {
            self.rerun.store(true, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        self.ensure_fetched(provider, key_env);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Tab {
    #[default]
    Connection,
    Settings,
    Log,
    Replay,
    Pad,
    Fauna,
    Assistant,
    Autopilot,
}

impl Tab {
    #[cfg(test)]
    pub(crate) const ALL: [Tab; 7] = [
        Tab::Connection,
        Tab::Settings,
        Tab::Log,
        Tab::Replay,
        Tab::Pad,
        Tab::Fauna,
        Tab::Assistant,
    ];

    /// Fuente única del orden visual, la cruceta y los atajos F1…F7.
    pub(crate) const NAV: [Tab; 7] = [
        Tab::Connection,
        Tab::Fauna,
        Tab::Log,
        Tab::Replay,
        Tab::Pad,
        Tab::Assistant,
        Tab::Settings,
    ];

    /// Tecla de función que abre esta pestaña (1..7); None = pestaña sin F-key.
    /// Tecla F de la pestaña = su POSICIÓN EN LA NAV VISUAL (`NAV`), no el
    /// orden del enum. Antes la nav se pintaba con `NAV` y las teclas salían
    /// de `ALL`: F5 abría REPLAY pero el botón de F5 era MANDO.
    pub fn fkey(self) -> Option<u8> {
        if self == Self::Autopilot {
            return Some(10);
        }
        let i = Self::NAV.iter().position(|&t| t == self)?;
        Some((i + 1) as u8)
    }

    /// Pestaña que abre la tecla Fn (1..7), en el orden de la nav.
    pub fn from_fkey(n: u8) -> Self {
        if n == 10 {
            return Self::Autopilot;
        }
        Self::NAV
            .get((n.clamp(1, 7) - 1) as usize)
            .copied()
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFilter {
    #[default]
    All,
    Info,
    Warn,
    Error,
}

impl LogFilter {
    fn min_level(self) -> cometa_core::logbuf::Level {
        use cometa_core::logbuf::Level;
        match self {
            LogFilter::All => Level::Debug,
            LogFilter::Info => Level::Info,
            LogFilter::Warn => Level::Warn,
            LogFilter::Error => Level::Error,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    Flight,
    Safety,
    Zones,
    Video,
    Practice,
    Links,
    System,
    Keys,
    Stream,
}

impl SettingsPage {
    const PAGES: [(&'static str, Option<Self>); 9] = [
        ("Vuelo", Some(Self::Flight)),
        ("Seguridad", Some(Self::Safety)),
        ("Zonas UAS", Some(Self::Zones)),
        ("Vídeo", Some(Self::Video)),
        ("Práctica", Some(Self::Practice)),
        ("Enlaces", Some(Self::Links)),
        ("Atajos", Some(Self::Keys)),
        ("Emisión", Some(Self::Stream)),
        ("Sistema", Some(Self::System)),
    ];
    fn label(self) -> &'static str {
        Self::PAGES
            .iter()
            .find(|(_, page)| *page == Some(self))
            .map_or("", |(label, _)| label)
    }
}

// ---------------------------------------------------------------------------
// CONEXIÓN
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// AJUSTES
// ---------------------------------------------------------------------------

/// Minúsculas sin tildes, para buscar «video» y encontrar «vídeo».
pub(crate) fn fold(s: &str) -> String {
    s.to_lowercase()
        .replace('ß', "ss")
        .replace('æ', "ae")
        .replace('œ', "oe")
        .chars()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'ę' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ı' => 'i',
            'ł' => 'l',
            'ñ' | 'ń' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ś' => 's',
            'ş' => 's',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' => 'z',
            'ğ' => 'g',
            'ţ' => 't',
            c => c,
        })
        .collect()
}

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
const THIRD_PARTY: &str = include_str!("../../../THIRD-PARTY.md");
const GEIST_OFL: &str = include_str!("../assets/fonts/OFL.txt");

/// CHANGELOG → (título, cuerpo) por versión, la más nueva primero.
/// «## [0.4.1] — 2026-12-11» se muestra como «0.4.1 · 2026-12-11».
fn changelog_sections(md: &str) -> Vec<(String, &str)> {
    let mut out = Vec::new();
    let mut rest = md;
    while let Some(i) = rest.find("\n## [") {
        let block = &rest[i + 1..];
        let end = block[3..].find("\n## ").map_or(block.len(), |j| j + 3);
        let (head, body) = block[..end].split_once('\n').unwrap_or((&block[..end], ""));
        // trim_end: un checkout de Windows con autocrlf deja «\r» al final.
        let title = head
            .trim_end()
            .trim_start_matches("## ")
            .replace(['[', ']'], "")
            .replace(" — ", " · ");
        out.push((title, body.trim()));
        rest = &block[end..];
    }
    out
}

// ---------------------------------------------------------------------------
// REGISTRO
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// MANDO
// ---------------------------------------------------------------------------

/// Stick mode the link uses right now. ELRS keeps the previous one until
/// control is turned on again, while the settings may already hold the new one.
fn live_mode(app: &CometaApp) -> u8 {
    if app.is_elrs() {
        app.controller
            .shared()
            .map(|shared| lock(&shared.controls).control_mode)
            .unwrap_or(app.settings.mode)
    } else {
        app.settings.mode
    }
}

/// Refleja la asignación del enlace: en modo 1 CRSF intercambia los
/// canales verticales y el enlace Wi-Fi intercambia ambos sticks.
fn stick_labels(mode: u8, method: &str) -> (&'static str, &'static str) {
    match (mode, method) {
        (1, "crsf") => ("cabeceo ↕ · guiñada ↔", "gas ↕ · alabeo ↔"),
        (1, _) => ("cabeceo ↕ · alabeo ↔", "gas ↕ · guiñada ↔"),
        _ => ("gas ↕ · guiñada ↔", "cabeceo ↕ · alabeo ↔"),
    }
}

/// Sugerencias del chat vacío. Cada una resuelve con las consultas locales del
/// asistente en los siete idiomas.
const ASSISTANT_PROMPTS: [&str; 4] = [
    "¿Qué tiempo hace?",
    "¿Hay espacio aéreo restringido?",
    "¿Hay tráfico cerca?",
    "¿Cuál fue el último vuelo?",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_labels_follow_the_active_link() {
        let (left, right) = stick_labels(2, "wifi");
        assert_eq!(stick_labels(1, "ble"), (right, left));
        assert_eq!(stick_labels(2, "crsf"), (left, right));
        assert_eq!(
            stick_labels(1, "crsf"),
            ("cabeceo ↕ · guiñada ↔", "gas ↕ · alabeo ↔")
        );
    }

    #[test]
    fn changelog_starts_with_this_version() {
        fn version(title: &str) -> &str {
            title.split_once(" · ").map_or(title, |(v, _)| v)
        }
        let secs = changelog_sections(CHANGELOG);
        assert!(secs.len() >= 5, "una sección por versión");
        assert_eq!(
            version(&secs[0].0),
            cometa_core::VERSION,
            "falta la entrada de {} en CHANGELOG.md: {}",
            cometa_core::VERSION,
            secs[0].0
        );
        assert_eq!(
            secs.iter()
                .filter(|(title, _)| version(title) == cometa_core::VERSION)
                .count(),
            1
        );
        let preview = changelog_sections("# C\n\n## [1.1.0-alpha.10] — Unreleased\r\n- a\r\n");
        assert_eq!(version(&preview[0].0), "1.1.0-alpha.10");
        assert_ne!(version(&preview[0].0), "1.1.0-alpha.1");
        assert_ne!(version(&preview[0].0), "1.1.0");
        assert!(secs.iter().all(|(t, b)| !t.contains('[') && !b.is_empty()));
        let two = changelog_sections("# C\n\n## [0.2.0] — hoy\n- b\n\n## [0.1.0]\n- a\n");
        assert_eq!(
            two,
            vec![
                ("0.2.0 · hoy".to_string(), "- b"),
                ("0.1.0".to_string(), "- a")
            ]
        );
    }

    #[test]
    fn fold_ignores_accents_and_case() {
        assert_eq!(fold("Batería vídeo"), "bateria video");
        assert_eq!(fold("Vi\u{301}deo Łódź Œil"), "video lodz oeil");
        assert_eq!(fold("Straße Öl Çağrı"), "strasse ol cagri");
        assert!(fold("vídeo captura").contains(&fold("video")));
    }

    /// La tecla F de cada pestaña es su POSICIÓN EN LA NAV. Este test existe
    /// porque antes la nav se pintaba con NAV y las teclas salían de ALL:
    /// F5 abría REPLAY mientras el botón de F5 decía MANDO.
    #[test]
    fn fkeys_follow_the_visual_nav() {
        for (n, tab) in Tab::NAV.iter().enumerate() {
            assert_eq!(
                Tab::from_fkey((n + 1) as u8),
                *tab,
                "la posición {} de la nav debe ser F{}",
                n + 1,
                n + 1
            );
            assert_eq!(tab.fkey(), Some((n + 1) as u8));
        }
        assert_eq!(Tab::from_fkey(0), Tab::Connection);
        assert_eq!(Tab::from_fkey(42), Tab::Settings);
        // Y ninguna pestaña se queda sin tecla.
        assert!(Tab::ALL.iter().all(|t| t.fkey().is_some()));
    }

    #[test]
    fn assistant_suggestions_answer_with_local_tools_in_every_language() {
        let raw = include_str!("../assets/i18n/menu.tsv");
        let facts = cometa_core::voice::Facts::default();
        for prompt in ASSISTANT_PROMPTS {
            let row = raw
                .lines()
                .find(|line| line.split('\t').next() == Some(prompt))
                .unwrap_or_else(|| panic!("falta {prompt:?} en menu.tsv"));
            let cells: Vec<&str> = row.split('\t').collect();
            assert_eq!(cells.len(), 7);
            for (lang, text) in cells.iter().enumerate() {
                let ok = matches!(
                    cometa_core::voice::interpret(text, &facts),
                    cometa_core::voice::Turn::Answered { .. }
                );
                assert!(
                    ok,
                    "idioma {lang}: {text:?} no resuelve con herramientas locales"
                );
            }
        }
    }
}
