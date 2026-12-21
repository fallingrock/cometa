//! Guardia de coherencia entre la app, `ui.tsv`, la documentación y la web (anexo B · E1-E8).
//!
//! Recorre `README*.md`, `docs/**/*.md`, `site/**/index.html` y `SECURITY.md` y falla si:
//! - Reaparecen referencias obsoletas a «0.6.0», «0.8.0 en desarrollo» / «0.8.0 field preview»
//!   o cualquier «0.8.0» fuera de notas históricas («Desde la 0.8.0» / «Since 0.8.0»).
//! - Reaparecen promesas desfasadas de la demo («Y despega» / «Take off with Y» o
//!   «imagen aérea generada con IA»).
//! - Los atajos F8 (Visor/Cabina · Viewer/Cockpit), F9 o la lista cerrada de Pausa
//!   se desalinean respecto al código de la app y `ui.tsv`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const APP_RS: &str = include_str!("../src/app.rs");
const UI_TSV: &str = include_str!("../assets/i18n/ui.tsv");

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root")
}

fn collect_ext(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_ext(&p, ext, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

fn doc_files() -> Vec<PathBuf> {
    let root = repo_root();
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(&root) {
        let mut readmes: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("README") && n.ends_with(".md"))
            })
            .collect();
        readmes.sort();
        files.extend(readmes);
    }
    collect_ext(&root.join("docs"), "md", &mut files);
    // site/**/index.html
    let mut htmls = Vec::new();
    collect_ext(&root.join("site"), "html", &mut htmls);
    files.extend(
        htmls
            .into_iter()
            .filter(|p| p.file_name().and_then(|n| n.to_str()) == Some("index.html")),
    );
    let security = root.join("SECURITY.md");
    if security.is_file() {
        files.push(security);
    }
    assert!(
        files.len() >= 10,
        "se esperaban al menos 10 documentos en el repo, encontrados {}",
        files.len()
    );
    files
}

