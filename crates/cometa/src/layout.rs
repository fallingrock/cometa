//! Relative HUD anchors shared by the preview, full screen and recorder.
use crate::{app::CometaApp, i18n::t, theme::*, widgets};
use egui::{Align2, Pos2, Rect, Sense, Ui, Vec2};
use serde::{Deserialize, Serialize};

pub const NAMES: [&str; 7] = [
    "Rumbo",
    "Horizonte",
    "Velocidad",
    "Altura",
    "Batería",
    "Resumen",
    "Vídeo",
];
pub const HEADING: usize = 0;
pub const HORIZON: usize = 1;
pub const SPEED: usize = 2;
pub const ALT: usize = 3;
pub const BATT: usize = 4;
pub const INFO: usize = 5;
pub const VIDEO: usize = 6;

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
    visible: [bool; 7],
    anchors: [[f32; 2]; 7],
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
            visible: [true; 7],
            anchors: [
                [0.5, 0.07],
                [0.5, 0.5],
                [0.075, 0.5],
                [0.925, 0.5],
                [0.91, 0.046],
                [0.5, 0.86],
                [0.1, 0.10],
            ],
        };
        match style {
            Style::Minimal => {
                layout.visible = [true, false, true, true, true, false, false];
                layout.anchors[SPEED] = [0.10, 0.84];
                layout.anchors[ALT] = [0.9, 0.84];
            }
            Style::Cinema => {
                layout.visible = [false, false, false, false, true, true, false];
                layout.anchors[BATT] = [0.86, 0.835];
                layout.anchors[INFO] = [0.40, 0.835];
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
        let mut editor: Self = std::fs::read(Self::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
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
        if let Ok(data) = serde_json::to_string(self) {
            self.failed = cometa_core::cred::atomic_write_text(&Self::path(), &data).is_err();
        }
        self.dirty = false;
    }
}

pub fn show(app: &mut CometaApp, ui: &mut Ui) {
    let external = app.capture.is_some() || app.is_elrs();
    let ed = &mut app.layout;
    widgets::section(ui, "HUD a pantalla completa", |ui| {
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
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 6., G0);
        if let Some(tex) = app.video_tex.as_ref().filter(|_| app.video_live) {
            let ratio = r.aspect_ratio() / tex.aspect_ratio();
            let uv = Rect::from_center_size(
                Pos2::new(0.5, 0.5),
                Vec2::new(ratio.min(1.), (1. / ratio).min(1.)),
            );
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
            let w = p.layout_no_wrap(text.into(), font.clone(), TXT).size().x + 18.;
            let bounds = r.shrink2(Vec2::new(w / 2. + 2., 15.));
            let c = bounds.clamp(layout.at(i, r));
            let hit = Rect::from_center_size(c, Vec2::new(w, 25.));
            let resp = ui
                .interact(hit, ui.scope_id().with(("hud", i)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            if resp.dragged() {
                let pos = bounds.clamp(c + resp.drag_delta());
                layout.anchors[i] = [
                    ((pos.x - r.min.x) / r.width()),
                    (pos.y - r.min.y) / r.height(),
                ];
            }
            p.rect(
                hit,
                5.,
                if resp.dragged() { GRN_BG } else { G3 },
                egui::Stroke::new(1., if resp.hovered() { TXT } else { GRN_LINE }),
                egui::StrokeKind::Inside,
            );
            p.text(c, Align2::CENTER_CENTER, text, font, HUD_MINT);
        }
        ui.horizontal_wrapped(|ui| {
            for (i, key) in NAMES.iter().enumerate() {
                ui.checkbox(&mut layout.visible[i], t(key));
            }
            if ui.button(t("Restablecer diseño")).clicked() {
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
}
