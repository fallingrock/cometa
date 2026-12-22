//! Idioma local de la interfaz. El texto se traduce al pintar, después de
//! calcular estados, atajos e identificadores. No se toca el protocolo.
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    OnceLock,
};

const LANGS: [(&str, &str); 7] = [
    ("es", "Español"),
    ("en", "English"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("ru", "Русский"),
    ("ca", "Català"),
    ("zh", "简体中文"),
];
const UI: &str = concat!(
    include_str!("../assets/i18n/ui.tsv"),
    include_str!("../assets/i18n/deck.tsv"),
    include_str!("../assets/i18n/menu.tsv"),
    include_str!("../assets/i18n/studio.tsv"),
    include_str!("../assets/i18n/maps.tsv"),
    include_str!("../assets/i18n/guide.tsv"),
    include_str!("../assets/i18n/guide_replay.tsv"),
    include_str!("../assets/i18n/control.tsv"),
    include_str!("../assets/i18n/web.tsv"),
    include_str!("../assets/i18n/web-bench.tsv"),
    include_str!("../assets/i18n/web-maps.tsv"),
    include_str!("../assets/i18n/web-flights.tsv"),
    include_str!("../assets/i18n/web-vision.tsv"),
    include_str!("../assets/i18n/web-world.tsv"),
    include_str!("../assets/i18n/web-pilot.tsv"),
    include_str!("../assets/i18n/web-settings.tsv"),
);
static LANGUAGE: AtomicUsize = AtomicUsize::new(0);
const SYSTEM: usize = LANGS.len();
static PREFERENCE: AtomicUsize = AtomicUsize::new(SYSTEM);

type Row = [&'static str; 7];
struct Catalog {
    strings: HashMap<&'static str, Row>,
    templates: Vec<(Vec<&'static str>, Row)>,
}
fn catalog() -> &'static Catalog {
    static DATA: OnceLock<Catalog> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut strings = HashMap::new();
        let mut templates = Vec::new();
        for line in UI.lines().skip(1) {
            let Ok(row): Result<Row, _> = line.split('\t').collect::<Vec<_>>().try_into() else {
                continue;
            };
            if row[0].contains('~') {
                templates.push((row[0].split('~').collect::<Vec<_>>(), row));
            }
            strings.insert(row[0], row);
        }
        // Longest prefix first; on a tie, the template with more fixed text wins.
        templates.sort_by_key(|(parts, _)| {
            let fixed = parts.iter().map(|p| p.len()).sum::<usize>();
            (std::cmp::Reverse(parts[0].len()), std::cmp::Reverse(fixed))
        });
        Catalog { strings, templates }
    })
}

fn index_of(tag: &str) -> Option<usize> {
    let code = tag
        .trim()
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or_default();
    LANGS
        .iter()
        .position(|(id, _)| code.eq_ignore_ascii_case(id))
}

fn preference(override_tag: Option<&str>, saved: Option<&str>) -> usize {
    override_tag
        .and_then(index_of)
        .or_else(|| saved.and_then(index_of))
        .unwrap_or(SYSTEM)
}

fn effective(choice: usize, locale: impl FnOnce() -> String) -> usize {
    if choice == SYSTEM {
        index_of(&locale()).unwrap_or(1)
    } else {
        choice
    }
}

fn apply(choice: usize) {
    LANGUAGE.store(effective(choice, system_locale), Ordering::Relaxed);
    PREFERENCE.store(choice, Ordering::Relaxed);
}

fn read_choice(profile: &std::path::Path, override_tag: Option<&str>) -> usize {
    let saved = std::fs::read_to_string(profile.join("language")).ok();
    preference(override_tag, saved.as_deref())
}

/// Read the explicit preference without applying a process or OS override.
pub(crate) fn saved_language(profile: &std::path::Path) -> Option<&'static str> {
    LANGS.get(read_choice(profile, None)).map(|&(tag, _)| tag)
}

pub fn init() {
    let env = std::env::var("COMETA_LANG").ok();
    apply(read_choice(
        &cometa_core::cred::config_dir(),
        env.as_deref(),
    ));
}

