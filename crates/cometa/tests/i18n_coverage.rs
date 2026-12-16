//! Guardia de traducciones y glifos chinos (anexo B · D1 y D4).
//!
//! La fuente china es un subconjunto generado por scripts/subset-zh.py (`NotoSansSC-UI.ttf`):
//! cualquier hanzi nuevo fuera de ese subconjunto saldría como tofu en pantalla.
//! Además, los textos nuevos de la demo (Pausa, Inicio y controles) deben vivir
//! en `ui.tsv` en los 7 idiomas y con las cadenas inglesas alineadas.

use ab_glyph::{Font, FontRef};
use std::collections::HashMap;

const UI: &str = concat!(
    include_str!("../assets/i18n/ui.tsv"),
    include_str!("../assets/i18n/deck.tsv"),
    include_str!("../assets/i18n/menu.tsv"),
    include_str!("../assets/i18n/studio.tsv"),
    include_str!("../assets/i18n/maps.tsv"),
    include_str!("../assets/i18n/guide.tsv"),
    include_str!("../assets/i18n/guide_replay.tsv"),
    include_str!("../assets/i18n/control.tsv"),
);
const ZH_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-UI.ttf");

fn rows() -> HashMap<&'static str, Vec<&'static str>> {
    UI.lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&'static str> = line.split('\t').collect();
            (cols.len() == 7).then(|| (cols[0], cols))
        })
        .collect()
}

fn is_cjk(c: char) -> bool {
    let cp = c as u32;
    (0x2E80..=0x9FFF).contains(&cp) || (0xF900..=0xFAFF).contains(&cp)
}

#[test]
fn zh_font_subset_covers_every_hanzi_in_ui_tsv() {
    let font = FontRef::try_from_slice(ZH_FONT).expect("NotoSansSC-UI.ttf válida");
    let mut missing = Vec::new();
    for (lineno, line) in UI.lines().enumerate().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 7, "línea {}: faltan columnas", lineno + 1);
        for ch in cols[6].chars().filter(|c| is_cjk(*c)) {
            if font.glyph_id(ch).0 == 0 {
                missing.push(format!(
                    "L{}: '{ch}' (U+{:04X}) en {:?}",
                    lineno + 1,
                    ch as u32,
                    cols[0]
                ));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "glifos chinos fuera de NotoSansSC-UI.ttf (saldrían como tofu): {missing:?}"
    );
}

#[test]
fn demo_ui_strings_exist_in_all_seven_languages_with_aligned_english() {
    let map = rows();
    let expected = [
        ("Volar en simulador", "Fly in simulator"),
        ("Ver ejemplos de visión", "View vision examples"),
        ("Continuar", "Continue"),
        ("Reiniciar", "Restart"),
        ("En tierra", "On ground"),
        ("Ejemplos en simulador", "Simulator examples"),
        ("Salir de la demo", "Exit demo"),
        ("Salir de la demo · F9", "Exit demo · F9"),
        ("ATERRIZAR", "LAND"),
        ("Pausa", "Pause"),
        ("EN PAUSA", "PAUSED"),
        ("Seguir", "Resume"),
        ("Bosque", "Forest"),
        ("Fauna", "Wildlife"),
        ("Incendio", "Wildfire"),
        ("SIMULADOR", "SIMULATOR"),
        ("Práctica", "Practice"),
        ("Perfil del simulador", "Simulator profile"),
        ("Asistido", "Assisted"),
        (
            "Meteor75 Pro P1 / HD · Angle",
            "Meteor75 Pro P1 / HD · Angle",
        ),
        ("Meteor75 Pro P1 / HD · Acro", "Meteor75 Pro P1 / HD · Acro"),
        ("Calidad GPU", "GPU quality"),
        ("Cámara whoop", "Whoop camera"),
        ("Inclinación de cámara", "Camera tilt"),
        ("Campo de visión (FOV)", "Field of view (FOV)"),
        ("Volver al claro", "Return to clearing"),
    ];
    for (es, en) in expected {
        let cols = map
            .get(es)
            .unwrap_or_else(|| panic!("falta {es:?} en crates/cometa/assets/i18n/ui.tsv"));
        assert_eq!(cols[1], en, "EN de {es:?}");
        for (idx, cell) in cols.iter().enumerate() {
            assert!(!cell.trim().is_empty(), "columna {idx} vacía para {es:?}");
        }
        // Chino debe contener al menos un glifo CJK, no quedarse en español/inglés.
        assert!(
            cols[6].chars().any(is_cjk),
            "traducción zh sin hanzi para {es:?}: {:?}",
            cols[6]
        );
    }
}

fn matches_template(tpl: &str, s: &str) -> bool {
    let parts: Vec<&str> = tpl.split('~').collect();
    if parts.len() < 2 {
        return tpl == s;
    }
    let Some(mut rest) = s.strip_prefix(parts[0]) else {
        return false;
    };
    let last = *parts.last().unwrap_or(&"");
    let Some(stripped) = rest.strip_suffix(last) else {
        return false;
    };
    rest = stripped;
    for mid in &parts[1..parts.len() - 1] {
        let Some(pos) = rest.find(mid) else {
            return false;
        };
        rest = &rest[pos + mid.len()..];
    }
    true
}

#[test]
fn every_literal_t_call_in_cometa_src_exists_in_ui_tsv() {
    let map = rows();
    let templates: Vec<&str> = map.keys().copied().filter(|k| k.contains('~')).collect();
    let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut missing = Vec::new();
    let mut stack = vec![src_dir];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let prod = text.split("#[cfg(test)]").next().unwrap_or(&text);
            let bytes = prod.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                // Busca llamadas literales `t("...")` o `i18n::t("...")`.
                let is_t_call = (bytes[i] == b't'
                    && bytes.get(i + 1) == Some(&b'(')
                    && bytes.get(i + 2) == Some(&b'"'))
                    && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'));
                if !is_t_call {
                    i += 1;
                    continue;
                }
                let start = i + 3;
                let mut j = start;
                while j < bytes.len() && bytes[j] != b'"' {
                    if bytes[j] == b'\\' {
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                if j < bytes.len() {
                    let lit = &prod[start..j];
                    if !lit.contains('\\')
                        && !map.contains_key(lit)
                        && !templates.iter().any(|tpl| matches_template(tpl, lit))
                    {
                        let line = prod[..i].bytes().filter(|&b| b == b'\n').count() + 1;
                        missing.push(format!(
                            "{}:{line}: {lit:?}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                    i = j + 1;
                } else {
                    break;
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "cadenas pasadas a t(\"...\") sin fila en ui.tsv:\n{}",
        missing.join("\n")
    );
}
