//! Guardia del sistema de diseño: la escala tipográfica es cerrada y vive en
//! `theme.rs`. Un tamaño de fuente suelto en una pantalla es un bug de diseño
//! (se vieron 22 tamaños ad-hoc distintos), así que este test lo caza en vez de
//! confiar en que nadie lo repita.

use std::path::Path;

/// Incluye automáticamente las pantallas nuevas y sus submódulos. Solo se
/// excluyen el tema que define los tokens y las herramientas de consola.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut dirs = vec![root.clone()];
    let mut out = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let path = entry.path();
            let relative = path.strip_prefix(&root).unwrap();
            if matches!(
                relative.to_str(),
                Some("theme.rs" | "cli.rs" | "forest_cli.rs" | "bin")
            ) {
                continue;
            }
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
                let src = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("Error al leer {}: {e}", path.display()));
                out.push((relative.to_string_lossy().replace('\\', "/"), src));
            }
        }
    }
    out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn design_checks_reach_nested_screens() {
    let sources = sources();
    let scanned = |name| sources.iter().any(|(path, _)| path == name);
    assert!(scanned("map_studio.rs"));
    assert!(scanned("app/update_prompt.rs"));
    assert!(scanned("player.rs"));
    assert!(scanned("player/inspector.rs"));
    assert!(!scanned("theme.rs"));
}

/// Busca `proportional(12.0)`, `mono(9.0)`, `head(18.0)`, `medium(11.5)`…
fn font_literals(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for fn_name in ["proportional", "mono", "head", "medium", "mono_bold"] {
        for (idx, _) in src.match_indices(fn_name) {
            let rest = &src[idx + fn_name.len()..];
            let Some(rest) = rest.strip_prefix('(') else {
                continue;
            };
            let num: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !num.is_empty() && num.chars().any(|c| c == '.') {
                out.push(format!("{fn_name}({num})"));
            }
        }
    }
    out
}

/// Botones crudos de egui fuera de `widgets.rs`: toda la app toca con las
/// primitivas de la casa (`touch`, `pill_button`, `selectable_row`…), o el
/// estado de hover/foco/disabled deja de comportarse igual en cada pantalla.
fn raw_buttons(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for needle in ["ui.button(", "ui.small_button(", "egui::Button::"] {
        for (idx, _) in src.match_indices(needle) {
            let line = src[..idx].matches('\n').count() + 1;
            out.push(format!("{needle} línea {line}"));
        }
    }
    out
}

#[test]
fn no_magic_font_sizes_outside_theme() {
    let mut offenders = Vec::new();
    for (name, src) in sources() {
        for lit in font_literals(&src) {
            offenders.push(format!("{name}: {lit}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "usa los tokens de theme.rs (FONT_LABEL/FONT_SMALL/FONT_CAPTION/\
         FONT_MONO_DATA/FONT_BODY/FONT_SUB/FONT_TITLE/FONT_H1/FONT_KPI); tamaños sueltos: {offenders:?}"
    );
}

#[test]
fn detector_catches_a_literal() {
    // El detector debe fallar de verdad, no pasar por vacío.
    assert_eq!(
        font_literals("RichText::new(x).font(mono(9.0))"),
        vec!["mono(9.0)".to_string()]
    );
    assert!(font_literals("font(mono(FONT_SMALL))").is_empty());
}

/// Los radios de esquina también son tokens: `RADIUS_SM` (barras), `RADIUS`
/// (controles), `RADIUS_PANEL` (tarjetas y modales). Había 7 radios distintos
/// para 3 significados y dos modales con esquinas diferentes.
#[test]
fn no_magic_corner_radii() {
    let mut offenders = Vec::new();
    for (name, src) in sources() {
        for (idx, _) in src.match_indices("CornerRadius::same(") {
            let rest = &src[idx + "CornerRadius::same(".len()..];
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                let snippet: String = rest.chars().take(12).collect();
                offenders.push(format!("{name}: {snippet}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "usa RADIUS_SM/RADIUS/RADIUS_PANEL: {offenders:?}"
    );
}

/// Localiza literales `Color32::from_rgb(` en una fuente, con su línea.
fn color_literals(src: &str) -> Vec<usize> {
    src.match_indices("Color32::from_rgb(")
        .map(|(idx, _)| src[..idx].matches('\n').count() + 1)
        .collect()
}

/// El color también es un token. Los literales en el pintor se quedaron con la
/// paleta anterior al cambiar de tema: había 13 `from_rgb` en `widgets.rs` solo.
/// Un literal fuera de `theme.rs` es un color que el siguiente cambio de tema
/// no va a actualizar.
#[test]
fn no_magic_colors_outside_theme() {
    let mut offenders = Vec::new();
    for (name, src) in sources() {
        for line in color_literals(&src) {
            offenders.push(format!("{name}:{line}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "define el color en theme.rs y úsalo como token; literales en: {offenders:?}"
    );
}

#[test]
fn color_detector_catches_a_literal() {
    // El detector debe fallar de verdad, no pasar por vacío.
    assert_eq!(color_literals("a\nb(Color32::from_rgb(1,2,3));"), vec![2]);
    assert!(color_literals("color(ACCENT)").is_empty());
}

/// Los botones crudos egui no pueden volver: quedan solo en `widgets.rs` donde
/// se envuelven (y ahí ni eso: `egui::Button::` no se usa ni en widgets.rs).
#[test]
fn no_raw_egui_buttons_outside_widgets() {
    let mut offenders = Vec::new();
    for (name, src) in sources() {
        if name == "widgets.rs" {
            continue;
        }
        for hit in raw_buttons(&src) {
            offenders.push(format!("{name}: {hit}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "usa widgets::touch/pill_button/selectable_row/image_tile; botones crudos: {offenders:?}"
    );
}

#[test]
fn button_detector_catches_a_raw_button() {
    assert_eq!(raw_buttons("let r = ui.button(\"x\");").len(), 1);
    assert_eq!(raw_buttons("let r = egui::Button::new(x);").len(), 1);
    assert!(raw_buttons("widgets::pill_button(ui, \"x\", Kind::Normal, true)").is_empty());
}
