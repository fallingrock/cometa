use crate::i18n::t;
use crate::studio::{self, button, compact, gap};
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::demo_guide::{orient, preview, SearchArea, Task};
use egui::{vec2, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Prepare(Task),
    Example,
    Vision,
    Store,
    Review,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Observation {
    NeedsModel,
    Off,
    NoFrame,
    Waiting,
    Error,
    Live(usize),
}

impl Observation {
    fn label(self) -> &'static str {
        match self {
            Self::NeedsModel => "Falta un modelo",
            Self::Off => "Desactivada",
            Self::NoFrame => "Sin vídeo",
            Self::Waiting => "Sin muestra reciente",
            Self::Error => "Revisar modelo",
            Self::Live(_) => "Activa",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Offline,
    // Only the application can establish this from an existing in-memory demo.
    Simulator {
        recorded: bool,
        start: [f64; 2],
        rotation: f64,
    },
    Connected {
        frame: Option<(egui::TextureId, egui::Vec2)>,
        vision: Observation,
        position: bool,
    },
    Blocked(&'static str),
}

#[derive(Default)]
pub(super) struct Planner {
    pub(super) task: Task,
    pub(super) area: SearchArea,
    ortho: Option<std::thread::JoinHandle<Option<(egui::ColorImage, f32)>>>,
    texture: Option<(egui::TextureHandle, f32)>,
    attempted: bool,
}

impl Planner {
    pub(super) fn load(&mut self, ui: &Ui) {
        if !self.attempted {
            self.attempted = true;
            let ctx = ui.ctx().clone();
            self.ortho = std::thread::Builder::new()
                .name("mission-overview".into())
                .spawn(move || {
                    let (rgb, size, span) = cometa_core::demo_ortho::mission_overview()?;
                    let overview = egui::ColorImage::from_rgb([size, size], &rgb);
                    ctx.request_repaint();
                    Some((overview, span as f32))
                })
                .ok();
        }
        if let Some(worker) = self.ortho.take_if(|w| w.is_finished()) {
            if let Ok(Some((img, span))) = worker.join() {
                let handle = (
                    ui.ctx()
                        .load_texture("simulator-overview", img, egui::TextureOptions::LINEAR),
                    span,
                );
                ui.data_mut(|d| d.insert_temp(egui::Id::unique("demo-ortho"), handle.clone()));
                self.texture = Some(handle);
            }
        }
        if self.ortho.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, source: Source) -> Option<Action> {
        if let Source::Connected {
            frame,
            vision,
            position,
        } = source
        {
            return observe(ui, frame, vision, position);
        }
        self.load(ui);
        let mut action = None;
        let small = compact(ui);
        let (title, desc, icon) = match source {
            Source::Blocked(reason) => ("Autopilot", reason, "Simulación local"),
            _ => (
                "Autopilot",
                "Elige una maniobra y confírmala en el visor. No hace falta conectar un dron.",
                "Simulación local",
            ),
        };
        studio::heading(ui, title, desc, icon, Tone::Info);
        let h = if small { 260. } else { 356. };
        let tasks = [
            (
                Task::Follow,
                "Sígueme",
                "Sigue la posición de un piloto virtual.",
                "route",
            ),
            (
                Task::Watch,
                "Vigilar",
                "Mantén un punto fijo a la vista.",
                "vision",
            ),
            (
                Task::Search,
                "Buscar",
                "Recorre una zona por franjas.",
                "layers",
            ),
        ];
        studio::columns(ui, 0.46, |ui, left| {
            if !left {
                if self.task == Task::Search {
                    let options = SearchArea::ALL.map(|a| (a.to_string(), a));
                    let item = (ui.available_width() - 2. * ui.spacing().item_spacing.x - 1.) / 3.;
                    if let Some(area) =
                        widgets::segmented_sized(ui, &options, self.area, item, TOUCH_MIN)
                    {
                        self.area = area;
                    }
                    self.plot(ui, h - TOUCH_MIN - SPACE_2, source);
                } else {
                    self.plot(ui, h, source);
                }
                return;
            }
            ui.spacing_mut().item_spacing.y = if small { 8. } else { 10. };
            for (task, label, detail, icon) in tasks {
                let selected = self.task == task;
                let width = ui.available_width();
                let body = ui.painter().layout(
                    t(detail).into(),
                    proportional(if small { FONT_BADGE } else { FONT_BODY }),
                    MUT,
                    (width - 76.).max(60.),
                );
                let row = ((h - 2. * ui.spacing().item_spacing.y) / 3.).max(48. + body.size().y);
                let (r, resp) = ui.allocate_exact_size(vec2(width, row), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        ui.is_enabled(),
                        selected,
                        t(label),
                    )
                });
                let p = ui.painter_at(r);
                let color = if selected { ICE } else { TXT };
                p.rect(
                    r,
                    9.,
                    if selected {
                        ICE_BG
                    } else if resp.hovered() {
                        G3
                    } else {
                        G1
                    },
                    Stroke::new(
                        if resp.has_focus() { 2. } else { 1. },
                        if resp.has_focus() {
                            TXT
                        } else if selected {
                            ICE_LINE
                        } else {
                            G2
                        },
                    ),
                    StrokeKind::Inside,
                );
                let base = r.left_center() + vec2(48., -0.5 * (body.size().y + 25.));
                widgets::icon(&p, icon, base + vec2(-24., 10.), 20., color);
                p.text(
                    base,
                    Align2::LEFT_TOP,
                    t(label),
                    head(if small { FONT_TITLE } else { FONT_LEAD }),
                    color,
                );
                p.galley(base + vec2(0., 25.), body, MUT);
                let dot = r.right_center() - vec2(21., 0.);
                p.circle_stroke(dot, 7., Stroke::new(1.5, if selected { ICE } else { MUT }));
                if selected {
                    p.circle_filled(dot, 3.8, ICE);
                }
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.task = task;
                }
            }
        });
        gap(ui, 18.);
        let (primary, label) = match source {
            Source::Blocked(_) => (None, "Preparar simulación"),
            _ => (Some(Action::Prepare(self.task)), "Preparar simulación"),
        };
        let review = matches!(source, Source::Simulator { recorded: true, .. });
        let width = ui.available_width();
        let col = if width < 620. {
            width
        } else {
            (width - 20.) / 3.
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            ui.spacing_mut().item_spacing = vec2(10., 8.);
            if button(ui, "Ejemplo de recuento", Kind::Normal, col).clicked() {
                action = Some(Action::Example);
            }
            if review {
                if button(ui, "Repetición", Kind::Normal, col).clicked() {
                    action = Some(Action::Review);
                }
            } else if width >= 620. {
                ui.add_space(col + 10.);
            }
            let response = ui
                .add_enabled_ui(primary.is_some(), |ui| {
                    button(ui, label, Kind::Primary, col)
                })
                .inner;
            if response.clicked() {
                action = primary;
            }
        });
        gap(ui, 14.);
        studio::copy(
            ui,
            match self.task {
                Task::Follow => "Si se pierde la referencia, el seguimiento se interrumpe.",
                Task::Watch => "El punto de observación es simulado. No se identifica a personas.",
                Task::Search => "Se mide el recorrido. La simulación no detecta objetos.",
            },
        );
        action
    }

    fn plot(&self, ui: &mut Ui, h: f32, source: Source) {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let search = self.task == Task::Search;
        let label = if search {
            format!("{} · {}", t("Zona de búsqueda"), self.area)
        } else {
            t("Recorrido previsto").into()
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &label));
        let p = ui.painter_at(r);
        p.rect_filled(r, 9., G1);
        let (start, rotation) = match source {
            Source::Simulator {
                start, rotation, ..
            } => (start, rotation),
            _ => ([0.; 2], 0.),
        };
        let mut points = if search {
            self.area.strips().flatten().collect()
        } else {
            preview(self.task)
        };
        for pt in &mut points {
            *pt = orient(*pt, rotation);
        }
        let outline = search.then(|| self.area.corners().map(|pt| orient(pt, rotation)));
        let bounds = points.iter().chain(outline.iter().flatten());
        let min = bounds.clone().fold([0f32; 2], |a, b| {
            [a[0].min(b[0] as f32), a[1].min(b[1] as f32)]
        });
        let max = bounds.fold([0f32; 2], |a, b| {
            [a[0].max(b[0] as f32), a[1].max(b[1] as f32)]
        });
        let k = ((r.height() - 94.) / (max[1] - min[1]).max(24.))
            .min((r.width() - 80.) / (max[0] - min[0]).max(24.));
        let origin = r.center() + vec2(-0.5 * (min[0] + max[0]) * k, 0.5 * (min[1] + max[1]) * k);
        if let Some((tex, span)) = &self.texture {
            let centre = origin - vec2(start[0] as f32, -start[1] as f32) * k;
            let crop = r.intersect(Rect::from_center_size(centre, vec2(span * k, span * k)));
            if crop.is_positive() {
                let uv = |pt: Pos2| Pos2::new(0.5, 0.5) + (pt - centre) / (span * k);
                ui.put(
                    crop,
                    egui::Image::new((tex.id(), crop.size()))
                        .uv(Rect::from_min_max(uv(crop.min), uv(crop.max)))
                        .corner_radius(9.)
                        .tint(Color32::from_gray(155))
                        .sense(Sense::hover()),
                );
            }
        }
        let pos = |v: &[f64; 2]| origin + vec2(v[0] as f32, -v[1] as f32) * k;
        if let Some(outline) = outline {
            p.add(egui::Shape::convex_polygon(
                outline.iter().map(pos).collect(),
                ICE.linear_multiply(0.10),
                Stroke::new(1.5, TXT),
            ));
        }
        let path: Vec<_> = std::iter::once(origin)
            .chain(points.iter().map(pos))
            .collect();
        for (w, color) in [(6., Color32::from_black_alpha(170)), (2.6, ICE)] {
            p.add(egui::Shape::line(path.clone(), Stroke::new(w, color)));
        }
        if let Some(end) = path.last() {
            p.circle_filled(*end, 7., INK);
            p.circle_filled(*end, 4.5, ICE);
            p.circle_stroke(*end, 11., Stroke::new(1.5, ICE));
        }
        p.circle_filled(origin, 12., CHROME);
        p.add(egui::Shape::convex_polygon(
            vec![
                origin + vec2(0., -8.),
                origin + vec2(6., 6.),
                origin + vec2(0., 3.),
                origin + vec2(-6., 6.),
            ],
            TXT,
            Stroke::NONE,
        ));
        let badge = |at: Pos2, label: &str, font: egui::FontId| {
            let text = p.layout_no_wrap(label.into(), font, TXT);
            p.rect_filled(
                Rect::from_min_size(at, text.size() + vec2(16., 10.)),
                5.,
                HUD_PANEL,
            );
            p.galley(at + vec2(8., 5.), text, TXT);
        };
        badge(r.min + vec2(10., 10.), &label, medium(FONT_BADGE));
        badge(
            r.left_bottom() + vec2(10., -32.),
            "PNOA · IGN/CNIG · CC BY 4.0 scne.es",
            proportional(FONT_LABEL),
        );
        let scale = if k > 5. { 5. } else { 10. };
        let at = r.right_bottom() - vec2(17., 17.);
        for (w, c) in [(4., INK), (2., TXT)] {
            p.line_segment([at - vec2(scale * k, 0.), at], Stroke::new(w, c));
        }
        p.text(
            at - vec2(0., 4.),
            Align2::RIGHT_BOTTOM,
            format!("{scale} m"),
            mono_bold(FONT_MONO_DATA),
            TXT,
        );
    }
}

