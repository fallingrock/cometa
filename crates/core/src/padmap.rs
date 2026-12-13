//! Custom controller maps: any pad or RC radio (EdgeTX/Radiomaster in joystick mode),
//! calibrated by the wizard and applied by the gamepad thread.
//!
//! Every input is a raw value in [-1, 1] keyed by gilrs' native code: axes as they
//! come, buttons from -1 (released) to 1 (pressed). A map turns those values into
//! what an XInput pad gives, so the engines and the UI need no change.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One stick axis with the travel the wizard measured.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Axis {
    pub code: u32,
    pub min: f64,
    pub center: f64,
    pub max: f64,
    /// The pilot's up (or right) is towards `min`.
    pub invert: bool,
    /// It stays where it is left (an RC throttle without a spring): until it moves,
    /// where it sits is unknown.
    #[serde(default)]
    pub stays: bool,
}

impl Axis {
    /// -1..1 with 0 at the centre, each side scaled to its own travel.
    pub fn apply(&self, raw: f64) -> f64 {
        let v = if raw >= self.center {
            (raw - self.center) / (self.max - self.center).max(1e-6)
        } else {
            (raw - self.center) / (self.center - self.min).max(1e-6)
        }
        .clamp(-1.0, 1.0);
        if self.invert {
            -v
        } else {
            v
        }
    }
}

/// A button, or a switch read from an axis: on past `threshold`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trigger {
    pub code: u32,
    pub threshold: f64,
    pub above: bool,
}

