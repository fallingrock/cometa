//! System clipboard fallback for builds without eframe's clipboard feature.

use std::io::Write;
use std::process::Stdio;

fn pipe(program: &str, args: &[&str], text: &str) -> bool {
    let mut child = match cometa_core::proc::command(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    let written = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
    written && child.wait().is_ok_and(|status| status.success())
}

pub fn copy_text(text: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        return pipe("pbcopy", &[], text);
    }
    #[cfg(windows)]
    {
        return pipe("clip", &[], text);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        return pipe("wl-copy", &[], text) || pipe("xclip", &["-selection", "clipboard"], text);
    }
    #[allow(unreachable_code)]
    false
}
