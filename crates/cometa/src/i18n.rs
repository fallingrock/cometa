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
const UI: &str = include_str!("../assets/i18n/ui.tsv");
static LANGUAGE: AtomicUsize = AtomicUsize::new(0);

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
            } else {
                strings.insert(row[0], row);
            }
        }
        // Longest prefix first; on a tie, the template with more fixed text wins.
        templates.sort_by_key(|(parts, _)| {
            let fixed = parts.iter().map(|p| p.len()).sum::<usize>();
            (std::cmp::Reverse(parts[0].len()), std::cmp::Reverse(fixed))
        });
        Catalog { strings, templates }
    })
}

fn index(tag: &str) -> usize {
    index_of(tag).unwrap_or(0)
}

fn index_of(tag: &str) -> Option<usize> {
    let code = tag.trim().split(['-', '_']).next().unwrap_or_default();
    LANGS
        .iter()
        .position(|(id, _)| code.eq_ignore_ascii_case(id))
}

pub fn init() {
    if let Ok(tag) = std::env::var("COMETA_LANG") {
        LANGUAGE.store(index(&tag), Ordering::Relaxed);
        return;
    }
    if let Ok(tag) = std::fs::read_to_string(cometa_core::cred::config_dir().join("language")) {
        LANGUAGE.store(index(&tag), Ordering::Relaxed);
        return;
    }
    // Primer arranque: idioma del sistema. Un locale que no hablamos cae a inglés,
    // no a español, que es justo lo que dejaba sin entender la app a quien no lo habla.
    let chosen = index_of(&system_locale()).unwrap_or(1);
    LANGUAGE.store(chosen, Ordering::Relaxed);
}

/// Locale del sistema en el primer arranque. Sin esto, un tester sin español veía
/// la app entera en español: `init` caía siempre al índice 0 (Castellano).
fn system_locale() -> String {
    #[cfg(windows)]
    {
        return windows_locale().unwrap_or_default();
    }
    #[cfg(target_os = "macos")]
    {
        // `LANG` viene del shell (a menudo `C.UTF-8`), no del idioma de Ajustes.
        if let Some(tag) = macos_locale() {
            return tag;
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(tag) = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")) {
            return tag;
        }
    }
    String::new()
}

/// Primer idioma de Ajustes en macOS: `AppleLanguages` es una lista `("es-ES", "en-US")`.
#[cfg(target_os = "macos")]
fn macos_locale() -> Option<String> {
    let read = |key: &str| {
        let out = std::process::Command::new("defaults")
            .args(["read", "-g", key])
            .output()
            .ok()?;
        parse_locale(&String::from_utf8_lossy(&out.stdout))
    };
    read("AppleLanguages").or_else(|| read("AppleLocale"))
}

/// `("es-ES", "en-US")` o `en_US` → el primer tag. Sin esto, el `("…")` rompía el índice.
fn parse_locale(text: &str) -> Option<String> {
    let first = text.trim_start_matches('(').split([',', ')']).next()?;
    let tag = first.trim().trim_matches('"').trim();
    (!tag.is_empty()).then(|| tag.to_string())
}

#[cfg(windows)]
fn windows_locale() -> Option<String> {
    // Idioma de la interfaz de Windows, en formato BCP-47 (`es-ES`).
    let mut buf = [0u16; 85];
    let len = unsafe {
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    (len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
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

// Los huecos conservan su orden. Números, unidades y rutas se mantienen
// intactos. Solo se reconocen plantillas completas de la tabla local.
fn substitute(text: &str, parts: &[&str], target: &str) -> Option<String> {
    let mut tail = text.strip_prefix(parts[0])?;
    let mut out = String::new();
    let mut labels = target.split('~');
    for (i, sep) in parts.iter().enumerate().skip(1) {
        out.push_str(labels.next()?);
        if i == parts.len() - 1 {
            out.push_str(tail.strip_suffix(sep)?);
        } else {
            let (field, rest) = tail.split_once(sep)?;
            out.push_str(field);
            tail = rest;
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
        if let Some(s) = substitute(source, parts, row[lang]) {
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

pub fn picker(ui: &mut egui::Ui) {
    let current = LANGUAGE.load(Ordering::Relaxed);
    let mut chosen = current;
    egui::ComboBox::from_id_salt("interface_language")
        .selected_text(LANGS[current].1)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = crate::theme::TOUCH_MIN;
            for (i, (_, name)) in LANGS.iter().enumerate() {
                ui.selectable_value(&mut chosen, i, *name);
            }
        })
        .response
        .on_hover_text(t("Idioma"));
    if chosen != current {
        LANGUAGE.store(chosen, Ordering::Relaxed);
        if let Err(e) = std::fs::write(
            cometa_core::cred::config_dir().join("language"),
            LANGS[chosen].0,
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
        assert_eq!(index("zh-CN"), 6);
        assert_eq!(index("ca_ES"), 5);
        assert_eq!(index("unknown"), 0);
        // Primer arranque: el locale del sistema decide; lo que no hablamos es inglés.
        assert_eq!(index_of("en_US"), Some(1));
        assert_eq!(index_of("fr-FR"), Some(2));
        assert_eq!(index_of("de_DE.UTF-8"), Some(3));
        assert_eq!(index_of("C.UTF-8"), None);
        assert_eq!(index_of("ja_JP"), None);
        // Salida real de `defaults read -g AppleLanguages` / `AppleLocale`.
        assert_eq!(
            parse_locale("(\n    \"es-ES\",\n    \"en-US\"\n)").as_deref(),
            Some("es-ES")
        );
        assert_eq!(parse_locale("en_GB\n").as_deref(), Some("en_GB"));
        assert_eq!(parse_locale(""), None);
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
