//! Relative HUD anchors shared by the preview, full screen and recorder.
use serde::{Deserialize, Deserializer, Serialize};

pub const NAMES: [&str; 8] = [
    "Rumbo",
    "Horizonte",
    "Velocidad",
    "Altura",
    "Batería",
    "Resumen",
    "Vídeo",
    "Mapa",
];
pub const HEADING: usize = 0;
pub const HORIZON: usize = 1;
pub const SPEED: usize = 2;
pub const ALT: usize = 3;
pub const BATT: usize = 4;
pub const INFO: usize = 5;
pub const VIDEO: usize = 6;
pub const MAP: usize = 7;
/// Free on the right edge in every style: below the altitude tape, above the controls.
const MAP_AT: [f32; 2] = [0.91, 0.85];

/// Layouts saved before the minimap existed have seven entries: keep them and
/// add the map with its default place.
fn grow<'de, D: Deserializer<'de>, T: Deserialize<'de> + Copy, const N: usize>(
    d: D,
    fill: T,
) -> Result<[T; N], D::Error> {
    let mut out = [fill; N];
    for (slot, v) in out.iter_mut().zip(Vec::<T>::deserialize(d)?) {
        *slot = v;
    }
    Ok(out)
}
fn visible<'de, D: Deserializer<'de>>(d: D) -> Result<[bool; 8], D::Error> {
    grow(d, true)
}
fn anchors<'de, D: Deserializer<'de>>(d: D) -> Result<[[f32; 2]; 8], D::Error> {
    grow(d, MAP_AT)
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Style {
    Minimal,
    #[default]
    Instrument,
    Cinema,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    pub style: Style,
    #[serde(deserialize_with = "visible")]
    visible: [bool; 8],
    #[serde(deserialize_with = "anchors")]
    anchors: [[f32; 2]; 8],
}
impl Default for Layout {
    fn default() -> Self {
        Self::preset(Style::Instrument)
    }
}
impl Layout {
    fn preset(style: Style) -> Self {
        let mut layout = Self {
            style,
            visible: [true; 8],
            anchors: [
                [0.5, 0.07],
                [0.5, 0.5],
                [0.075, 0.5],
                [0.925, 0.5],
                [0.91, 0.046],
                [0.5, 0.86],
                [0.1, 0.10],
                MAP_AT,
            ],
        };
        match style {
            Style::Minimal => {
                layout.visible = [true, false, true, true, true, false, false, true];
                layout.anchors[SPEED] = [0.10, 0.84];
                layout.anchors[ALT] = [0.9, 0.84];
                layout.anchors[MAP] = [0.91, 0.52];
            }
            Style::Cinema => {
                layout.visible = [false, false, false, false, true, true, false, true];
                layout.anchors[BATT] = [0.86, 0.835];
                layout.anchors[INFO] = [0.40, 0.835];
                layout.anchors[MAP] = [0.91, 0.55];
            }
            Style::Instrument => {}
        }
        layout
    }
    pub fn enabled(&self, index: usize) -> bool {
        self.visible[index]
    }
    pub fn anchor(&self, index: usize) -> [f32; 2] {
        let [x, y] = self.anchors[index];
        [x.clamp(0.055, 0.945), y.clamp(0.04, 0.94)]
    }
    pub fn at_default(&self, index: usize) -> bool {
        self.anchors[index] == Self::preset(self.style).anchors[index]
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Editor {
    active: Style,
    profiles: [Option<Layout>; 3],
    pub dual: bool,
    #[serde(skip)]
    dirty: bool,
    #[serde(skip)]
    failed: bool,
}
impl Editor {
    fn path() -> std::path::PathBuf {
        cometa_core::cred::config_dir().join("hud.json")
    }
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }
    fn load_from(path: &std::path::Path) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                if !bytes.iter().all(u8::is_ascii_whitespace) {
                    cometa_core::cred::keep_unreadable_copy(path);
                }
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }
    pub fn current(&self) -> Layout {
        self.profiles[self.active as usize].unwrap_or_else(|| Layout::preset(self.active))
    }
    fn save(&mut self) {
        self.save_to(&Self::path());
    }
    fn save_to(&mut self, path: &std::path::Path) {
        if let Ok(data) = serde_json::to_string(self) {
            self.failed = cometa_core::cred::atomic_write_text(path, &data).is_err();
        }
        self.dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_presets_independently() {
        let mut ed = Editor::default();
        let mut full = ed.current();
        full.visible[ALT] = false;
        full.anchors[BATT] = [3., -4.];
        ed.profiles[1] = Some(full);
        let mut copy: Editor = serde_json::from_str(&serde_json::to_string(&ed).unwrap()).unwrap();
        assert_eq!(copy.current().anchor(BATT), [0.945, 0.04]);
        assert!(!copy.current().enabled(ALT));
        copy.active = Style::Minimal;
        assert!(copy.current().enabled(ALT));
        assert!(!copy.current().enabled(HORIZON));
    }

    #[test]
    fn layouts_saved_before_the_minimap_keep_their_places() {
        let old = r#"{"active":"Instrument","profiles":[null,{"style":"Instrument",
            "visible":[true,true,true,false,true,true,true],
            "anchors":[[0.5,0.1],[0.5,0.5],[0.1,0.5],[0.9,0.5],[0.2,0.3],[0.5,0.86],[0.1,0.1]]},null],"dual":true}"#;
        let ed: Editor = serde_json::from_str(old).unwrap();
        let l = ed.current();
        assert!(ed.dual && !l.enabled(ALT) && l.enabled(MAP));
        assert_eq!(l.anchor(BATT), [0.2, 0.3]);
        assert_eq!(l.anchor(MAP), MAP_AT);
        let again: Editor = serde_json::from_str(&serde_json::to_string(&ed).unwrap()).unwrap();
        assert!(again.current() == l);
    }
    #[test]
    fn unreadable_hud_file_is_set_aside_before_the_next_save_overwrites_it() {
        let dir = std::env::temp_dir().join(format!("cometa-hud-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hud.json");
        std::fs::write(&path, "{\"active\": truncated").unwrap();
        let mut ed = Editor::load_from(&path);
        ed.dual = true;
        ed.save_to(&path);
        let bak = std::fs::read_to_string(dir.join("hud.json.bak")).expect("kept");
        assert!(bak.contains("truncated"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
