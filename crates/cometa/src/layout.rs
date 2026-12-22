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

/// Which parts of the viewer show, and where. The anchors are not the default
/// only if an older version let the pilot drag a part.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    #[serde(deserialize_with = "visible")]
    visible: [bool; 8],
    #[serde(deserialize_with = "anchors")]
    anchors: [[f32; 2]; 8],
}
impl Default for Layout {
    fn default() -> Self {
        Self {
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
        }
    }
}
impl Layout {
    pub fn enabled(&self, index: usize) -> bool {
        self.visible[index]
    }
    pub fn anchor(&self, index: usize) -> [f32; 2] {
        let [x, y] = self.anchors[index];
        [x.clamp(0.055, 0.945), y.clamp(0.04, 0.94)]
    }
}
/// Older files kept one layout per HUD style; the middle one is the style left.
const KEPT: usize = 1;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Editor {
    profiles: [Option<Layout>; 3],
    pub dual: bool,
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
        self.profiles[KEPT].unwrap_or_default()
    }
    pub fn set_part(&mut self, index: usize, on: bool) {
        let mut layout = self.current();
        layout.visible[index] = on;
        self.profiles[KEPT] = Some(layout);
    }
    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::path())
    }
    fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        cometa_core::cred::atomic_write_text(path, &serde_json::to_string(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_turn_off_one_by_one_and_stay_inside_the_picture() {
        let mut ed = Editor::default();
        ed.set_part(ALT, false);
        let mut full = ed.current();
        full.anchors[BATT] = [3., -4.];
        ed.profiles[KEPT] = Some(full);
        let copy: Editor = serde_json::from_str(&serde_json::to_string(&ed).unwrap()).unwrap();
        assert_eq!(copy.current().anchor(BATT), [0.945, 0.04]);
        assert!(!copy.current().enabled(ALT) && copy.current().enabled(HORIZON));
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
        ed.save_to(&path).unwrap();
        let bak = std::fs::read_to_string(dir.join("hud.json.bak")).expect("kept");
        assert!(bak.contains("truncated"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
