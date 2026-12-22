//! The only place that builds a `Command`. On Windows a GUI app that spawns a
//! console program flashes a black console window unless it asks for none.
use std::{ffi::OsStr, process::Command};

/// `Command::new` that never opens a console window on Windows.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    /// The source before its test module, whatever the checkout's line endings.
    fn production_part(text: &str) -> String {
        let text = text.replace("\r\n", "\n");
        let end = text.find("#[cfg(test)]\nmod ").unwrap_or(text.len());
        text[..end].to_string()
    }

    #[test]
    fn test_modules_are_cut_from_crlf_checkouts() {
        let source = "fn a() {}\r\n#[cfg(test)]\r\nmod tests { Command::new(x) }\r\n";
        assert!(!production_part(source).contains("Command::new("));
    }

    /// Every helper process goes through `command`, so none can forget the flag.
    #[test]
    fn no_source_file_spawns_a_process_around_the_helper() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut stack = vec![root.join("core/src"), root.join("cometa/src")];
        let mut bad = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if !name.ends_with(".rs") || name == "proc.rs" || name.starts_with("tests") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                if production_part(&text).contains("Command::new(") {
                    bad.push(path.display().to_string());
                }
            }
        }
        assert!(bad.is_empty(), "use cometa_core::proc::command in: {bad:?}");
    }
}
