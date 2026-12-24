//! The program itself: its language, its updates, its papers and its folder.
use super::*;
use crate::bridge::{slice, Answer, Args, Zone, DONE};
use crate::i18n::text;
use crate::menu::{changelog_sections, release_notes, CHANGELOG, GEIST_OFL, THIRD_PARTY};
use cometa_core::detect::gpu::Gpu;
use cometa_core::update::{is_newer, UpdateState};
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("system", 250, system)],
    command,
    #[cfg(test)]
    scenes: || vec![super::interaction::isolated_app()],
};

const REPOSITORY: &str = "https://github.com/josete734/cometa";

/// The manual and the release notes are written in English and in Spanish.
fn reads_spanish() -> bool {
    matches!(crate::i18n::language_code(), "es" | "ca")
}

fn system(app: &mut CometaApp) -> Value {
    let state = app.updater.state();
    let (stage, version, detail) = match &state {
        UpdateState::Idle => ("idle", None, None),
        UpdateState::Checking => ("checking", None, None),
        UpdateState::UpToDate => ("current", None, None),
        UpdateState::Available(r) if is_newer(&r.version, cometa_core::VERSION) => {
            let notes = release_notes(&r.notes, reads_spanish());
            ("available", Some(r.version.clone()), Some(notes))
        }
        UpdateState::Available(_) => ("current", None, None),
        UpdateState::Installing(v) => ("installing", Some(v.clone()), None),
        UpdateState::Installed(v) => ("installed", Some(v.clone()), None),
        UpdateState::Failed(e) => {
            let words = "Inténtalo más tarde o descárgala de la web.";
            ("failed", None, Some(text(crate::i18n::readable(e, words))))
        }
    };
    json!({
        "language": crate::i18n::choice(),
        "version": cometa_core::VERSION,
        "update": {
            "stage": stage,
            "version": version,
            "detail": detail,
            "blocker": app.update_action_blocker().map(text),
            // Only Windows can put the new program in place by itself.
            "installs": cfg!(windows),
            "from_source": !cfg!(windows) && !cfg!(target_os = "macos"),
            "guide": cfg!(target_os = "macos") && stage == "available",
        },
        "motion_forced": crate::theme::motion_environment(),
    })
}

/// Release notes, newest first.
fn notes() -> Value {
    let versions: Vec<_> = changelog_sections(CHANGELOG)
        .into_iter()
        .map(|(title, body)| json!({"title": title, "body": release_notes(body, reads_spanish())}))
        .collect();
    json!({ "versions": versions })
}

fn licences() -> Value {
    let cometa = THIRD_PARTY
        .trim_start_matches("# Licencias de terceros")
        .trim();
    let papers = [
        (text("Componentes de Cometa"), cometa),
        (
            text("Componentes de la interfaz"),
            include_str!("../../assets/ui/interface-licenses.md"),
        ),
        ("Geist".into(), GEIST_OFL),
        (
            "Big Shoulders".into(),
            include_str!("../../assets/fonts/OFL-BigShoulders.txt"),
        ),
        (
            "Inter".into(),
            include_str!("../../assets/fonts/OFL-Inter.txt"),
        ),
        (
            "Lucide".into(),
            include_str!("../../assets/grafito/Lucide.txt"),
        ),
    ];
    let papers: Vec<_> = papers
        .iter()
        .map(|(title, body)| json!({"title": title, "body": body}))
        .collect();
    json!({ "papers": papers })
}

fn about() -> Value {
    // The first line is the version, which the page already shows.
    let lines: Vec<_> = env_lines().into_iter().map(|l| redact_home(&l)).collect();
    json!({ "lines": lines })
}

/// Something new waits for a restart, and nothing under way would be lost with it.
pub(super) fn restarts(app: &CometaApp) -> bool {
    let waits = matches!(app.updater.state(), UpdateState::Installed(_))
        || (app.library.gpu)() == Some(Gpu::Restart);
    waits && app.update_action_blocker().is_none()
}

fn command(app: &mut CometaApp, name: &str, args: &Args) -> Answer {
    match name {
        "system.language" => {
            let to = args.str("to")?;
            if let Err(e) = crate::i18n::choose(to, &cometa_core::cred::config_dir()) {
                app.toast(fill("No se pudo guardar el idioma: ~", &[&e]), Tone::Danger);
            }
            app.host.rebuild_menu();
        }
        "system.check" => app.updater.check(),
        "system.install" => {
            if let UpdateState::Available(release) = app.updater.state() {
                if cfg!(windows) && app.update_action_blocker().is_none() {
                    app.updater.install(release);
                }
            }
        }
        "system.restart" => {
            if restarts(app) {
                app.restart_after_update();
            }
        }
        "system.guide" => {
            if let Some(url) = cometa_core::update::mac_install_guide(&app.updater.state()) {
                open_url(&url);
            }
        }
        "system.manual" => {
            let manual = if reads_spanish() {
                "https://josete734.github.io/cometa/es/manual/"
            } else {
                "https://josete734.github.io/cometa/manual/"
            };
            open_url(manual);
        }
        "system.source" => {
            open_url(REPOSITORY);
        }
        "system.notes" => return Ok(Some(notes())),
        "system.licences" => return Ok(Some(licences())),
        "system.about" => return Ok(Some(about())),
        "system.folder" => app.open_config_dir(),
        "system.quit" => app.request_exit(),
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
mod tests {
    use super::super::interaction::isolated_app;
    use super::*;

    #[test]
    fn papers_come_with_the_app_and_nothing_installs_without_a_new_version() {
        let mut app = isolated_app();
        let mut ask = |name: &str| command(&mut app, name, &Args::of(json!({}))).unwrap();
        assert!(
            ask("system.notes").unwrap()["versions"]
                .as_array()
                .unwrap()
                .len()
                >= 5
        );
        assert_eq!(
            ask("system.licences").unwrap()["papers"]
                .as_array()
                .unwrap()
                .len(),
            6
        );
        assert!(!ask("system.about").unwrap().to_string().contains("/Users/"));
        ask("system.install");
        ask("system.restart");
        assert!(!app.leaving);
        assert_eq!(system(&mut app)["update"]["stage"], "idle");
    }

    #[test]
    fn another_engine_for_the_vision_waits_for_a_restart_too() {
        let mut app = isolated_app();
        app.library.gpu = || Some(Gpu::On);
        assert!(!restarts(&app), "nothing waits");
        app.library.gpu = || Some(Gpu::Restart);
        assert!(restarts(&app));
        app.snapshot.stage = Stage::Live;
        assert!(!restarts(&app), "it would cut the link");
    }
}
