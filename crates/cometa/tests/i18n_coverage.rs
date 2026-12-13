//! Guardia de traducciones y glifos chinos (anexo B · D1 y D4).
//!
//! La fuente china es un subconjunto de 1010 glifos (`NotoSansSC-UI.ttf`):
//! cualquier hanzi nuevo fuera de ese subconjunto saldría como tofu en pantalla.
//! Además, los textos nuevos de la demo (Pausa, Inicio y controles) deben vivir
//! en `ui.tsv` en los 7 idiomas y con las cadenas inglesas alineadas.

use ab_glyph::{Font, FontRef};
use std::collections::HashMap;

const UI: &str = include_str!("../assets/i18n/ui.tsv");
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
        ("Ejemplos de visión", "Vision examples"),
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
