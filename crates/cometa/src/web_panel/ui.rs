//! Settings screen for the local web panel (Ajustes → Sistema).

pub(super) fn open_external(url: &str) -> bool {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    open_url(url)
}

fn open_local_url(url: &str) -> bool {
    if !url.starts_with("http://") || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    open_url(url)
}

fn open_url(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = cometa_core::proc::command("open");
        c.arg(url);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = cometa_core::proc::command("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = cometa_core::proc::command("xdg-open");
        c.arg(url);
        c
    };
    cmd.spawn().is_ok()
}
