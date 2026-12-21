//! Guardias de estabilidad sobre el CÓDIGO FUENTE, no sobre el comportamiento:
//! un pánico producido en la app no se ve en un test unitario, pero sí en el
//! fuente que lo provoca.
//!
//! 1. Un `Mutex` envenenado por un pánico no puede tumbar el proceso entero:
//!    en producción se usa `sync::lock`, nunca `.lock().unwrap()`.
//! 2. Un hilo que no arranca (falta de recursos, nombre inválido) no puede
//!    abortar: `.spawn(...)` se maneja, no se hace `.expect(...)`.
//! 3. Los botones de egui viven en `widgets.rs`, donde están los tokens; los
//!    `ui.button(`/`ui.small_button(`/`egui::Button::` sueltos son los que se
//!    saltaron la densidad y el tema.

use std::path::{Path, PathBuf};

const CORE_SRC: &str = "crates/core/src";
const COMETA_SRC: &str = "crates/cometa/src";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("raíz del workspace")
}

// Cargo's automatic test discovery is disabled to link each suite only once.
#[test]
fn every_integration_test_file_is_registered() {
    for package in ["cometa", "core"] {
        let dir = root().join("crates").join(package).join("tests");
        let suite = std::fs::read_to_string(dir.join("main.rs")).unwrap();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "rs") && path != dir.join("main.rs") {
                let module = path.file_stem().unwrap().to_str().unwrap();
                let declaration = format!("mod {module};");
                assert!(
                    suite.lines().any(|line| line.trim() == declaration),
                    "Add `{declaration}` to {}/main.rs",
                    dir.display()
                );
            }
        }
    }
}

/// Todos los `.rs` de `dir`, recursivo y en orden estable.
fn sources(dir: &Path) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    files.sort();
    files
        .into_iter()
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok()?;
            Some((p, text))
        })
        .collect()
}

/// Solo el código de producción: por encima de `#[cfg(test)]` y sin líneas de
/// comentario `//`. Devuelve `(línea 1-based, texto)`.
fn production_lines(src: &str) -> Vec<(usize, &str)> {
    src.lines()
        .enumerate()
        .take_while(|(_, line)| !line.trim_start().starts_with("#[cfg(test)]"))
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .map(|(i, line)| (i + 1, line))
        .collect()
}

