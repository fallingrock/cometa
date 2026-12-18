//! Draft geometry is local to F10. A malformed ring can be edited but never
//! replaces a valid selection, starts a rehearsal or changes a recorded trace.
use super::*;
use cometa_core::demo_guide::{AreaError, Vertex};
use egui::{Key, Modifiers, Shape};

pub(in crate::autopilot) struct Draft {
    pub(super) rectangle: SearchArea,
    pub(super) polygon: bool,
    points: Vec<Vertex>,
    cursor: Vertex,
    moving: Option<usize>,
}

impl From<SearchArea> for Draft {
    fn from(area: SearchArea) -> Self {
        Self {
            rectangle: if area.vertices().is_none() {
                area
            } else {
                SearchArea::FULL
            },
            polygon: area.vertices().is_some(),
            points: area.vertices().unwrap_or_default().to_vec(),
            cursor: [4, 10],
            moving: None,
        }
    }
}

impl Draft {
    pub(super) fn selected(&self) -> Result<SearchArea, AreaError> {
        if self.polygon {
            SearchArea::polygon(&self.points)
        } else {
            Ok(self.rectangle)
        }
    }

    pub(super) fn controls(&mut self, ui: &mut Ui, width: f32) {
        gap(ui, 8.);
        ui.label(
            egui::RichText::new(format!(
                "{}    {} / {}",
                t("Vértices"),
                self.points.len(),
                SearchArea::MAX_VERTICES
            ))
            .font(medium(FONT_BODY))
            .color(TXT),
        );
        ui.add_enabled_ui(!self.points.is_empty(), |ui| {
            ui.horizontal(|ui| {
                if button(ui, "Deshacer", Kind::Normal, width).clicked() {
                    self.points.pop();
                }
                if button(ui, "Limpiar", Kind::Normal, width).clicked() {
                    self.points.clear();
                }
            });
        });
        gap(ui, 6.);
        studio::copy(ui, "Flechas para mover el cursor. Intro para añadir.");
    }

    pub(super) fn feedback(&self, ui: &mut Ui) {
        match self.selected() {
            Ok(area) => {
                let info = if self.polygon {
                    format!("  ·  {area}")
                } else {
                    String::new()
                };
                ui.label(
                    egui::RichText::new(format!(
                        "{}   {}{info}",
                        t("Franjas previstas"),
                        area.rows()
                    ))
                    .font(medium(FONT_SUB))
                    .color(ICE),
                );
                studio::copy(
                    ui,
                    "La línea discontinua une franjas. No cuenta como barrido.",
                );
            }
            Err(error) => {
                let text = match error {
                    AreaError::VertexCount => "Marca al menos tres vértices.",
                    AreaError::Repeated => "Hay vértices repetidos. Mueve uno o deshaz el último.",
                    AreaError::Crossing => "Los lados se cruzan. Mueve un vértice.",
                    AreaError::Outside => "Marca los vértices dentro de la cuadrícula.",
                    AreaError::TooNarrow => "Zona demasiado estrecha. Separa los vértices.",
                };
                ui.label(
                    egui::RichText::new(t(text))
                        .color(if error == AreaError::VertexCount {
                            ICE
                        } else {
                            RED
                        })
                        .font(medium(FONT_BODY)),
                );
            }
        }
    }

