mod drawing;
use crate::i18n::t;
use crate::studio::{self, button, compact, gap};
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::demo_guide::{orient, preview, SearchArea, Task};
use drawing::Draft;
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

#[cfg(debug_assertions)]
pub(crate) fn example_ring() -> SearchArea {
    SearchArea::polygon(&[
        [0, 0],
        [9, 0],
        [9, 16],
        [6, 16],
        [6, 7],
        [3, 7],
        [3, 16],
        [0, 16],
    ])
    .expect("sample ring")
}

enum Edit {
    Pending(Draft),
    Apply(SearchArea),
    Cancel,
}

#[derive(Default)]
pub(super) struct Planner {
    pub(super) task: Task,
    pub(super) area: SearchArea,
    pub(super) editing: Option<Draft>,
    pub(super) in_missions: Option<Draft>,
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
        if matches!(source, Source::Connected { .. } | Source::Blocked(_)) {
            self.editing = None;
        }
        if let Source::Connected {
            frame,
            vision,
            position,
        } = source
        {
            return observe(ui, frame, vision, position);
        }
        self.load(ui);
        if let Some(area) = self.editing.take() {
            match ui
                .push_id("area_editor", |ui| self.edit_area(ui, area, source, false))
                .inner
            {
                Edit::Pending(area) => self.editing = Some(area),
                Edit::Apply(area) => self.area = area,
                Edit::Cancel => {}
            }
            return None;
        }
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
        studio::heading_tag(
            ui,
            title,
            desc,
            icon,
            Tone::Info,
            Some(("BETA", Tone::Warn)),
        );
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
                    self.plot(ui, h - TOUCH_MIN - SPACE_2, source, None);
                } else {
                    self.plot(ui, h, source, None);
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
        let resize = self.task == Task::Search && !matches!(source, Source::Blocked(_));
        let col = if width < 620. {
            width
        } else if review && resize {
            (width - 31.) / 4.
        } else {
            (width - 20.) / 3.
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            ui.spacing_mut().item_spacing = vec2(10., 8.);
            if button(ui, "Ejemplo de recuento", Kind::Normal, col).clicked() {
                action = Some(Action::Example);
            }
            if resize && button(ui, "Ajustar zona", Kind::Normal, col).clicked() {
                self.editing = Some(self.area.into());
            }
            if review {
                if button(ui, "Repetición", Kind::Normal, col).clicked() {
                    action = Some(Action::Review);
                }
            } else if width >= 620. && !resize {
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

    /// F4 and F10 share the map, never an unapplied draft. Return true
    /// solely for a deliberate handoff to the F10 preview.
    pub(super) fn missions_editor(&mut self, ui: &mut Ui, source: Source) -> bool {
        let Some(draft) = self.in_missions.take() else {
            return false;
        };
        if !matches!(
            source,
            Source::Offline
                | Source::Simulator {
                    recorded: false,
                    ..
                }
        ) {
            return false;
        }
        self.load(ui);
        match self.edit_area(ui, draft, source, true) {
            Edit::Pending(d) => self.in_missions = Some(d),
            Edit::Cancel => {}
            Edit::Apply(area) => {
                self.editing = None;
                self.task = Task::Search;
                self.area = area;
                return true;
            }
        }
        false
    }

    fn edit_area(&self, ui: &mut Ui, mut draft: Draft, source: Source, workspace: bool) -> Edit {
        let small = compact(ui);
        let full = workspace && ui.available_width() >= 700.;
        let instructions = if draft.polygon {
            "Marca de 3 a 8 vértices en orden. Arrástralos para ajustar la zona."
        } else {
            "Arrastra el punto blanco o usa los botones. La zona empieza delante del dron virtual."
        };
        let start = ui.cursor().top();
        if !full {
            studio::heading(
                ui,
                "Zona de búsqueda",
                instructions,
                "Simulación local",
                Tone::Info,
            );
        }
        let plot_height = if full {
            (ui.clip_rect().height() - (ui.cursor().top() - start) - 12.).clamp(330., 760.)
        } else if small {
            330.
        } else {
            440.
        };
        let mut apply = false;
        let mut cancel = false;
        studio::columns(ui, if full { 0.69 } else { 0.65 }, |ui, map| {
            if map {
                self.plot(ui, plot_height, source, Some(&mut draft));
                return;
            }
            ui.spacing_mut().item_spacing = vec2(8., 6.);
            if full {
                ui.label(
                    egui::RichText::new(t("Zona de búsqueda"))
                        .font(head(FONT_KPI))
                        .color(TXT),
                );
                widgets::chip(ui, "Simulación local", Tone::Info, 24., medium(FONT_LABEL));
                ui.label(
                    egui::RichText::new(t(instructions))
                        .font(proportional(FONT_SUB))
                        .color(MUT),
                );
                ui.add_space(SPACE_1);
            }
            let width = (ui.available_width() - 9.) / 2.;
            if let Some(polygon) = widgets::segmented_sized(
                ui,
                &[("Rectángulo".into(), false), ("Polígono".into(), true)],
                draft.polygon,
                width,
                TOUCH_MIN,
            ) {
                draft.polygon = polygon;
            }
            if draft.polygon {
                draft.controls(ui, width);
            } else {
                let mut area = draft.rectangle;
                for (horizontal, label) in [(true, "Ancho de zona"), (false, "Fondo de zona")] {
                    let (w, h) = area.dimensions();
                    ui.label(
                        egui::RichText::new(t(label))
                            .font(medium(FONT_BODY))
                            .color(TXT),
                    );
                    let step = |delta: f64| {
                        if horizontal {
                            area.resized(w as f64 + delta, h as f64)
                        } else {
                            area.resized(w as f64, h as f64 + delta * 4.)
                        }
                    };
                    let (less, more) = (step(-1.), step(1.));
                    ui.horizontal(|ui| {
                        let width = ui.available_width() - 2. * TOUCH_MIN - 17.;
                        let control = |ui: &mut Ui, name: &str, enabled: bool| {
                            let resp = widgets::touch(
                                ui,
                                vec2(TOUCH_MIN, TOUCH_MIN),
                                name,
                                "",
                                Kind::Normal,
                                FONT_LEAD,
                                0.,
                                enabled,
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    enabled,
                                    format!("{} {name}", t(label)),
                                )
                            });
                            resp.clicked()
                        };
                        if control(ui, "−", less != area) {
                            area = less;
                        }
                        let (r, _) = ui.allocate_exact_size(vec2(width, TOUCH_MIN), Sense::hover());
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            format!("{} m", if horizontal { w } else { h }),
                            mono_bold(FONT_TITLE),
                            TXT,
                        );
                        if control(ui, "+", more != area) {
                            area = more;
                        }
                    });
                }
                draft.rectangle = area;
            }
            ui.separator();
            draft.feedback(ui);
            gap(ui, 6.);
            ui.horizontal(|ui| {
                cancel = button(ui, "Cancelar", Kind::Normal, width).clicked();
                apply = ui
                    .add_enabled_ui(draft.selected().is_ok(), |ui| {
                        button(ui, "Aplicar", Kind::Primary, width)
                    })
                    .inner
                    .clicked();
            });
        });
        if apply {
            if let Ok(area) = draft.selected() {
                return Edit::Apply(area);
            }
        }
        if cancel {
            Edit::Cancel
        } else {
            Edit::Pending(draft)
        }
    }

    fn plot(&self, ui: &mut Ui, h: f32, source: Source, mut edit: Option<&mut Draft>) {
        let area = edit
            .as_ref()
            .map_or(Some(self.area), |draft| draft.selected().ok());
        let drawing = edit.as_ref().is_some_and(|d| d.polygon);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let search = edit.is_some() || self.task == Task::Search;
        let label = if search {
            area.map_or_else(
                || t("Polígono").to_owned(),
                |area| format!("{} · {}", t("Zona de búsqueda"), area),
            )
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
            area.into_iter()
                .flat_map(SearchArea::strips)
                .flatten()
                .collect()
        } else {
            preview(self.task)
        };
        for pt in &mut points {
            *pt = orient(*pt, rotation);
        }
        let outline = area.filter(|_| search).map(|a| {
            a.outline()
                .into_iter()
                .map(|pt| orient(pt, rotation))
                .collect::<Vec<_>>()
        });
        // Keep the transform fixed during editing, even if a ring is invalid.
        let full = SearchArea::FULL.corners().map(|pt| orient(pt, rotation));
        let extent = if edit.is_some() {
            &full[..]
        } else {
            outline.as_deref().unwrap_or_default()
        };
        let bounds = points.iter().chain(extent);
        let min = bounds.clone().fold([0f32; 2], |a, b| {
            [a[0].min(b[0] as f32), a[1].min(b[1] as f32)]
        });
        let max = bounds.fold([0f32; 2], |a, b| {
            [a[0].max(b[0] as f32), a[1].max(b[1] as f32)]
        });
        let span = if search && (drawing || edit.is_none()) {
            10.
        } else {
            24.
        };
        let k = ((r.height() - 94.) / (max[1] - min[1]).max(span))
            .min((r.width() - 80.) / (max[0] - min[0]).max(span));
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
        if let Some(draft) = edit.as_deref_mut().filter(|d| d.polygon) {
            draft.draw(ui, r, origin, k, rotation);
        } else if let Some(outline) = &outline {
            // A concave outline cannot be filled with a convex fan.
            let line = outline.iter().map(pos).collect();
            p.add(if area.is_some_and(|a| a.vertices().is_some()) {
                egui::Shape::closed_line(line, Stroke::new(1.5, TXT))
            } else {
                egui::Shape::convex_polygon(line, ICE.linear_multiply(0.20), Stroke::new(1.5, TXT))
            });
        }
        let path: Vec<_> = std::iter::once(origin)
            .chain(points.iter().map(pos))
            .collect();
        for (w, color) in [(5., Color32::from_black_alpha(180)), (2.4, ICE)] {
            if search {
                for (i, pair) in path.windows(2).enumerate() {
                    if i % 2 == 0 {
                        p.extend(egui::Shape::dashed_line(
                            pair,
                            Stroke::new(w * 0.75, if color == ICE { TXT } else { color }),
                            4.,
                            3.,
                        ));
                    } else {
                        p.line_segment([pair[0], pair[1]], Stroke::new(w, color));
                        let sweep = pair[1] - pair[0];
                        if sweep.length() > 44. {
                            let mid = pair[0] + sweep * 0.5;
                            let along = sweep.normalized() * 6.;
                            let across = along.rot90();
                            p.add(egui::Shape::line(
                                vec![mid - along + across, mid + along, mid - along - across],
                                Stroke::new(w, color),
                            ));
                        }
                    }
                }
            } else {
                p.add(egui::Shape::line(path.clone(), Stroke::new(w, color)));
            }
        }
        if let Some(end) = path.last().filter(|_| !drawing && path.len() > 1) {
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
        if let (Some(draft), Some(outline)) = (edit.filter(|d| !d.polygon), outline) {
            let area = draft.rectangle;
            let at = pos(&outline[2]);
            let id = ui.make_persistent_id("practice_resize");
            let grab = ui
                .interact(
                    Rect::from_center_size(at, vec2(TOUCH_MIN, TOUCH_MIN)),
                    id,
                    Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::Grab);
            if grab.dragged() || grab.drag_stopped() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if let Some((pointer, first)) =
                    ui.input(|i| i.pointer.interact_pos().zip(i.pointer.press_origin()))
                {
                    let original = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || area));
                    let delta = (pointer - first) / k;
                    let [x, y] = orient([delta.x as f64, -delta.y as f64], -rotation);
                    let (w, h) = original.dimensions();
                    draft.rectangle = area.resized(w as f64 + 2. * x, h as f64 + y);
                }
            } else {
                ui.data_mut(|d| d.remove::<SearchArea>(id));
            }
            p.circle(
                at,
                if grab.hovered() || grab.dragged() {
                    10.
                } else {
                    8.
                },
                TXT,
                Stroke::new(2., INK),
            );
        }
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
        let scale = if k > 17. {
            2.
        } else if k > 5. {
            5.
        } else {
            10.
        };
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
    studio::heading_tag(
        ui,
        "Autopilot",
        help,
        "Solo observación",
        Tone::Info,
        Some(("BETA", Tone::Warn)),
    );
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