fn rel(p: &Path) -> String {
    let root = repo_root();
    p.strip_prefix(&root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn no_obsolete_version_references_outside_historical_notes() {
    let mut violations = Vec::new();
    for path in doc_files() {
        let content = fs::read_to_string(&path).expect("leer doc");
        let name = rel(&path);
        for (idx, line) in content.lines().enumerate() {
            let lower = line.to_lowercase();
            if line.contains("0.6.0") {
                violations.push(format!("{name}:{}: referencia a 0.6.0: {line}", idx + 1));
            }
            if lower.contains("0.8.0 en desarrollo") || lower.contains("0.8.0 field preview") {
                violations.push(format!(
                    "{name}:{}: referencia obsoleta a 0.8.0: {line}",
                    idx + 1
                ));
            } else if line.contains("0.8.0")
                && !lower.contains("desde la 0.8.0")
                && !lower.contains("since 0.8.0")
            {
                violations.push(format!(
                    "{name}:{}: mención a 0.8.0 sin contexto histórico: {line}",
                    idx + 1
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "referencias de versión obsoletas:\n{}",
        violations.join("\n")
    );
}

#[test]
fn no_obsolete_demo_takeoff_or_ai_aerial_claims() {
    let forbidden_exact = ["Y despega", "**Y** despega"];
    let forbidden_ci = [
        "take off with y",
        "take off with **y**",
        "imagen aérea generada con ia",
        "ai-generated aerial",
    ];
    let mut violations = Vec::new();
    for path in doc_files() {
        let content = fs::read_to_string(&path).expect("leer doc");
        let name = rel(&path);
        for (idx, line) in content.lines().enumerate() {
            for pat in forbidden_exact {
                if line.contains(pat) {
                    violations.push(format!(
                        "{name}:{}: frase obsoleta {pat:?}: {line}",
                        idx + 1
                    ));
                }
            }
            let lower = line.to_lowercase();
            for pat in forbidden_ci {
                if lower.contains(pat) {
                    violations.push(format!(
                        "{name}:{}: frase obsoleta {pat:?}: {line}",
                        idx + 1
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "promesas obsoletas de la demo encontradas:\n{}",
        violations.join("\n")
    );
}

#[test]
fn f8_f9_and_closed_pause_list_match_app_and_i18n() {
    let root = repo_root();
    let uso = fs::read_to_string(root.join("docs/uso.md")).expect("docs/uso.md");
    let use_en = fs::read_to_string(root.join("docs/en/use.md")).expect("docs/en/use.md");
    let field =
        fs::read_to_string(root.join("docs/field-preview.md")).expect("docs/field-preview.md");

    // F8: Visor / Cabina en ES, Viewer / Cockpit en EN (nunca «Pantalla completa», que es F11).
    let f8_es = uso
        .lines()
        .find(|l| l.trim_start().starts_with("| F8 |") || l.trim_start().starts_with("| **F8** |"))
        .expect("fila F8 en docs/uso.md");
    assert!(
        f8_es.contains("Visor") && f8_es.contains("Cabina"),
        "docs/uso.md F8 debe hablar de Visor/Cabina: {f8_es}"
    );
    assert!(
        !f8_es.to_lowercase().contains("pantalla completa"),
        "docs/uso.md F8 no debe confundirse con Pantalla completa (F11): {f8_es}"
    );

    let f8_en = use_en
        .lines()
        .find(|l| l.trim_start().starts_with("| **F8** |") || l.trim_start().starts_with("| F8 |"))
        .expect("fila F8 en docs/en/use.md");
    assert!(
        f8_en.contains("Viewer") && f8_en.contains("Cockpit"),
        "docs/en/use.md F8 debe hablar de Viewer/Cockpit: {f8_en}"
    );
    assert!(
        !f8_en.to_lowercase().contains("full screen")
            && !f8_en.to_lowercase().contains("full-screen"),
        "docs/en/use.md F8 no debe confundirse con Full screen (F11): {f8_en}"
    );

    // F9: presente en las tres guías de referencia para entrar/salir de la demo.
    for (name, text) in [
        ("docs/uso.md", &uso),
        ("docs/en/use.md", &use_en),
        ("docs/field-preview.md", &field),
    ] {
        assert!(
            text.contains("F9") && text.to_lowercase().contains("demo"),
            "{name} debe documentar F9 para la demo"
        );
    }

    // Lista cerrada de Pausa en la app (`draw_demo_pause`), en `ui.tsv` y en `field-preview.md`.
    let pause_fn_start = APP_RS
        .find("fn draw_demo_pause")
        .expect("fn draw_demo_pause en app.rs");
    let pause_body = &APP_RS[pause_fn_start..pause_fn_start + 3500];

    let ui: HashMap<&str, &str> = UI_TSV
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut cols = line.split('\t');
            Some((cols.next()?, cols.next()?))
        })
        .collect();

    let closed_pause = [
        ("Continuar", "Continue"),
        ("Reiniciar", "Restart"),
        ("En tierra", "On ground"),
        ("Ejemplos en simulador", "Simulator examples"),
        ("Salir de la demo", "Exit demo"),
    ];
    for (es, en) in closed_pause {
        assert!(
            pause_body.contains(&format!("\"{es}\"")),
            "draw_demo_pause en app.rs debe incluir {es:?}"
        );
        assert_eq!(
            ui.get(es).copied(),
            Some(en),
            "ui.tsv debe mapear {es:?} -> {en:?}"
        );
        assert!(
            field.contains(&format!("**{es}**")),
            "docs/field-preview.md (ES) debe listar **{es}** en Pausa"
        );
        assert!(
            field.contains(&format!("**{en}**")),
            "docs/field-preview.md (EN) debe listar **{en}** en Pause"
        );
    }
}

fn workspace_version() -> String {
    let cargo = fs::read_to_string(repo_root().join("Cargo.toml")).expect("Cargo.toml");
    let mut in_package = false;
    for line in cargo.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
            continue;
        }
        if in_package {
            if let Some(rest) = line.strip_prefix("version = ") {
                return rest.trim_matches('"').to_string();
            }
        }
    }
    panic!("[workspace.package] version missing in Cargo.toml");
}

fn attr_values(html: &str, attr: &str) -> Vec<String> {
    let needle = format!("{attr}=\"");
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(&needle) {
        let after = &rest[at + needle.len()..];
        let Some(end) = after.find('"') else {
            break;
        };
        out.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    out.sort();
    out
}

fn release_versions(html: &str, marker: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(marker) {
        let after = &rest[at + marker.len()..];
        let version: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
            .collect();
        if !version.is_empty() {
            out.push(version);
        }
        rest = after;
    }
    out.sort();
    out.dedup();
    out
}

// A local preview must keep the previous stable download links on both
// pages. Publishing the preview URL would send users to a missing asset.
fn landing_version(workspace: &str, changelog: &str) -> String {
    use cometa_core::update::parse_version;
    if parse_version(workspace).is_some() {
        return workspace.to_owned();
    }
    let (base, _) = workspace.split_once('-').expect("invalid preview version");
    let mut versions = changelog
        .lines()
        .filter_map(|line| Some(line.strip_prefix("## [")?.split_once(']')?.0));
    assert_eq!(versions.next(), Some(workspace));
    let stable = versions
        .find(|s| parse_version(s).is_some())
        .expect("missing stable release");
    assert!(parse_version(stable).unwrap() < parse_version(base).unwrap());
    stable.to_owned()
}

#[test]
fn preview_downloads_stay_on_the_last_stable_release() {
    let log = "## [1.2.0-rc.2]\n## [1.2.0-rc.1]\n## [1.1.9]\n## [1.1.8]";
    assert_eq!(landing_version("1.2.0-rc.2", log), "1.1.9");
    assert_eq!(landing_version("1.2.0", log), "1.2.0");
    assert_eq!(
        release_versions("/tag/v1.2.0-rc.1", "/tag/v"),
        ["1.2.0-rc.1"]
    );
}

#[test]
fn landing_pages_share_version_and_structure() {
    let root = repo_root();
    let version = landing_version(
        &workspace_version(),
        &fs::read_to_string(root.join("CHANGELOG.md")).unwrap(),
    );
    let en = fs::read_to_string(root.join("site/index.html")).expect("site/index.html");
    let es = fs::read_to_string(root.join("site/es/index.html")).expect("site/es/index.html");

    for (name, html) in [("site/index.html", &en), ("site/es/index.html", &es)] {
        for marker in ["/releases/download/v", "/releases/tag/v"] {
            let versions = release_versions(html, marker);
            assert_eq!(
                versions,
                vec![version.clone()],
                "{name}: enlaces {marker} desalineados con la versión estable ({version})"
            );
        }
        assert!(
            html.contains(&format!("\"softwareVersion\": \"{version}\"")),
            "{name}: JSON-LD softwareVersion distinto de {version}"
        );
    }

    let en_ids = attr_values(&en, "id");
    let es_ids = attr_values(&es, "id");
    assert_eq!(
        en_ids, es_ids,
        "los ids de la landing EN y ES deben coincidir"
    );
    let en_classes = attr_values(&en, "class");
    let es_classes = attr_values(&es, "class");
    assert_eq!(
        en_classes, es_classes,
        "las clases de la landing EN y ES deben coincidir"
    );
}