/// Use the display language, independently of date and number formatting.
fn system_locale() -> String {
    #[cfg(windows)]
    let tag = windows_locale();

    // `LANG` viene del shell (a menudo `C.UTF-8`), no del idioma de Ajustes.
    #[cfg(target_os = "macos")]
    let tag = macos_locale();

    #[cfg(all(unix, not(target_os = "macos")))]
    let tag = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|tag| !tag.trim().is_empty());

    #[cfg(not(any(windows, unix)))]
    let tag = None;

    tag.unwrap_or_default()
}

/// Primer idioma de Ajustes en macOS: `AppleLanguages` es una lista `("es-ES", "en-US")`.
#[cfg(target_os = "macos")]
fn macos_locale() -> Option<String> {
    let read = |key: &str| {
        let out = cometa_core::proc::command("/usr/bin/defaults")
            .args(["read", "-g", key])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        parse_locale(&String::from_utf8_lossy(&out.stdout))
    };
    read("AppleLanguages").or_else(|| read("AppleLocale"))
}

/// `("es-ES", "en-US")` o `en_US` → el primer tag. Sin esto, el `("…")` rompía el índice.
#[cfg(target_os = "macos")]
fn parse_locale(text: &str) -> Option<String> {
    let first = text
        .trim()
        .trim_start_matches('(')
        .split([',', ')'])
        .next()?;
    let tag = first.trim().trim_matches('"').trim();
    (!tag.is_empty()).then(|| tag.to_string())
}

#[cfg(windows)]
fn windows_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut len) = (0, 0);
    // SAFETY: the first call requests the number of UTF-16 units including the
    // terminators. The second gets exactly that capacity. A concurrent change
    // to the language list can cause an error, in which case we fall back.
    if unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut len,
        )
    } == 0
        || len < 2
    {
        return None;
    }
    let mut buffer = vec![0u16; len as usize];
    if unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buffer.as_mut_ptr(), &mut len)
    } == 0
        || count == 0
    {
        return None;
    }
    let first = buffer.split(|&v| v == 0).next()?;
    String::from_utf16(first).ok()
}

pub fn t(source: &str) -> &str {
    let lang = LANGUAGE.load(Ordering::Relaxed);
    if lang == 0 {
        return source;
    }
    catalog()
        .strings
        .get(source)
        .map_or(source, |row| row[lang])
}

/// A wording with its values: each `~` takes the next one. `t()` of the page
/// does the same (`ui/src/lib/t.ts`).
pub(crate) fn fill(source: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut values = values.iter();
    let mut out = String::new();
    for (i, part) in t(source).split('~').enumerate() {
        if i > 0 {
            if let Some(value) = values.next() {
                out.push_str(&value.to_string());
            }
        }
        out.push_str(part);
    }
    out
}

// Los huecos conservan su orden. Números, unidades y rutas se mantienen
// intactos. Solo se reconocen plantillas completas de la tabla local.
fn substitute(text: &str, parts: &[&str], target: &str, lang: usize) -> Option<String> {
    let mut tail = text.strip_prefix(parts[0])?;
    let mut out = String::new();
    let mut labels = target.split('~');
    for (i, sep) in parts.iter().enumerate().skip(1) {
        out.push_str(labels.next()?);
        let field = if i == parts.len() - 1 {
            tail.strip_suffix(sep)?
        } else {
            let (field, rest) = tail.split_once(sep)?;
            tail = rest;
            field
        };
        // Nested reasons ("prefix: reason") are UI keys too, but names and
        // paths inside «…» or other placeholders must stay verbatim.
        let nested = parts
            .get(i - 1)
            .is_some_and(|p| p.ends_with(": ") || p.ends_with(" — "));
        if nested {
            out.push_str(&translate(field, lang));
        } else {
            out.push_str(field);
        }
    }
    out.push_str(labels.next()?);
    Some(out)
}

