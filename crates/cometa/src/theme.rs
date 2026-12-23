//! Tone of a message, and whether the pilot wants things still.

/// What a reading or a message means for the pilot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Quiet,
    Info,
    Ok,
    Warn,
    Danger,
}

/// `COMETA_REDUCED_MOTION=1` (también true/yes/on).
pub fn env_requests_reduced_motion(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// Ajuste, variable de entorno o preferencia del sistema.
pub fn prefers_reduced_motion(setting: bool, env_value: Option<&str>, system: bool) -> bool {
    setting || env_requests_reduced_motion(env_value) || system
}

/// Variable de entorno o preferencia del sistema, sin el interruptor.
pub fn motion_environment() -> bool {
    env_requests_reduced_motion(std::env::var("COMETA_REDUCED_MOTION").ok().as_deref())
        || system_prefers_reduced_motion()
}

/// Preferencia del sistema, leída una sola vez y sin dependencias nuevas.
///
/// - macOS: `defaults read com.apple.universalaccess reduceMotion` igual a 1.
/// - Windows: `HKCU\Control Panel\Desktop\WindowMetrics\MinAnimate` igual a 0.
/// - Linux: `gtk-enable-animations=0` en `~/.config/gtk-3.0` o `gtk-4.0/settings.ini`.
///
/// No se consulta el portal de Wayland ni `gsettings` (puede bloquear si D-Bus no
/// responde). Si no hay lectura, no se supone movimiento reducido.
pub fn system_prefers_reduced_motion() -> bool {
    static CACHE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // The tests describe the same app on every machine.
    !cfg!(test) && *CACHE.get_or_init(read_system_reduced_motion)
}

fn read_system_reduced_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_reduce_motion()
    }
    #[cfg(target_os = "windows")]
    {
        windows_reduce_motion()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        gtk_reduce_motion()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
fn macos_reduce_motion() -> bool {
    let Ok(out) = cometa_core::proc::command("defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return false;
    };
    out.status.success() && std::str::from_utf8(&out.stdout).is_ok_and(|s| s.trim() == "1")
}

#[cfg(target_os = "windows")]
fn windows_reduce_motion() -> bool {
    let Ok(out) = cometa_core::proc::command("reg")
        .args([
            "query",
            r"HKCU\Control Panel\Desktop\WindowMetrics",
            "/v",
            "MinAnimate",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    out.status.success()
        && text.contains("MinAnimate")
        && text.split_whitespace().last() == Some("0")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn gtk_reduce_motion() -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    let home = std::path::PathBuf::from(home);
    for rel in [
        ".config/gtk-3.0/settings.ini",
        ".config/gtk-4.0/settings.ini",
    ] {
        let Ok(text) = std::fs::read_to_string(home.join(rel)) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            let Some(value) = line.strip_prefix("gtk-enable-animations") else {
                continue;
            };
            let value = value.trim().trim_start_matches('=').trim();
            if value == "0" || value.eq_ignore_ascii_case("false") {
                return true;
            }
        }
    }
    false
}
