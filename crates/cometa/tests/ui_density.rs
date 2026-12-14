//! Densidad de la interfaz: las filas que solo llevan texto no deben heredar la
//! altura táctil de 44 px. En REGISTRO eso dejaba ~8 líneas visibles donde caben
//! ~20, y es justo la pantalla que se mira cuando algo falla.
//!
//! Se comprueba sobre el código fuente porque egui no permite leer la altura
//! resuelta de un `horizontal_wrapped` sin montar una ventana real.

/// Todo `.rs` de la UI: cada `horizontal_wrapped` del programa (o que se añada
/// mañana) debe declarar su altura.
fn sources() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(".rs").then_some(name)
        })
        .collect();
    names.sort();
    for name in names {
        if name == "theme.rs" {
            continue;
        }
        if let Ok(src) = std::fs::read_to_string(std::path::Path::new(dir).join(&name)) {
            out.push((name, src));
        }
    }
    out
}

/// Devuelve las líneas de `src` que abren un `horizontal_wrapped` sin fijar
/// `interact_size.y` ni antes del bloque ni como primera sentencia dentro.
fn wrapped_rows_without_compact_height(src: &str) -> Vec<usize> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !line.contains("horizontal_wrapped(") {
            continue;
        }
        let before = lines[i.saturating_sub(8)..i]
            .iter()
            .any(|l| l.contains("interact_size.y") || l.contains("widgets::dense"));
        let inside = lines[i..(i + 4).min(lines.len())]
            .iter()
            .any(|l| l.contains("interact_size.y") || l.contains("widgets::dense"));
        if !before && !inside {
            out.push(i + 1);
        }
    }
    out
}

#[test]
fn every_wrapped_row_declares_its_height() {
    let mut offenders = Vec::new();
    for (name, src) in sources() {
        for line in wrapped_rows_without_compact_height(&src) {
            offenders.push(format!("{name}:{line}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "estas filas heredan 44 px de altura táctil y desperdician media pantalla; \
         fija `ui.spacing_mut().interact_size.y` o usa widgets::dense: {offenders:?}"
    );
}

#[test]
fn detector_catches_a_tall_row() {
    // El detector debe fallar de verdad, no pasar por vacío.
    let src = "ui.horizontal_wrapped(|ui| {\n    ui.label(x);\n});";
    assert_eq!(wrapped_rows_without_compact_height(src), vec![1]);
    let ok = "ui.horizontal_wrapped(|ui| {\n    ui.spacing_mut().interact_size.y = 18.0;\n});";
    assert!(wrapped_rows_without_compact_height(ok).is_empty());
    let dense = "widgets::dense(ui, |ui| {\n    ui.horizontal_wrapped(|ui| {\n        ui.label(x);\n    });\n});";
    assert!(wrapped_rows_without_compact_height(dense).is_empty());
}
