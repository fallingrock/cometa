//! AVFoundation device discovery. FFmpeg 9.1 appends a UID and sometimes
//! a USB serial to the name. Neither value belongs in a menu or an error.

use sha2::{Digest, Sha256};

#[derive(PartialEq, Eq)]
pub(super) struct Source {
    pub key: String,
    pub label: String,
    pub url: String,
    pub uid: Option<String>,
}

struct Row<'a> {
    name: &'a str,
    uid: Option<&'a str>,
    serial: Option<&'a str>,
}

// Ignore the log prefix and parse the leading device number only. Camera
// names can contain spaces, Unicode and bracketed model names of their own.
fn row(line: &str) -> Option<Row<'_>> {
    let line = line.trim();
    let line = if line.starts_with("[AVFoundation ") {
        line.split_once(']')?.1.trim_start()
    } else {
        line
    };
    let (index, device) = line.strip_prefix('[')?.split_once(']')?;
    index.trim().parse::<u32>().ok()?;
    let device = device.trim();
    let valid = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
    if !valid(device) || device.starts_with("Capture screen ") {
        return None;
    }
    let (name, uid, serial) = if let Some((name, tail)) = device.split_once("[uid:") {
        let (uid, tail) = tail.split_once(']')?;
        let serial = match tail.trim() {
            "" => None,
            extra => Some(extra.strip_prefix("[serial:")?.strip_suffix(']')?),
        };
        if !valid(uid) || serial.is_some_and(|s| !valid(s) || s.contains(']')) {
            return None;
        }
        (name.trim_end(), Some(uid), serial)
    } else {
        (device, None, None)
    };
    if !valid(name) || name.contains("[serial:") {
        return None;
    }
    Some(Row { name, uid, serial })
}

pub(super) fn parse(text: &str) -> Vec<Source> {
    let rows: Vec<_> = text
        .lines()
        .skip_while(|line| !line.trim_end().ends_with("AVFoundation video devices:"))
        .skip(1)
        .take_while(|line| !line.trim_end().ends_with("AVFoundation audio devices:"))
        .filter_map(row)
        .collect();
    rows.iter()
        .filter_map(|r| {
            let name = r.name;
            let (url, uid, identity) = if let Some(uid) = r.uid {
                if rows.iter().filter(|v| v.uid == Some(uid)).count() != 1 {
                    return None;
                }
                // Cheap adapters sometimes share a serial. Require both the
                // current UID and any advertised serial to match the selection.
                let identity = format!("uid:{uid}\0{}", r.serial.unwrap_or_default());
                // No fallback to a numeric slot if the device or option is absent.
                ("none", Some(format!("uid:{uid}")), identity)
            } else {
                // Older AVFoundation matches a name by prefix, interprets leading
                // integers as indexes and splits audio off at the first colon.
                let first = name.trim_start_matches(['+', '-']).chars().next()?;
                if first.is_ascii_digit()
                    || name.contains(':')
                    || name.starts_with("default")
                    || name.starts_with("none")
                    || rows.iter().any(|v| v.uid.is_some())
                    || rows.iter().filter(|v| v.name.starts_with(name)).count() != 1
                {
                    return None;
                }
                (name, None, format!("name:{name}"))
            };
            let key = format!("avf:{:x}", Sha256::digest(format!("{identity}\0{name}")));
            Some(Source {
                key,
                label: name.to_owned(),
                url: url.to_owned(),
                uid,
            })
        })
        .collect()
}

#[cfg(target_os = "macos")]
pub(super) fn devices() -> Vec<Source> {
    use std::time::Duration;
    let bin = std::env::var_os("FFMPEG_BIN")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let exe = std::env::current_exe().ok()?;
            let parent = exe.parent()?;
            let ffmpeg = parent.join("ffmpeg");
            (parent.ends_with("Contents/MacOS") && ffmpeg.is_file()).then_some(ffmpeg)
        })
        .unwrap_or_else(|| "ffmpeg".into());
    let Some(program) = bin.to_str() else {
        return Vec::new();
    };
    let args = [
        "-hide_banner",
        "-nostdin",
        "-f",
        "avfoundation",
        "-list_devices",
        "true",
        "-i",
        "",
    ]
    .map(String::from);
    let Ok(result) = crate::wifi::run_command(program, &args, Duration::from_secs(5)) else {
        return Vec::new();
    };
    // FFmpeg exits with an error after listing inputs. Only the video
    // section is relevant. Never forward the original console output.
    parse(&result.stderr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(rows: &str) -> Vec<Source> {
        parse(&format!("[AVFoundation indev @ 0x10] AVFoundation video devices:\n{rows}\n[AVFoundation indev @ 0x10] AVFoundation audio devices:\n[0] Microphone  [uid:audio]"))
    }

    #[test]
    fn current_and_legacy_video_lists_never_expose_identifiers_or_other_inputs() {
        let items = inputs("[AVFoundation indev @ 0x10] [0] USB Video [4K]  [uid:unique-a] [serial:abc123]\r\n[12] Cámara “USB”  [uid:unique-b]\n[13] Capture screen 0\n[14] Malformed [uid:]\n[15] No serial [serial:private]\n[16] Incomplete [uid:zzz");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "USB Video [4K]");
        assert_eq!(items[1].label, "Cámara “USB”");
        assert_eq!(items[0].uid.as_deref(), Some("uid:unique-a"));
        assert_eq!(items[0].url, "none");
        for item in &items {
            assert!(item.key.starts_with("avf:"));
            assert!(!item.key.contains("unique-") && !item.key.contains("abc123"));
        }
        let legacy = inputs("[0] Cam Link 4K\n[1] USB\n[2] USB Video\n[3] Capture screen 0\n[4] 12 camera\n[5] hdmi:audio\n[6] Other\n[7] Other");
        assert_eq!(legacy.len(), 2);
        assert_eq!(legacy[0].url, "Cam Link 4K");
        assert_eq!(legacy[1].url, "USB Video");
        assert!(legacy.iter().all(|d| d.uid.is_none()));
    }

    #[test]
    fn reordering_or_replacing_a_source_never_retargets_its_selection() {
        let first = inputs("[0] HDMI [uid:a] [serial:x]\n[1] Camera [uid:b]");
        let moved = inputs("[0] Camera [uid:b]\n[1] HDMI [uid:a] [serial:x]");
        assert_eq!(first[0].key, moved[1].key);
        assert_eq!(first[1].key, moved[0].key);
        assert_eq!(moved[1].uid.as_deref(), Some("uid:a"));
        let other_port = inputs("[0] HDMI [uid:c] [serial:x]");
        assert_ne!(other_port[0].key, first[0].key);
        let changed = inputs("[0] HDMI [uid:a] [serial:y]\n[1] Camera [uid:z]");
        assert!(!changed
            .iter()
            .any(|d| first.iter().any(|old| old.key == d.key)));
        let twins = inputs("[0] HDMI [uid:a] [serial:x]\n[1] HDMI [uid:b] [serial:x]");
        assert_eq!(twins.len(), 2);
        assert_ne!(twins[0].key, twins[1].key);
        assert_eq!(twins[0].key, first[0].key);
        assert!(inputs("[0] HDMI [uid:a]\n[1] Camera [uid:a]").is_empty());
    }
}