#[test]
fn dragging_the_corner_resizes_in_local_space_even_when_turned() {
    use egui::{Event, Modifiers, PointerButton, RawInput, Shape};
    for rotation in [0., std::f64::consts::FRAC_PI_2, -0.5] {
        let planner = Planner {
            task: Task::Search,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut draft = Draft::from(SearchArea::FULL);
        let mut render = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 400.))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                planner.plot(
                    ui,
                    334.,
                    Source::Simulator {
                        recorded: false,
                        start: [7., -4.],
                        rotation,
                    },
                    Some(&mut draft),
                );
            });
            out.textures_delta.clear();
            let handle = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Circle(c) if c.fill == TXT && c.radius >= 8. => Some(c.center),
                    _ => None,
                })
                .expect("visible resize handle");
            (handle, draft.rectangle)
        };
        let (at, _) = render(vec![]);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        render(vec![Event::PointerMoved(at), button(at, true)]);
        let step = |f: f32| {
            let [x, y] = orient([-2., -8.], rotation);
            at + vec2(x as f32, -(y as f32)) * 10. * f
        };
        render(vec![Event::PointerMoved(step(0.5))]);
        let (_, area) = render(vec![Event::PointerMoved(step(1.))]);
        assert_eq!(area.dimensions(), (5, 12), "{rotation}");
        let (_, saved) = render(vec![button(step(1.), false)]);
        assert_eq!(saved, area);
        assert_eq!(planner.area, SearchArea::FULL);
    }
}
