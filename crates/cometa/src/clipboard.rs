//! The system clipboard, through the tool each system brings.

use std::io::Write;
use std::process::Stdio;

fn pipe(program: &str, args: &[&str], text: &[u8]) -> bool {
    let mut child = match cometa_core::proc::command(program)
        .args(args)
        // Opened from the Finder, Cometa has no locale and `pbcopy` breaks the accents.
        .env("LC_ALL", "en_US.UTF-8")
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
        .is_some_and(|mut stdin| stdin.write_all(text).is_ok());
    written && child.wait().is_ok_and(|status| status.success())
}

/// `clip` reads UTF-16 or the old code page of that Windows, never UTF-8.
#[cfg(any(windows, test))]
fn for_clip(text: &str) -> Vec<u8> {
    if text.is_ascii() {
        return text.into();
    }
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

pub fn copy_text(text: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        return pipe("pbcopy", &[], text.as_bytes());
    }
    #[cfg(windows)]
    {
        return pipe("clip", &[], &for_clip(text));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let text = text.as_bytes();
        return pipe("wl-copy", &[], text) || pipe("xclip", &["-selection", "clipboard"], text);
    }
    #[allow(unreachable_code)]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_gets_accents_in_utf_16() {
        assert_eq!(for_clip("40.6, -3.6"), b"40.6, -3.6");
        assert_eq!(for_clip("añ"), [b'a', 0, 0xf1, 0]);
    }

    /// On a board of its own: the user's clipboard is not touched.
    #[cfg(target_os = "macos")]
    #[test]
    fn accents_survive_a_copy_without_a_locale() {
        let text = "Montaña · 45° «é» 高度";
        let board = ["-pboard", "ruler"];
        assert!(pipe("pbcopy", &board, text.as_bytes()));
        let pasted = std::process::Command::new("pbpaste")
            .args(board)
            .env("LC_ALL", "en_US.UTF-8")
            .output()
            .unwrap();
        assert!(pipe("pbcopy", &board, b""));
        assert_eq!(String::from_utf8_lossy(&pasted.stdout), text);
    }
}