/// A physical source gets instruments and a route to Vision, never the demo
/// map, a fabricated vehicle position or a selectable motion command.
fn observe(
    ui: &mut Ui,
    frame: Option<(egui::TextureId, egui::Vec2)>,
    vision: Observation,
    position: bool,
) -> Option<Action> {
    let help = if frame.is_some() {
        "Vídeo disponible. Abre Visión para configurar avisos sin mover el dron."
    } else {
        "La simulación requiere desconectar el equipo."
    };
    studio::heading(ui, "Autopilot", help, "Solo observación", Tone::Info);
    let mut action = None;
    studio::columns(ui, 0.56, |ui, left| {
        if left {
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(w, w * 9. / 16.), Sense::hover());
            let p = ui.painter_at(r);
            p.rect_filled(r, 8., CHROME);
            if let Some((id, size)) = frame {
                let fit = (r.width() / size.x.max(1.)).min(r.height() / size.y.max(1.));
                p.image(
                    id,
                    Rect::from_center_size(r.center(), size * fit),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                widgets::icon(&p, "camera", r.center() - vec2(0., 18.), 26., MUT);
                p.text(
                    r.center() + vec2(0., 18.),
                    Align2::CENTER_CENTER,
                    t("Sin vídeo"),
                    medium(FONT_BODY),
                    MUT,
                );
            }
            return;
        }
        for (label, state, ok) in [
            (
                "Vídeo",
                if frame.is_some() {
                    "En directo"
                } else {
                    "Sin señal"
                },
                frame.is_some(),
            ),
            (
                "GPS",
                if position {
                    "Posición disponible"
                } else {
                    "Sin datos"
                },
                position,
            ),
            (
                "Visión",
                vision.label(),
                matches!(vision, Observation::Live(_)),
            ),
        ] {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
            let p = ui.painter_at(row);
            p.text(
                row.left_center(),
                Align2::LEFT_CENTER,
                t(label),
                medium(FONT_SUB),
                MUT,
            );
            let font = head(FONT_SUB);
            let width = row.width()
                - ui.painter()
                    .layout_no_wrap(t(label).into(), medium(FONT_SUB), MUT)
                    .size()
                    .x
                - SPACE_3;
            p.text(
                row.right_center(),
                Align2::RIGHT_CENTER,
                elide(ui, t(state), &font, width),
                head(FONT_SUB),
                if ok { GRN } else { TXT },
            );
            p.hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1., G2));
        }
        if let Observation::Live(n) = vision {
            ui.label(
                egui::RichText::new(format!(
                    "{}  {n}",
                    t("Detecciones confirmadas en la imagen")
                ))
                .font(medium(FONT_BODY))
                .color(TXT),
            );
        }
        gap(ui, 14.);
        if vision == Observation::NeedsModel
            && button(ui, "Tienda de modelos", Kind::Primary, ui.available_width()).clicked()
        {
            action = Some(Action::Store);
        }
        if button(
            ui,
            "Abrir Visión",
            if vision == Observation::NeedsModel {
                Kind::Normal
            } else {
                Kind::Primary
            },
            ui.available_width(),
        )
        .clicked()
        {
            action = Some(Action::Vision);
        }
    });
    gap(ui, 16.);
    studio::copy(ui, "Autopilot no envía órdenes al equipo conectado.");
    action
}
