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
    let code = tag.trim().split(['-', '_']).next().unwrap_or_default();
    LANGS
        .iter()
        .position(|(id, _)| code.eq_ignore_ascii_case(id))
        .unwrap_or(0)
}

pub fn init() {
    let tag = std::env::var("COMETA_LANG")
        .or_else(|_| std::fs::read_to_string(cometa_core::cred::config_dir().join("language")))
        .unwrap_or_default();
    LANGUAGE.store(index(&tag), Ordering::Relaxed);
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