fn translate(source: &str, lang: usize) -> std::borrow::Cow<'_, str> {
    if lang == 0 || source.is_empty() {
        return source.into();
    }
    let data = catalog();
    if let Some(row) = data.strings.get(source) {
        return row[lang].into();
    }
    for (parts, row) in &data.templates {
        if let Some(s) = substitute(source, parts, row[lang], lang) {
            return s.into();
        }
    }
    for sep in ["\n", " · "] {
        if source.contains(sep) {
            let pieces = source
                .split(sep)
                .map(|p| translate(p, lang))
                .collect::<Vec<_>>();
            return pieces.join(sep).into();
        }
    }
    // "<technical prefix>: <known reason>" (capture profile, port): the prefix
    // stays verbatim, the reason is a UI key.
    if let Some((head, reason)) = source.rsplit_once(": ") {
        if let Some(row) = data.strings.get(reason) {
            return format!("{head}: {}", row[lang]).into();
        }
    }
    source.into()
}

/// Eight-point compass direction in the interface language.
pub fn compass(deg: f64) -> &'static str {
    const POINTS: [[&str; 8]; 7] = [
        ["N", "NE", "E", "SE", "S", "SO", "O", "NO"],
        ["N", "NE", "E", "SE", "S", "SW", "W", "NW"],
        ["N", "NE", "E", "SE", "S", "SO", "O", "NO"],
        ["N", "NO", "O", "SO", "S", "SW", "W", "NW"],
        ["С", "СВ", "В", "ЮВ", "Ю", "ЮЗ", "З", "СЗ"],
        ["N", "NE", "E", "SE", "S", "SO", "O", "NO"],
        ["北", "东北", "东", "东南", "南", "西南", "西", "西北"],
    ];
    let lang = LANGUAGE.load(Ordering::Relaxed).min(POINTS.len() - 1);
    POINTS[lang][((deg + 22.5).rem_euclid(360.) / 45.) as usize % 8]
}

pub fn render(source: &str) -> std::borrow::Cow<'_, str> {
    translate(source, LANGUAGE.load(Ordering::Relaxed))
}
pub fn text(source: impl AsRef<str>) -> String {
    render(source.as_ref()).into_owned()
}

/// A UI key in another language than the current one (`code` is `es`, `en`, …).
pub(crate) fn text_in(source: &str, code: &str) -> String {
    translate(source, index_of(code).unwrap_or(1)).into_owned()
}

/// Every text of the interface in one language, for the page. The key is the
/// Spanish wording, with `~` where a value goes. Empty for Spanish itself.
pub(crate) fn table(code: &str) -> HashMap<&'static str, &'static str> {
    let Some(lang) = index_of(code).filter(|&lang| lang > 0) else {
        return HashMap::new();
    };
    let rows = catalog().strings.values();
    rows.map(|row| (row[0], row[lang])).collect()
}

/// English wording of a UI key, for technical logs that must stay English.
pub fn english(source: &str) -> String {
    translate(source, 1).into_owned()
}

/// Short labels supply settings synonyms in all supported languages. Build
/// the folded dictionary only when someone actually uses search.
pub(crate) fn search_labels() -> &'static [(String, String)] {
    static LABELS: OnceLock<Vec<(String, String)>> = OnceLock::new();
    LABELS.get_or_init(|| {
        catalog()
            .strings
            .values()
            .filter(|row| !row[0].contains('~'))
            .filter_map(|row| {
                let source = crate::menu::fold(row[0]);
                if source.chars().count() < 3 || source.split_whitespace().count() > 5 {
                    return None;
                }
                Some((source, crate::menu::fold(&row[1..].join(" "))))
            })
            .collect()
    })
}

pub(crate) fn language_code() -> &'static str {
    LANGS[LANGUAGE.load(Ordering::Relaxed)].0
}