fn rel(path: &Path) -> String {
    path.strip_prefix(root())
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn offenders(files: &[(PathBuf, String)], find: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for (path, src) in files {
        for (line, text) in production_lines(src) {
            if find(text) {
                out.push(format!("{}:{}: {}", rel(path), line, text.trim()));
            }
        }
    }
    out
}

/// Detecta `.lock().unwrap()` y `.lock().expect(` incluso repartidos en varias líneas.
fn mutex_lock_unwrap_multiline(lines: &[(usize, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, (line, text)) in lines.iter().enumerate() {
        let code = text.split("//").next().unwrap_or("");
        if !code.contains(".lock()") {
            continue;
        }
        // Junta esta línea y las 2 siguientes (compactando espacios) para cazar
        // `.lock()\n    .unwrap()`.
        let mut joined = code.trim().to_string();
        for (_, next) in lines.iter().skip(i + 1).take(2) {
            joined.push_str(next.split("//").next().unwrap_or("").trim());
        }
        if joined.contains(".lock().unwrap()") || joined.contains(".lock().expect(") {
            out.push(format!("línea {line}: {}", text.trim()));
        }
    }
    out
}

fn spawn_expect(lines: &[(usize, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, (line, text)) in lines.iter().enumerate() {
        let code = text.split("//").next().unwrap_or("");
        if !code.contains(".spawn(") {
            continue;
        }
        // Sigue el balance de llaves/paréntesis del `.spawn(...)` para detectar
        // cualquier `.expect(` / `.unwrap()` encadenado aunque el closure sea largo.
        let mut depth: i32 = 0;
        let mut started = false;
        let mut closed_at = None;
        for (j, (_, l)) in lines.iter().enumerate().skip(i) {
            let c = l.split("//").next().unwrap_or("");
            let slice = if j == i {
                c.split_once(".spawn(").map(|(_, rest)| rest).unwrap_or(c)
            } else {
                c
            };
            if j == i {
                depth = 1;
                started = true;
            }
            for ch in slice.chars() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if started && depth == 0 {
                            closed_at = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if closed_at.is_some() {
                break;
            }
        }
        if let Some(end_idx) = closed_at {
            let tail: String = lines
                .iter()
                .skip(end_idx)
                .take(3)
                .map(|(_, l)| l.split("//").next().unwrap_or("").trim())
                .collect();
            if tail.contains(").expect(") || tail.contains(").unwrap()") {
                out.push(format!(
                    "spawn en la línea {line} seguido de .expect(/.unwrap("
                ));
            }
        }
    }
    out
}

fn raw_button(line: &str) -> bool {
    ["ui.button(", "ui.small_button(", "egui::Button::"]
        .iter()
        .any(|needle| line.contains(needle))
}

/// `crates/cometa/src/**/*.rs` salvo `widgets.rs`: ahí viven los botones.
fn ui_sources() -> Vec<(PathBuf, String)> {
    sources(&root().join(COMETA_SRC))
        .into_iter()
        .filter(|(p, _)| p.file_name().is_some_and(|n| n != "widgets.rs"))
        .collect()
}

#[test]
fn no_production_mutex_lock_unwrap() {
    let mut files = sources(&root().join(CORE_SRC));
    files.extend(sources(&root().join(COMETA_SRC)));
    let mut bad = Vec::new();
    for (path, src) in &files {
        for hit in mutex_lock_unwrap_multiline(&production_lines(src)) {
            bad.push(format!("{}: {hit}", rel(path)));
        }
    }
    assert!(
        bad.is_empty(),
        "usa crate::sync::lock / cometa_core::sync::lock (recupera el candado \
         envenenado en vez de abortar); .lock().unwrap() en producción:\n{}",
        bad.join("\n")
    );
}

#[test]
fn no_production_spawn_expect() {
    let mut files = sources(&root().join(CORE_SRC));
    files.extend(sources(&root().join(COMETA_SRC)));
    let mut bad = Vec::new();
    for (path, src) in &files {
        for hit in spawn_expect(&production_lines(src)) {
            bad.push(format!("{}: {hit}", rel(path)));
        }
    }
    assert!(
        bad.is_empty(),
        "un hilo que no arranca no puede abortar la app: maneja el Err de \
         .spawn(...) (Stage::Error / banner) en vez de .expect(...):\n{}",
        bad.join("\n")
    );
}

#[test]
fn no_raw_egui_buttons_outside_widgets() {
    let bad = offenders(&ui_sources(), raw_button);
    assert!(
        bad.is_empty(),
        "los botones pasan por widgets.rs (tokens de tema y densidad); \
         ui.button/ui.small_button/egui::Button:: sueltos en:\n{}",
        bad.join("\n")
    );
}

// ---------------------------------------------------------------------------
// Contrapruebas: cada detector debe cazar una violación de verdad.
// ---------------------------------------------------------------------------

#[test]
fn detector_catches_lock_unwrap() {
    assert_eq!(
        mutex_lock_unwrap_multiline(&[(1, "let g = self.m.lock().unwrap();")]).len(),
        1
    );
    assert_eq!(
        mutex_lock_unwrap_multiline(&[(1, "self.m"), (2, "    .lock()"), (3, "    .unwrap();")])
            .len(),
        1
    );
    assert!(mutex_lock_unwrap_multiline(&[(1, "let g = sync::lock(&self.m);")]).is_empty());
    let src = "fn ok() {}\n#[cfg(test)]\nfn t() { m.lock().unwrap(); }";
    assert!(mutex_lock_unwrap_multiline(&production_lines(src)).is_empty());
}

#[test]
fn detector_catches_spawn_expect() {
    let hit = vec![
        (1, "self.h = std::thread::Builder::new()"),
        (2, "    .spawn(move || run())"),
        (3, "    .expect(\"hilo\");"),
    ];
    assert_eq!(spawn_expect(&hit).len(), 1);
    let ok = vec![
        (1, "self.h = std::thread::Builder::new()"),
        (2, "    .spawn(move || run());"),
        (10, "x.expect(\"otra cosa, lejos\");"),
    ];
    assert!(spawn_expect(&ok).is_empty());
    // Un `.expect` a más de 5 líneas del spawn no cuenta.
    let far = vec![(1, ".spawn(run)"), (7, "y.expect(\"lejos\");")];
    assert!(spawn_expect(&far).is_empty());
}

#[test]
fn detector_catches_raw_egui_button() {
    assert!(raw_button("if ui.button(t(\"OK\")).clicked() {"));
    assert!(raw_button("ui.small_button(\"x\")"));
    assert!(raw_button("let b = egui::Button::new(t(\"x\"));"));
    assert!(!raw_button("if widgets::button(ui, t(\"OK\")).clicked() {"));
    let src = "fn ui(ui: &mut Ui) { ui.button(\"x\"); }\n#[cfg(test)]\nmod t { ui.button(\"y\"); }";
    assert_eq!(
        offenders(&[("f.rs".into(), src.to_string())], raw_button).len(),
        1
    );
}
