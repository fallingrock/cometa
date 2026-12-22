//! Relative HUD anchors shared by the preview, full screen and recorder.
use crate::widgets::Kind;
use crate::{app::CometaApp, i18n::t, theme::*, widgets};
use egui::{Align2, Pos2, Rect, Sense, Ui, Vec2};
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
    pub fn at(&self, index: usize, rect: Rect) -> Pos2 {
        let [x, y] = self.anchor(index);
        rect.min + rect.size() * Vec2::new(x, y)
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
        let mut editor: Self = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                if !bytes.iter().all(u8::is_ascii_whitespace) {
                    cometa_core::cred::keep_unreadable_copy(path);
                }
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        if crate::preview_panel("minimal") {
            editor.active = Style::Minimal
        }
        if crate::preview_panel("cinema") {
            editor.active = Style::Cinema
        }
        editor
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

fn movement(response: &egui::Response) -> Vec2 {
    use egui::{Key, Modifiers};
    if !response.enabled() {
        return Vec2::ZERO;
    }
    if response.dragged() {
        return response.drag_delta();
    }
    if !response.has_focus() {
        return Vec2::ZERO;
    }
    response.ctx.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    response.ctx.input_mut(|input| {
        let mut delta = Vec2::ZERO;
        for (key, axis) in [
            (Key::ArrowRight, Vec2::X),
            (Key::ArrowLeft, -Vec2::X),
            (Key::ArrowUp, -Vec2::Y),
            (Key::ArrowDown, Vec2::Y),
        ] {
            if input.consume_key(Modifiers::SHIFT, key) {
                delta += axis;
            } else if input.consume_key(Modifiers::NONE, key) {
                delta += axis * 4.;
            }
        }
        delta
    })
}

pub fn show(app: &mut CometaApp, ui: &mut Ui) {
    let external = app.capture.is_some() || app.is_elrs();
    if std::mem::take(&mut app.focus_hud) {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    let fill_video = app.fill_video();
    let ed = &mut app.layout;
    widgets::section(ui, "Diseño del HUD", |ui| {
        if let Some(style) = widgets::segmented_sized(
            ui,
            &[
                ("Minimalista".into(), Style::Minimal),
                ("Instrumental".into(), Style::Instrument),
                ("Cinemático".into(), Style::Cinema),
            ],
            ed.active,
            ((ui.available_width() - 20.) / 3.).min(185.),
            CONTROL_H_SM,
        ) {
            ed.active = style;
            ed.dirty = true;
        }
        ui.colored_label(
            MUT,
            t("Arrastra los indicadores. Las alertas y REC quedan fijos."),
        );
        let mut layout = ed.current();
        let size = Vec2::new(
            ui.available_width(),
            (ui.available_width() * 0.32).clamp(182., 300.),
        );
        let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter_at(outer);
        p.rect_filled(outer, 6., G0);
        let aspect = app
            .video_tex
            .as_ref()
            .filter(|_| app.video_live)
            .map_or(16.0 / 9.0, |tex| tex.aspect_ratio().max(0.1));
        let mut fit = size;
        if fit.x / fit.y > aspect {
            fit.x = fit.y * aspect;
        } else {
            fit.y = fit.x / aspect;
        }
        // Keep the preview at the video aspect so HUD anchors match the real
        // frame; in fill mode the HUD covers the whole panel (centre crop).
        let (r, uv) = if fill_video {
            let ratio = outer.aspect_ratio() / aspect;
            (
                outer,
                Rect::from_center_size(
                    Pos2::new(0.5, 0.5),
                    Vec2::new(ratio.min(1.), (1. / ratio).min(1.)),
                ),
            )
        } else {
            (
                Rect::from_center_size(outer.center(), fit),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            )
        };
        if let Some(tex) = app.video_tex.as_ref().filter(|_| app.video_live) {
            p.image(tex.id(), r, uv, egui::Color32::from_gray(135));
        }
        for f in [1. / 3., 2. / 3.] {
            p.vline(
                r.left() + f * r.width(),
                r.y_range(),
                egui::Stroke::new(1., G2),
            );
            p.hline(
                r.x_range(),
                r.top() + f * r.height(),
                egui::Stroke::new(1., G2),
            );
        }
        for (i, key) in NAMES.iter().enumerate() {
            if !layout.enabled(i) {
                continue;
            }
            let text = t(key);
            let font = medium(FONT_SMALL);
            let w = (p.layout_no_wrap(text.into(), font.clone(), TXT).size().x + 18.)
                .max(TOUCH_MIN)
                .min((r.width() - 4.).max(TOUCH_MIN));
            let bounds = r.shrink2(Vec2::new(w / 2. + 2., TOUCH_MIN * 0.5 + 2.));
            let c = bounds.clamp(layout.at(i, r));
            let hit = Rect::from_center_size(c, Vec2::new(w, TOUCH_MIN));
            let resp = ui
                .interact(hit, ui.scope_id().with(("hud", i)), Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(t("Mover con las flechas"));
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
            });
            let delta = movement(&resp);
            if delta != Vec2::ZERO {
                let pos = bounds.clamp(c + delta);
                layout.anchors[i] = [
                    ((pos.x - r.min.x) / r.width()),
                    (pos.y - r.min.y) / r.height(),
                ];
            }
            p.rect(
                hit,
                5.,
                if resp.dragged() { GRN_BG } else { G3 },
                egui::Stroke::new(
                    if resp.has_focus() { 3. } else { 1. },
                    if resp.hovered() || resp.has_focus() {
                        TXT
                    } else {
                        LINE
                    },
                ),
                egui::StrokeKind::Inside,
            );
            p.text(
                c,
                Align2::CENTER_CENTER,
                text,
                font,
                if resp.dragged() { HUD_MINT } else { TXT },
            );
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            for (i, key) in NAMES.iter().enumerate() {
                ui.checkbox(&mut layout.visible[i], t(key));
            }
            if widgets::pill_button(ui, "Restablecer diseño", Kind::Ghost, true).clicked() {
                layout = Layout::preset(ed.active);
            }
        });
        if layout != ed.current() {
            ed.profiles[ed.active as usize] = Some(layout);
            ed.dirty = true;
        }
        if !external {
            if let Some(dual) = widgets::switch(
                ui,
                "Grabación doble",
                "R · Dos MP4 y una pista de datos. HDMI siempre usa este modo.",
                ed.dual,
            ) {
                ed.dual = dual;
                ed.dirty = true;
            }
        }
        if ed.dirty && !ui.input(|s| s.pointer.any_down()) {
            ed.save();
        }
        if ed.failed {
            ui.colored_label(AMB, t("No se pudo guardar el diseño"));
        }
    });
    ui.add_space(SPACE_3);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hud_arrow_nudges_only_the_focused_indicator() {
        let ctx = egui::Context::default();
        let other = egui::Id::unique("second");
        let target = egui::Id::unique("first");
        let run = |key: Option<egui::Key>, modifiers: egui::Modifiers| {
            let mut steps = [Vec2::ZERO; 2];
            let events = key
                .into_iter()
                .map(|key| egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    modifiers,
                    repeat: false,
                })
                .collect();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    for (i, id) in [target, other].into_iter().enumerate() {
                        let r = ui.allocate_space(Vec2::splat(TOUCH_MIN)).1;
                        let response = ui.interact(r, id, Sense::click_and_drag());
                        if key.is_none() && i == 0 {
                            response.request_focus();
                        }
                        steps[i] = movement(&response);
                    }
                },
            );
            output.textures_delta.clear();
            steps
        };
        run(None, egui::Modifiers::NONE);
        run(None, egui::Modifiers::NONE);
        assert_eq!(
            run(Some(egui::Key::ArrowRight), egui::Modifiers::NONE),
            [Vec2::X * 4., Vec2::ZERO]
        );
        assert_eq!(
            run(Some(egui::Key::ArrowUp), egui::Modifiers::SHIFT),
            [-Vec2::Y, Vec2::ZERO]
        );
    }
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