    fn add(&mut self) {
        if self.points.len() < SearchArea::MAX_VERTICES && !self.points.contains(&self.cursor) {
            self.points.push(self.cursor);
        }
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, rect: Rect, origin: Pos2, k: f32, rotation: f64) {
        let p = ui.painter_at(rect);
        let pos = |v: Vertex| {
            let [x, y] = orient(SearchArea::local(v), rotation);
            origin + vec2(x as f32, -(y as f32)) * k
        };
        let [w, h] = SearchArea::GRID;
        let grid = |pt: Pos2| {
            let v = (pt - origin) / k;
            let [x, y] = orient([v.x.into(), -f64::from(v.y)], -rotation);
            [
                (x + 4.5).round().clamp(0., w.into()) as u8,
                (y - 0.5).round().clamp(0., h.into()) as u8,
            ]
        };
        let border = [[0, 0], [w, 0], [w, h], [0, h]].map(pos);
        p.add(Shape::convex_polygon(
            border.to_vec(),
            Color32::from_black_alpha(65),
            Stroke::new(1., Color32::from_white_alpha(120)),
        ));
        for x in 0..=w {
            for y in 0..=h {
                p.circle_filled(pos([x, y]), 1., Color32::from_white_alpha(125));
            }
        }
        let id = ui.make_persistent_id("practice_ring");
        let canvas = ui
            .interact(rect, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        canvas.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                t("Marca los vértices dentro de la cuadrícula."),
            )
        });
        if canvas.clicked() || canvas.drag_started() {
            canvas.request_focus();
        }
        if canvas.drag_started() {
            self.moving = ui.input(|i| i.pointer.press_origin()).and_then(|at| {
                self.points
                    .iter()
                    .enumerate()
                    .map(|(i, &point)| (i, pos(point).distance(at)))
                    .filter(|(_, d)| *d <= TOUCH_MIN / 2.)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
            });
        }
        let pointer = canvas.interact_pointer_pos();
        if canvas.dragged() || canvas.drag_stopped() {
            if let Some(at) = pointer {
                self.cursor = grid(at);
                if let Some(v) = self.moving.and_then(|i| self.points.get_mut(i)) {
                    *v = self.cursor;
                }
            }
        }
        if canvas.drag_stopped() {
            self.moving = None;
        }
        if canvas.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            ui.input_mut(|input| {
                for (key, axis, delta) in [
                    (Key::ArrowLeft, 0, -1),
                    (Key::ArrowRight, 0, 1),
                    (Key::ArrowUp, 1, 1),
                    (Key::ArrowDown, 1, -1),
                ] {
                    if input.consume_key(Modifiers::NONE, key) {
                        self.cursor[axis] = self.cursor[axis]
                            .saturating_add_signed(delta)
                            .min(SearchArea::GRID[axis]);
                    }
                }
            });
            p.rect_stroke(rect, 9., Stroke::new(2., TXT), StrokeKind::Inside);
        }
        if canvas.clicked_by(egui::PointerButton::Primary) {
            if let Some(at) = pointer {
                let snapped = grid(at);
                if pos(snapped).distance(at) <= k.max(TOUCH_MIN / 2.) {
                    self.cursor = snapped;
                    self.add();
                }
            }
        } else if canvas.clicked() {
            self.add();
        }
        let pts: Vec<_> = self.points.iter().copied().map(pos).collect();
        let color = if pts.len() < 3 || self.selected().is_ok() {
            TXT
        } else {
            RED
        };
        if pts.len() >= 2 {
            for s in [Stroke::new(5., INK), Stroke::new(2., color)] {
                p.add(if pts.len() > 2 {
                    Shape::closed_line(pts.clone(), s)
                } else {
                    Shape::line(pts.clone(), s)
                });
            }
        }
        for &pt in &pts {
            p.circle(pt, 5., color, Stroke::new(1.5, INK));
        }
        if canvas.has_focus() {
            p.circle_stroke(pos(self.cursor), 9., Stroke::new(4., INK));
            p.circle_stroke(pos(self.cursor), 9., Stroke::new(2., ICE));
        }
    }
}

#[test]
fn polygon_click_drag_and_keyboard_use_the_same_grid_at_any_heading() {
    use egui::{Event, PointerButton, RawInput};
    for rotation in [0., std::f64::consts::FRAC_PI_2, -0.77] {
        let ctx = egui::Context::default();
        let mut draft = Draft::from(SearchArea::FULL);
        draft.polygon = true;
        let origin = Pos2::new(280., 280.);
        let at = |point| {
            let [x, y] = orient(SearchArea::local(point), rotation);
            origin + vec2(x as f32, -(y as f32)) * 10.
        };
        let mut render = |events: Vec<Event>| {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(560., 560.));
            let mut out = ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    draft.draw(ui, rect, origin, 10., rotation);
                },
            );
            out.textures_delta.clear();
            draft.points.clone()
        };
        let click = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let key = |key| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .to_vec()
        };
        render(vec![]);
        for v in [[0, 0], [9, 0], [9, 16]] {
            render(click(at(v), true));
            render(click(at(v), false));
        }
        assert_eq!(render(vec![]), [[0, 0], [9, 0], [9, 16]]);
        render(click(at([9, 16]), true));
        render(vec![Event::PointerMoved(at([9, 10]))]);
        assert_eq!(render(click(at([9, 8]), false)), [[0, 0], [9, 0], [9, 8]]);
        for _ in 0..10 {
            render(key(Key::ArrowLeft));
        }
        assert_eq!(render(key(Key::Enter)), [[0, 0], [9, 0], [9, 8], [0, 8]]);
        assert_eq!(draft.selected().unwrap().square_metres(), 72.);
    }
}