impl Trigger {
    pub fn on(&self, raw: f64) -> bool {
        if self.above {
            raw > self.threshold
        } else {
            raw < self.threshold
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PadMap {
    pub name: String,
    /// lx, ly, rx, ry: +X right, +Y up.
    pub sticks: [Option<Axis>; 4],
    /// The XInput mask each control stands for (Y take off, B land…).
    pub buttons: Vec<(u16, Trigger)>,
}

impl PadMap {
    /// Sticks and buttons as an XInput pad would give them. An input not seen yet
    /// reads centred (sticks) or released (buttons), except a stick that stays where it
    /// is left: guessing it would hand the drone a throttle nobody holds, so there is no
    /// reading until it moves (the engines treat that as no controller).
    pub fn read(&self, raw: &HashMap<u32, f64>) -> Option<([f64; 4], u16)> {
        if self
            .sticks
            .iter()
            .flatten()
            .any(|a| a.stays && !raw.contains_key(&a.code))
        {
            return None;
        }
        let sticks = self.sticks.map(|axis| {
            axis.and_then(|a| raw.get(&a.code).map(|&v| a.apply(v)))
                .unwrap_or(0.0)
        });
        let buttons = self
            .buttons
            .iter()
            .filter(|(_, t)| raw.get(&t.code).is_some_and(|&v| t.on(v)))
            .fold(0, |mask, (bit, _)| mask | bit);
        Some((sticks, buttons))
    }

    /// Every XInput mask this map gives.
    pub fn masks(&self) -> u16 {
        self.buttons.iter().fold(0, |mask, (bit, _)| mask | bit)
    }
}

/// A connected controller, for the controller tab.
#[derive(Clone, Debug, PartialEq)]
pub struct PadInfo {
    pub slot: u8,
    pub name: String,
    /// Where its own map is saved: vendor, product and the system's name.
    pub key: String,
    /// A layout is known for it (XInput, or SDL's controller database).
    pub known: bool,
    /// It flies with a map made by the wizard.
    pub custom: bool,
    /// The one Cometa flies with.
    pub active: bool,
}

pub fn key(vendor: Option<u16>, product: Option<u16>, name: &str) -> String {
    format!(
        "{:04x}:{:04x}:{name}",
        vendor.unwrap_or(0),
        product.unwrap_or(0)
    )
}

fn file(dir: &Path) -> PathBuf {
    dir.join("mandos.json")
}

/// Saved maps. A broken file or entry is skipped, never deleted.
pub fn load(dir: &Path) -> HashMap<String, PadMap> {
    let Ok(text) = std::fs::read_to_string(file(dir)) else {
        return HashMap::new();
    };
    let Ok(serde_json::Value::Object(all)) = serde_json::from_str(&text) else {
        return HashMap::new();
    };
    all.into_iter()
        .filter_map(|(k, v)| serde_json::from_value(v).ok().map(|m| (k, m)))
        .collect()
}

/// Saves (or with None removes) one controller's map and keeps the others, even
/// entries this version cannot read. A file that is not a JSON object is left alone.
pub fn store(dir: &Path, key: &str, map: Option<&PadMap>) -> Result<(), String> {
    let path = file(dir);
    let mut all = match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(serde_json::Value::Object(all)) => all,
            _ => return Err(format!("{} dañado: no lo toco", path.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    match map {
        Some(m) => {
            all.insert(
                key.into(),
                serde_json::to_value(m).map_err(|e| e.to_string())?,
            );
        }
        None => {
            all.remove(key);
        }
    }
    let text =
        serde_json::to_string_pretty(&serde_json::Value::Object(all)).map_err(|e| e.to_string())?;
    crate::cred::atomic_write_text(&path, &(text + "\n")).map_err(|e| e.to_string())
}

/// What the wizard has seen of every input since it opened.
#[derive(Clone, Debug, Default)]
pub struct Capture {
    /// code → min, max, last value.
    seen: BTreeMap<u32, [f64; 3]>,
    /// Codes with values between the ends: sticks, sliders, multi-position switches.
    analog: Vec<u32>,
}

impl Capture {
    pub fn feed(&mut self, code: u32, v: f64) {
        let v = v.clamp(-1.0, 1.0);
        let e = self.seen.entry(code).or_insert([v, v, v]);
        *e = [e[0].min(v), e[1].max(v), v];
        if v.abs() < 0.9 && !self.analog.contains(&code) {
            self.analog.push(code);
        }
    }

    pub fn last(&self) -> HashMap<u32, f64> {
        self.seen.iter().map(|(&c, s)| (c, s[2])).collect()
    }

    fn travel(&self, code: u32) -> f64 {
        self.seen.get(&code).map_or(0.0, |s| s[1] - s[0])
    }

    /// Axes moved across most of a stick's travel: the wizard needs the four sticks.
    pub fn sticks_seen(&self) -> usize {
        self.analog
            .iter()
            .filter(|&&c| self.travel(c) >= 1.0)
            .count()
    }

    /// The stick pushed furthest from `rest`, past a third of its travel, and whether
    /// it went up (towards larger values). `taken` are axes already assigned.
    pub fn pushed(&self, rest: &HashMap<u32, f64>, taken: &[u32]) -> Option<(u32, bool)> {
        self.analog
            .iter()
            .filter(|&&c| !taken.contains(&c))
            .filter_map(|&c| {
                let travel = self.travel(c);
                let d = self.seen[&c][2] - rest.get(&c).copied()?;
                (travel >= 1.0 && d.abs() >= 0.35 * travel).then_some((c, d, d.abs() / travel))
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(c, d, _)| (c, d > 0.0))
    }

    /// A button pressed or a switch flipped since `base`. An input not in `base` was
    /// never seen, so it was released.
    pub fn flipped(&self, base: &HashMap<u32, f64>, taken: &[u32]) -> Option<Trigger> {
        self.seen
            .iter()
            .filter(|&(c, _)| !taken.contains(c))
            .find_map(|(&code, s)| {
                let from = base.get(&code).copied().unwrap_or(-1.0);
                ((s[2] - from).abs() >= 0.9).then(|| Trigger {
                    code,
                    threshold: (from + s[2]) / 2.0,
                    above: s[2] > from,
                })
            })
    }

    /// The axis as the map keeps it. A stick that rests near one end (an RC throttle
    /// without a spring) is centred in the middle of its travel.
    pub fn axis(&self, code: u32, rest: &HashMap<u32, f64>, up: bool) -> Axis {
        let [min, max, last] = self.seen.get(&code).copied().unwrap_or([-1.0, 1.0, 0.0]);
        let mid = (min + max) / 2.0;
        let r = rest.get(&code).copied().unwrap_or(last);
        let stays = (r - mid).abs() >= 0.25 * (max - min);
        Axis {
            code,
            min,
            center: if stays { mid } else { r },
            max,
            invert: !up,
            stays,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sweep(cap: &mut Capture, code: u32, from: f64, to: f64) {
        for i in 0..=20 {
            cap.feed(code, from + (to - from) * f64::from(i) / 20.0);
        }
    }

    #[test]
    fn axis_scales_each_side_to_its_own_travel() {
        let a = Axis {
            code: 1,
            min: -0.8,
            center: 0.1,
            max: 0.9,
            invert: false,
            stays: false,
        };
        assert!((a.apply(0.9) - 1.0).abs() < 1e-9);
        assert!((a.apply(-0.8) + 1.0).abs() < 1e-9);
        assert!(a.apply(0.1).abs() < 1e-9);
        assert!((a.apply(0.5) - 0.5).abs() < 1e-9);
        let b = Axis { invert: true, ..a };
        assert!((b.apply(0.9) + 1.0).abs() < 1e-9);
    }

    #[test]
    fn wizard_maps_a_radio_with_a_throttle_without_spring() {
        let mut cap = Capture::default();
        // Calibration: four sticks over their travel; the throttle (code 2) left down.
        for code in [1, 3, 4] {
            sweep(&mut cap, code, -1.0, 1.0);
            sweep(&mut cap, code, 1.0, 0.02);
        }
        sweep(&mut cap, 2, 1.0, -1.0);
        assert_eq!(cap.sticks_seen(), 4);
        let rest = cap.last();
        // "Left stick up": the throttle goes up from the bottom.
        sweep(&mut cap, 2, -1.0, 0.9);
        let (code, up) = cap.pushed(&rest, &[]).unwrap();
        assert_eq!((code, up), (2, true));
        let thr = cap.axis(code, &rest, up);
        assert!(
            thr.center.abs() < 1e-9 && thr.stays,
            "centred mid-travel: {thr:?}"
        );
        // "Right stick right", on an axis wired backwards.
        sweep(&mut cap, 3, 0.02, -1.0);
        let (code, up) = cap.pushed(&rest, &[2]).unwrap();
        assert_eq!((code, up), (3, false));
        let roll = cap.axis(code, &rest, up);
        assert!(
            (roll.center - 0.02).abs() < 1e-9 && !roll.stays,
            "spring stick: rest is centre"
        );
        assert!((roll.apply(-1.0) - 1.0).abs() < 1e-9);
        // A switch on an axis for "take off", and the gamepad button for "land".
        let base = cap.last();
        cap.feed(9, -1.0);
        assert!(cap.flipped(&base, &[1, 2, 3, 4]).is_none());
        cap.feed(9, 1.0);
        let t = cap.flipped(&base, &[1, 2, 3, 4]).unwrap();
        assert_eq!((t.code, t.above), (9, true));
        let map = PadMap {
            name: "TX16S".into(),
            sticks: [None, Some(thr), Some(roll), None],
            buttons: vec![(crate::sticks::XINPUT_Y, t)],
        };
        let mut raw = cap.last();
        let (sticks, buttons) = map.read(&raw).unwrap();
        assert!(sticks[1] > 0.85 && sticks[2] > 0.99, "{sticks:?}");
        assert_eq!(buttons, crate::sticks::XINPUT_Y);
        raw.insert(9, -1.0);
        assert_eq!(map.read(&raw).unwrap().1, 0);
        // Unseen inputs read centred and released, but an unseen throttle that stays
        // where it is left gives no reading at all.
        assert_eq!(map.read(&HashMap::new()), None);
        assert_eq!(map.read(&HashMap::from([(2, 0.0)])), Some(([0.0; 4], 0)));
    }

    #[test]
    fn store_keeps_other_entries_and_refuses_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let map = PadMap {
            name: "Radio".into(),
            ..PadMap::default()
        };
        std::fs::write(
            dir.path().join("mandos.json"),
            "{\"otro\": {\"futuro\": true}}",
        )
        .unwrap();
        store(dir.path(), "1209:4f54:Radio", Some(&map)).unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.get("1209:4f54:Radio"), Some(&map));
        assert_eq!(loaded.len(), 1, "unreadable entries are skipped on load");
        let text = std::fs::read_to_string(dir.path().join("mandos.json")).unwrap();
        assert!(text.contains("futuro"), "and kept on save");
        store(dir.path(), "1209:4f54:Radio", None).unwrap();
        assert!(load(dir.path()).is_empty());
        std::fs::write(dir.path().join("mandos.json"), "[roto").unwrap();
        assert!(store(dir.path(), "x", Some(&map)).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("mandos.json")).unwrap(),
            "[roto"
        );
    }
}
