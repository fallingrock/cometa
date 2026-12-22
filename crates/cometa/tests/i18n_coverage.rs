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
    include_str!("../assets/i18n/web.tsv"),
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
                // Busca llamadas literales `t("...")` y `fill("...")`.
                let open = [&b"t(\""[..], b"fill(\""]
                    .into_iter()
                    .find(|open| bytes[i..].starts_with(open))
                    .filter(|_| {
                        i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
                    });
                let Some(open) = open else {
                    i += 1;
                    continue;
                };
                let start = i + open.len();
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

fn call_span(src: &str, from: usize) -> &str {
    let bytes = src.as_bytes();
    let mut i = from;
    let mut depth = 1usize;
    let mut in_str = false;
    let mut escape = false;
    while i < bytes.len() && depth > 0 {
        let c = bytes[i] as char;
        if in_str {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
        } else if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
        }
        i += 1;
    }
    &src[from..i]
}

fn string_literals(src: &str) -> Vec<String> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        i += 1;
        let start = i;
        let mut escaped = false;
        while i < bytes.len() {
            let c = bytes[i] as char;
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                break;
            }
            i += 1;
        }
        if i < bytes.len() {
            out.push(src[start..i].to_string());
            i += 1;
        }
    }
    out
}

fn format_template(lit: &str) -> String {
    let mut out = String::new();
    let mut chars = lit.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            if chars.peek() == Some(&'{') {
                chars.next();
                out.push('{');
                continue;
            }
            let mut depth = 1;
            for next in chars.by_ref() {
                if next == '{' {
                    depth += 1;
                } else if next == '}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            out.push('~');
        } else if c == '}' && chars.peek() == Some(&'}') {
            chars.next();
            out.push('}');
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn toast_literals_and_templates_exist_in_ui_tsv() {
    let map = rows();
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
            for (at, _) in prod.match_indices(".toast(") {
                let span = call_span(prod, at + ".toast(".len());
                let line = prod[..at].bytes().filter(|&b| b == b'\n').count() + 1;
                for lit in string_literals(span) {
                    if lit.is_empty()
                        || lit.len() <= 2
                        || lit.contains('\\')
                        || lit.starts_with('[')
                        || lit.starts_with(" · ")
                        || lit.starts_with(", ")
                        || lit.starts_with(" (")
                    {
                        continue;
                    }
                    if map.contains_key(lit.as_str()) {
                        continue;
                    }
                    let tpl = format_template(&lit);
                    if !tpl.contains('~') || !map.contains_key(tpl.as_str()) {
                        missing.push(format!(
                            "{}:{line}: {:?} (template {:?})",
                            path.file_name().unwrap_or_default().to_string_lossy(),
                            lit,
                            tpl
                        ));
                    }
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "toasts sin fila en ui.tsv:\n{}",
        missing.join("\n")
    );
}

fn parse_quoted(src: &str, start: usize) -> Option<(String, usize)> {
    let quote = src[start..].chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for (offset, c) in src[start + quote.len_utf8()..].char_indices() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return Some((out, start + quote.len_utf8() + offset + c.len_utf8()));
        } else {
            out.push(c);
        }
    }
    None
}

fn plural_keys(src: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = src;
    let mut base = 0usize;
    while let Some(hit) = rest.find("plural(") {
        let abs = base + hit;
        if abs > 0
            && src[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        {
            base = abs + 7;
            rest = &src[base..];
            continue;
        }
        let mut i = abs + 7;
        let mut depth = 0usize;
        let mut quote: Option<char> = None;
        let mut esc = false;
        let mut commas = Vec::new();
        while i < src.len() {
            let c = src[i..].chars().next().unwrap();
            if let Some(q) = quote {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == q {
                    quote = None;
                }
            } else if c == '\'' || c == '"' {
                quote = Some(c);
            } else if matches!(c, '(' | '[' | '{') {
                depth += 1;
            } else if matches!(c, ')' | ']' | '}') {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if c == ',' && depth == 0 {
                commas.push(i + c.len_utf8());
            }
            i += c.len_utf8();
        }
        let mut spans = Vec::new();
        let mut from = abs + 7;
        for comma in &commas {
            spans.push((from, *comma - 1));
            from = *comma;
        }
        spans.push((from, i));
        for (a, b) in spans.into_iter().skip(1).take(2) {
            let raw = src[a..b].trim();
            if raw.starts_with('\'') || raw.starts_with('"') {
                if let Some((key, _)) = parse_quoted(raw, 0) {
                    keys.push(key);
                }
            }
        }
        base = i;
        rest = &src[base..];
    }
    keys
}

fn panel_en_keys(src: &str) -> std::collections::HashSet<String> {
    let mut keys = std::collections::HashSet::new();
    let Some(at) = src.find("const EN = {") else {
        return keys;
    };
    let body = &src[at + "const EN = {".len()..];
    for line in body.lines() {
        let line = line.trim();
        if line == "};" {
            break;
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let Some((key, _)) = parse_quoted(line, 0) else {
            continue;
        };
        keys.insert(key);
    }
    keys
}

fn scan_panel_js(src: &str, file: &str, problems: &mut Vec<String>) {
    let mut rest = src;
    let mut offset = 0usize;
    while let Some(hit) = rest.find("L(") {
        let abs = offset + hit;
        if abs > 0
            && src[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        {
            offset = abs + 2;
            rest = &src[offset..];
            continue;
        }
        let mut i = abs + 2;
        while src[i..].starts_with(' ') {
            i += 1;
        }
        let quote = src.as_bytes().get(i).copied().unwrap_or(0);
        if quote == b'\'' || quote == b'"' {
            match parse_quoted(src, i) {
                Some((key, _)) => {
                    if key.contains("${") {
                        let line = src[..abs].bytes().filter(|&b| b == b'\n').count() + 1;
                        problems.push(format!("{file}:{line}: template key {key:?}"));
                    }
                }
                None => {
                    let line = src[..abs].bytes().filter(|&b| b == b'\n').count() + 1;
                    problems.push(format!("{file}:{line}: unclosed string in L()"));
                }
            }
        }
        offset = abs + 2;
        rest = &src[offset..];
    }
}

#[test]
fn web_panel_english_catalogue_covers_every_string() {
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/web");
    let i18n = std::fs::read_to_string(web.join("i18n.js")).expect("i18n.js");
    let keys = panel_en_keys(&i18n);
    assert!(keys.len() > 400, "EN dictionary too small: {}", keys.len());

    let mut used = std::collections::HashSet::new();
    let mut problems = Vec::new();
    for file in [
        "crates/cometa/assets/web/app.js",
        "cloud/app/static/device.js",
    ] {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let path = if file.starts_with("crates/") {
            web.join("app.js")
        } else {
            root.join(file)
        };
        let src = std::fs::read_to_string(&path).expect("js file");
        let mut rest = src.as_str();
        let mut base = 0usize;
        let mut scan_problems = Vec::new();
        scan_panel_js(&src, file, &mut scan_problems);
        while let Some(hit) = rest.find("L(") {
            let abs = base + hit;
            if abs > 0
                && src[..abs]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
            {
                base = abs + 2;
                rest = &src[base..];
                continue;
            }
            let mut i = abs + 2;
            while src[i..].starts_with(' ') {
                i += 1;
            }
            if let Some((key, end)) = parse_quoted(&src, i) {
                used.insert(key);
                base = end;
                rest = &src[base..];
            } else {
                base = abs + 2;
                rest = &src[base..];
            }
        }
        for key in plural_keys(&src) {
            used.insert(key);
        }
        problems.extend(scan_problems);
    }
    for key in &used {
        if !keys.contains(key) {
            problems.push(format!("missing EN key: {key}"));
        }
    }
    assert!(
        problems.is_empty(),
        "panel i18n coverage problems:\n{}",
        problems.join("\n")
    );
}

#[test]
fn web_panel_video_errors_name_the_codec_cause() {
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/web");
    let js = std::fs::read_to_string(web.join("app.js")).expect("app.js");
    // Chrome cannot open old MPEG-4 Part 2 files: MediaError 4 must not read as a generic failure.
    assert!(js.contains("function videoFailText(v)") && js.contains("v.error.code === 4"));
    assert_eq!(
        js.matches("L('No se pudo cargar el vídeo.')").count(),
        1,
        "video error handlers must go through videoFailText"
    );
}