pub fn picker(ui: &mut egui::Ui) {
    let current = PREFERENCE.load(Ordering::Relaxed);
    let lang = LANGUAGE.load(Ordering::Relaxed);
    let mut chosen = current;
    egui::ComboBox::from_id_salt("interface_language")
        .selected_text(LANGS[lang].1)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = crate::theme::TOUCH_MIN;
            ui.selectable_value(&mut chosen, SYSTEM, t("Sistema"));
            ui.separator();
            for (i, (_, name)) in LANGS.iter().enumerate() {
                ui.selectable_value(&mut chosen, i, *name);
            }
        })
        .response
        .on_hover_text(t("Idioma"));
    if chosen != current {
        apply(chosen);
        let tag = LANGS.get(chosen).map_or("system", |&(tag, _)| tag);
        if let Err(e) = cometa_core::cred::atomic_write_text(
            &cometa_core::cred::config_dir().join("language"),
            tag,
        ) {
            eprintln!("language: {e}");
        }
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_order_and_follow_system() {
        for (i, (tag, _)) in LANGS.iter().enumerate() {
            assert_eq!(effective(preference(None, None), || format!("{tag}-XX")), i);
            assert_eq!(
                effective(preference(None, Some(tag)), || panic!("explicit choice")),
                i
            );
        }
        assert_eq!(preference(Some("EN_GB"), Some("de")), 1);
        assert_eq!(preference(Some(""), Some("de")), 3);
        assert_eq!(
            effective(preference(None, Some("system")), || "fr_CA.UTF-8".into()),
            2
        );
        assert_eq!(
            effective(preference(None, Some("bad")), || "ca@valencia".into()),
            5
        );
        assert_eq!(effective(preference(None, None), || "pt-BR".into()), 1);
        assert_eq!(effective(SYSTEM, String::new), 1);
    }

    #[test]
    fn the_page_gets_whole_catalogs_and_nothing_for_spanish() {
        let english = table("en");
        assert_eq!(
            english["Pantalla completa"],
            translate("Pantalla completa", 1)
        );
        assert!(english.keys().any(|key| key.contains('~')));
        assert_eq!(table("zh").len(), english.len());
        assert!(table("es").is_empty() && table("../x").is_empty());
    }

    #[test]
    fn values_fill_the_gaps_in_order() {
        assert_eq!(fill("Foto ~ de ~", &[&3, &"x"]), "Foto 3 de x");
        assert_eq!(fill("Sin huecos", &[&3]), "Sin huecos");
        assert_eq!(fill("Falta ~", &[]), "Falta ");
    }

    #[test]
    fn english_log_text_and_nested_reasons_translate() {
        assert_eq!(
            english("CoreWLAN no pudo asociar a la red del dron (concede Ubicación)"),
            "CoreWLAN could not join the drone network (grant Location)"
        );
        let rendered = translate(
            "Wi-Fi del dron sin validar: No se pudo leer el BSSID asociado (concede Ubicación o vuelve a emparejar)",
            1,
        );
        assert_eq!(
            rendered,
            "Drone Wi-Fi not validated: Could not read the associated BSSID (grant Location or pair again)"
        );
        let rendered = translate(
            "No se pudo validar la Wi-Fi del dron: CoreWLAN no pudo asociar a la red del dron",
            1,
        );
        assert_eq!(
            rendered,
            "Could not validate the drone Wi-Fi: CoreWLAN could not join the drone network"
        );
        // Profile names inside «…» are data, not UI keys: keep them verbatim.
        assert_eq!(
            translate("Perfil «Vuelo» guardado", 1),
            "Profile “Vuelo” saved"
        );
        // Capture errors: "<format> · <profile>: <reason>" keeps the technical
        // profile and translates only the known reason.
        assert_eq!(
            translate(
                "dshow · 1280x720@30 mjpeg: capturadora en uso por otra aplicación",
                1
            ),
            "dshow · 1280x720@30 mjpeg: capture device in use by another application"
        );
        assert_eq!(translate("auto: algo sin fila", 1), "auto: algo sin fila");
        assert_eq!(
            translate("Activa ahora: Mando", 1),
            "Active now: Controller"
        );
        assert_eq!(
            translate(
                "Steam está abierto y puede quedarse el mando (Steam Input). Ciérralo para que XInput llegue a Cometa.",
                1
            ),
            "Steam is open and may keep the controller (Steam Input). Close it so XInput reaches Cometa."
        );
    }

    #[test]
    fn neo_pairing_prompt_translates_both_lines() {
        let (title, _, body) =
            crate::format::connection_summary(None, "ble_button", "", false, 0.0);
        assert_eq!(body.lines().count(), 2);
        for (lang, (tag, _)) in LANGS.iter().enumerate().skip(1) {
            assert_ne!(translate(&title, lang), title, "{tag}");
            let translated = translate(&body, lang);
            assert_eq!(translated.lines().count(), 2, "{tag}");
            for (original, line) in body.lines().zip(translated.lines()) {
                assert_ne!(original, line, "{tag}");
            }
        }
    }

    #[test]
    fn preflight_and_vision_feedback_translate_each_component() {
        for (lang, (tag, _)) in LANGS.iter().enumerate().skip(1) {
            for source in [
                "Despegue bloqueado: aterrizaje en curso",
                "Despegue cancelado: se ha perdido el enlace",
                "GPS débil: 7 sats (necesarios 12 estables 10 s)",
                "sin GPS se despega desde la pantalla",
                "Despegue bloqueado: batería insuficiente (8% ≤ 12%)",
                "VISIÓN: 2 avistamientos",
                "Sin almacén de avistamientos",
                "No se pudo guardar el avistamiento",
                "Telemetría del simulador no disponible",
            ] {
                assert_ne!(translate(source, lang), source, "{tag} {source}");
            }
            let gps = translate("GPS débil: 7 sats (necesarios 12 estables 10 s)", lang);
            assert!(
                ["7", "12", "10"].iter().all(|field| gps.contains(field)),
                "{tag} {gps}"
            );
        }
    }

    #[test]
    fn all_rows_are_complete_and_keep_fields() {
        let mut seen = std::collections::HashSet::new();
        for row in UI.lines().skip(1) {
            let cells = row.split('\t').collect::<Vec<_>>();
            assert_eq!(cells.len(), LANGS.len(), "{row}");
            assert!(seen.insert(cells[0]), "{row}");
            let n = cells[0].matches('~').count();
            assert!(
                cells
                    .iter()
                    .all(|c| !c.trim().is_empty() && c.matches('~').count() == n),
                "{row}"
            );
        }
        assert_eq!(index_of("zh-CN"), Some(6));
        assert_eq!(index_of("ca_ES"), Some(5));
        assert_eq!(index_of("unknown"), None);
        // Primer arranque: el locale del sistema decide; lo que no hablamos es inglés.
        assert_eq!(index_of("en_US"), Some(1));
        assert_eq!(index_of("fr-FR"), Some(2));
        assert_eq!(index_of("de_DE.UTF-8"), Some(3));
        assert_eq!(index_of("C.UTF-8"), None);
        assert_eq!(index_of("ja_JP"), None);
        // Salida real de `defaults read -g AppleLanguages` / `AppleLocale`.
        #[cfg(target_os = "macos")]
        {
            assert_eq!(
                parse_locale("(\n    \"es-ES\",\n    \"en-US\"\n)").as_deref(),
                Some("es-ES")
            );
            assert_eq!(parse_locale("en_GB\n").as_deref(), Some("en_GB"));
            assert_eq!(parse_locale(""), None);
        }
        for lang in 1..7 {
            for word in [
                "ATERRIZAR YA",
                "Despegar",
                "Probar demo · F9",
                "Conexión",
                "Sin datos",
                "Ajustes",
                "Cerrar",
                "Mantener 1 s",
                "¿DESARMAR ELRS?",
                "Descargar zona",
                "Enlace y telemetría",
                "Tienda de modelos",
                "Grabación doble",
                "Historial de misiones",
                "Usar este peso",
                "Buscar actualización",
                "Posición del piloto",
                "España completa",
                "Abrir la Tienda de modelos",
            ] {
                assert_ne!(translate(word, lang), word, "{lang} {word}");
            }
            // Composite strings are rebuilt part by part, with nothing left in Spanish.
            for (text, spanish) in [
                (
                    "Este equipo · Recomendado · recursos suficientes",
                    "Recomendado",
                ),
                ("Dron · última posición hace 3 s", "posición"),
                (
                    "Foto guardada · IMG_0001.jpg · resolución de pantalla",
                    "resolución",
                ),
            ] {
                let out = translate(text, lang);
                assert!(!out.contains(spanish), "{lang} {out}");
            }
            let msg = translate("BATERÍA BAJA 17% — GPS", lang);
            assert!(msg.contains("17%") && msg.contains("GPS"), "{msg}");
            assert_eq!(translate("USB Camera 001", lang), "USB Camera 001");
        }
    }
}
