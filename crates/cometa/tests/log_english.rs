//! Logs are technical and in English. Scan source log calls for Spanish text
//! so the policy cannot drift back silently.

use std::path::{Path, PathBuf};

const SPANISH_CHARS: [char; 14] = [
    'á', 'é', 'í', 'ó', 'ú', 'ü', 'ñ', 'Á', 'É', 'Í', 'Ó', 'Ú', 'Ü', 'Ñ',
];

const SPANISH_WORDS: [&str; 40] = [
    "vuelo",
    "mando",
    "aterriz",
    "despeg",
    "batería",
    "bateria",
    "sesión",
    "sesion",
    "enlace",
    "respuesta",
    "no se pudo",
    "aviso",
    "desconectad",
    "rechazad",
    "bloquead",
    "perdido",
    "silencio",
    "señal",
    "seguridad",
    "etapa",
    "captura",
    "grabación",
    "grabacion",
    "conexión",
    "conexion",
    "ajustes",
    "resumen",
    "informe de vuelo",
    "desconocido",
    "conectar",
    "fotograma",
    "telemetría",
    "telemetria",
    "errores",
    "falló",
    "fallo",
    "descenso",
    "reintento",
    "cancelado",
    "archivo",
];

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Returns the balanced call expression starting at the end of the matched call token.
fn call_span(src: &str, from: usize) -> &str {
    let bytes = src.as_bytes();
    let mut i = from;
    let mut depth = 1usize;
    let mut in_str = false;
    let mut in_char = false;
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
        } else if in_char {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '\'' {
                in_char = false;
            }
        } else {
            match c {
                '"' => in_str = true,
                '\'' => {
                    // Lifetimes are not character literals.
                    let next = bytes.get(i + 1).copied().map(char::from);
                    let after = bytes.get(i + 2).copied().map(char::from);
                    if after == Some('\'') || next == Some('\\') {
                        in_char = true;
                    }
                }
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
        }
        i += 1;
    }
    &src[from..i]
}

fn log_calls(src: &str) -> Vec<(usize, &str)> {
    const TOKENS: [&str; 10] = [
        ".info(",
        ".warn(",
        ".error(",
        ".debug(",
        "self.log(",
        "self.once(",
        "self.once_warn(",
        "log_info(",
        "log_warn(",
        "log_debug(",
    ];
    let mut found = Vec::new();
    for (at, _) in src.match_indices('.') {
        let tail = &src[at..];
        if let Some(token) = TOKENS.iter().find(|t| tail.starts_with(**t)) {
            let span = call_span(src, at + token.len());
            found.push((at, span));
        }
    }
    for token in ["log_info(", "log_warn(", "log_debug("] {
        for (at, _) in src.match_indices(token) {
            if at > 0 && src.as_bytes()[at - 1] == b'.' {
                continue;
            }
            let span = call_span(src, at + token.len());
            found.push((at, span));
        }
    }
    found
}

#[test]
fn log_calls_are_english() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files_to_scan = Vec::new();
    files(&root.join("crates/core/src"), &mut files_to_scan);
    files(&root.join("crates/cometa/src"), &mut files_to_scan);
    let mut bad = Vec::new();
    for path in files_to_scan {
        let src = std::fs::read_to_string(&path).unwrap_or_default();
        for (at, span) in log_calls(&src) {
            // Skip definitions and unrelated `.info()` calls that are not logging.
            let line = src[..at].lines().count();
            let before = &src[src[..at].rfind('\n').map_or(0, |n| n + 1)..at];
            if before.contains("fn ")
                || before.trim_end().ends_with("attempt")
                || span.contains("WidgetInfo")
                || span.contains("hover")
            {
                continue;
            }
            let lower = span.to_lowercase();
            if span.chars().any(|c| SPANISH_CHARS.contains(&c)) {
                bad.push(format!(
                    "{}:{line}: non-English characters in log call: {}",
                    path.display(),
                    span.replace('\n', " ")
                ));
            } else if SPANISH_WORDS.iter().any(|w| lower.contains(w)) {
                bad.push(format!(
                    "{}:{line}: Spanish word in log call: {}",
                    path.display(),
                    span.replace('\n', " ")
                ));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "log calls must be English:\n{}",
        bad.join("\n")
    );
}
