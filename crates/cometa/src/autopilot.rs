//! Local mission planner and independent observation examples. A request to
//! rehearse opens a second confirmation in the simulator, never a flight driver.
mod planner;
use crate::grafito::typography as face;
use crate::i18n::t;
use crate::studio::*;
use crate::theme::*;
use crate::widgets::Kind;
use egui::{vec2, Align2, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
#[cfg(debug_assertions)]
pub(crate) use planner::example_ring;
pub(crate) use planner::{Action, Observation, Source};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Mission,
    Voice,
    Vision,
    Memory,
    Limits,
}

const PAGES: [(&str, Page); 5] = [
    ("Misión", Page::Mission),
    ("Voz y lenguaje", Page::Voice),
    ("Visión y seguimiento", Page::Vision),
    ("Memoria", Page::Memory),
    ("Límites", Page::Limits),
];

#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Mission {
    target: usize,
    unit: usize,
    direction: usize,
    quiet: bool,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Voice {
    source: usize,
    speech: usize,
    commands: usize,
    ambiguous: usize,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Vision {
    detector: usize,
    size: usize,
    tracking: usize,
    appearance: bool,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Memory {
    images: usize,
    retention: usize,
    hide_gaps: bool,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Limits {
    rehearsal: bool,
    missing: usize,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Profile {
    mission: Mission,
    voice: Voice,
    vision: Vision,
    memory: Memory,
    limits: Limits,
}

impl Profile {
    fn copy_page(&mut self, source: &Self, page: Page) {
        match page {
            Page::Mission => self.mission = source.mission,
            Page::Voice => self.voice = source.voice,
            Page::Vision => self.vision = source.vision,
            Page::Memory => self.memory = source.memory,
            Page::Limits => self.limits = source.limits,
        }
    }

    fn differs(&self, source: &Self, page: Page) -> bool {
        let mut current = *self;
        current.copy_page(source, page);
        current != *self
    }
}

#[derive(Default)]
pub struct Autopilot {
    planner: planner::Planner,
    example_open: bool,
    page: Page,
    draft: Profile,
    applied: Profile,
    saved: bool,
    review: bool,
    example: usize,
    scroll_home: bool,
    focus_back: bool,
}

impl Autopilot {
    #[cfg(debug_assertions)]
    pub(crate) fn preview(&mut self, panel: &str) {
        self.page = match panel {
            "ap-polygon" | "ap-polygon-preview" => {
                let area = planner::example_ring();
                self.resize_area(area);
                if panel == "ap-polygon-preview" {
                    self.planner.area = area;
                    self.planner.editing = None;
                }
                Page::Mission
            }
            "ap-area" => {
                self.resize_area(cometa_core::demo_guide::SearchArea::FULL);
                Page::Mission
            }
            "ap-search" => {
                self.planner.task = cometa_core::demo_guide::Task::Search;
                Page::Mission
            }
            "ap-voice" => Page::Voice,
            "ap-vision" => Page::Vision,
            "ap-memory" => Page::Memory,
            "ap-limits" => Page::Limits,
            "ap-evidence" | "ap-discard" => {
                self.review = true;
                self.example_open = true;
                self.example = usize::from(panel == "ap-discard");
                Page::Mission
            }
            _ => return,
        };
    }

    pub fn tabs(&mut self, ui: &mut Ui) -> bool {
        if let Some(page) = crate::menu::tabs(ui, &PAGES, self.page) {
            if page == self.page {
                return false;
            }
            self.review = false;
            self.focus_back = false;
            self.planner.editing = None;
            self.page = page;
            self.example_open = false;
            self.saved = false;
            return true;
        }
        false
    }

    pub(crate) fn preload_map(&mut self, ui: &Ui) {
        self.planner.load(ui);
    }

    pub(crate) fn set_missions_editor(&mut self, open: bool) {
        if !open {
            self.planner.in_missions = None;
        } else if self.planner.in_missions.is_none() {
            self.planner.in_missions = Some(self.planner.area.into());
        }
    }

    pub(crate) fn editing_in_missions(&self) -> bool {
        self.planner.in_missions.is_some()
    }

    pub(crate) fn missions_editor(&mut self, ui: &mut Ui, source: Source) -> bool {
        if self.planner.missions_editor(ui, source) {
            self.page = Page::Mission;
            self.review = false;
            self.example_open = false;
            self.scroll_home = true;
            return true;
        }
        false
    }

    pub(crate) fn resize_area(&mut self, area: cometa_core::demo_guide::SearchArea) {
        self.page = Page::Mission;
        self.review = false;
        self.example_open = false;
        self.scroll_home = true;
        self.planner.task = cometa_core::demo_guide::Task::Search;
        self.planner.editing = Some(area.into());
    }

    pub(crate) fn search_area(&self) -> cometa_core::demo_guide::SearchArea {
        self.planner.area
    }

    pub(crate) fn workspace(&mut self, ui: &mut Ui, source: Source) -> Option<Action> {
        if self.scroll_home {
            ui.scroll_to_cursor(Some(egui::Align::Min));
            self.scroll_home = false;
        }
        if self.page == Page::Mission && !self.example_open && !self.review {
            let action = self.planner.show(ui, source);
            if action == Some(Action::Example) {
                self.example_open = true;
                self.scroll_home = true;
                return None;
            }
            return action;
        }
        if self.page == Page::Mission && !self.review {
            if button(ui, "Volver a la misión", Kind::Ghost, 216.).clicked() {
                self.example_open = false;
            }
            gap(ui, 8.);
        }
        self.show(ui);
        None
    }

    fn show(&mut self, ui: &mut Ui) {
        if self.review {
            self.evidence(ui);
            return;
        }
        let (title, help) = match self.page {
            Page::Mission => (
                "Autopilot",
                "Prepara un recuento de ejemplo. El dron sigue bajo control manual.",
            ),
            Page::Voice => (
                "Voz y lenguaje",
                "Elige cómo interpretar órdenes. El micrófono permanece apagado.",
            ),
            Page::Vision => (
                "Visión y seguimiento",
                "Compara perfiles de ejemplo sin descargar ni ejecutar modelos.",
            ),
            Page::Memory => (
                "Memoria",
                "Ensaya una política de archivo sin guardar imágenes ni cambiar tus datos.",
            ),
            Page::Limits => (
                "Límites de Autopilot",
                "El piloto conserva el control. Estos ajustes solo describen el ensayo.",
            ),
        };
        let tag = (self.page == Page::Mission).then_some(("BETA", Tone::Warn));
        heading_tag(ui, title, help, "Simulación local", Tone::Info, tag);
        ui.push_id(("autopilot", self.page as u8), |ui| {
            columns(ui, 0.5, |ui,left| {
                let image = self.page == Page::Mission && !left;
                panel(ui,426.,if image {0} else {inset(ui)},|ui| match self.page {
                    Page::Mission if left => self.draft.mission.show(ui),
                    Page::Mission => {
                        diagram(ui,0);
                        egui::Frame::new().inner_margin(if compact(ui) {12} else {20}).show(ui,|ui|{
                            copy(ui,"Ejemplo fijo. Cuenta los coches que cruzan la línea y excluye las furgonetas.");
                            gap(ui,16.);
                            self.review_link(ui);
                        });
                    }
                    Page::Voice => self.draft.voice.show(ui,left),
                    Page::Vision => self.draft.vision.show(ui,left),
                    Page::Memory => {
                        self.draft.memory.show(ui,left);
                        if !left {
                            gap(ui,28.);
                            self.review_link(ui);
                        }
                    }
                    Page::Limits => self.draft.limits.show(ui,left),
                });
            });
        });
        gap(ui, 24.);
        let pending = self.draft.differs(&self.applied, self.page);
        let (status, color) = if pending {
            ("Cambios sin aplicar en esta pestaña", ICE)
        } else if self.saved {
            ("Ajustes aplicados a esta sesión de ejemplo", GRN)
        } else {
            ("Ejemplo de recuento", MUT)
        };
        match actions(
            ui,
            status,
            color,
            &[
                ("Restablecer", Kind::Normal),
                ("Aplicar cambios", Kind::Primary),
            ],
        ) {
            Some(0) => {
                self.draft.copy_page(&Profile::default(), self.page);
                self.saved = false;
            }
            Some(1) => {
                self.applied.copy_page(&self.draft, self.page);
                self.saved = true;
            }
            _ => {}
        }
    }

    fn review_link(&mut self, ui: &mut Ui) {
        let review = button(
            ui,
            "Revisar el cruce de ejemplo",
            Kind::Normal,
            ui.available_width(),
        );
        if std::mem::take(&mut self.focus_back) {
            review.request_focus();
        }
        if review.clicked() {
            self.focus_back = keyboard_activation(ui);
            self.review = true;
            self.scroll_home = true;
        }
    }

    fn evidence(&mut self, ui: &mut Ui) {
        heading(
            ui,
            "Revisión del cruce",
            "Toma 339 · Esquema de ejemplo. El recuento es independiente de los ajustes.",
            "Simulación local",
            Tone::Info,
        );
        columns(ui, 0.598, |ui, left| {
            if left {
                panel(ui, 0., 0, |ui| diagram(ui, self.example));
                gap(ui, 16.);
                panel(ui, 106., 16, |ui| {
                    ui.label(
                        RichText::new(t("Acumulado en el fotograma 57"))
                            .font(head(face::UI15_SEMI_BOLD.size))
                            .color(TXT),
                    );
                    gap(ui, 10.);
                    ui.columns(3, |columns| {
                        for (col, (count, label, fg)) in columns.iter_mut().zip([
                            ("4", "Contados", GRN),
                            ("1", "Descartados", TXT),
                            ("0", "Pendientes", TXT),
                        ]) {
                            col.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(count)
                                        .font(mono_bold(face::DATA22_BOLD.size))
                                        .color(fg),
                                );
                                copy(ui, label);
                            });
                        }
                    });
                });
            } else {
                panel(ui, 426., inset(ui), |ui| {
                    segments(
                        ui,
                        "Pista de ejemplo",
                        &mut self.example,
                        &["Coche · 20", "Furgoneta · 07"],
                    );
                    gap(ui, 26.);
                    let (msg, detail, color) = if self.example == 0 {
                        ("Contado","El coche 20 cruza la línea en el fotograma 57. Es el cuarto coche registrado.",GRN)
                    } else {
                        ("Descartado","La pista 07 es una furgoneta. El fotograma 54 permite distinguirla. La regla de ejemplo la excluye.",RED)
                    };
                    ui.label(RichText::new(t(msg)).font(head(FONT_H1)).color(color));
                    gap(ui, 10.);
                    copy(ui, detail);
                    gap(ui, 26.);
                    note(ui, "Regla del ejemplo", "Coches sin furgonetas");
                });
            }
        });
        gap(ui, 20.);
        if focused_actions(
            ui,
            "DJI Neo · Vuelo manual",
            MUT,
            &[("Volver a los ajustes", Kind::Normal)],
            std::mem::take(&mut self.focus_back).then_some(0),
        )
        .is_some()
        {
            self.review = false;
            self.focus_back = keyboard_activation(ui);
            self.scroll_home = true;
        }
    }
}

impl Mission {
    fn show(&mut self, ui: &mut Ui) {
        group(ui, "settings", "Reglas de observación");
        select(
            ui,
            "Qué buscar",
            &mut self.target,
            &[
                "Coches sin furgonetas",
                "Coches y furgonetas",
                "Bicicletas",
                "Personas",
                "Animales",
            ],
        );
        gap(ui, 16.);
        segments(
            ui,
            "Unidad de recuento",
            &mut self.unit,
            &["Cruces", "Objetos únicos"],
        );
        gap(ui, 16.);
        ui.add_enabled_ui(self.unit == 0, |ui| {
            select(
                ui,
                "Sentido del cruce",
                &mut self.direction,
                &[
                    "Ambos sentidos",
                    "Hacia la flecha",
                    "En sentido contrario a la flecha",
                ],
            );
        });
        gap(ui, 16.);
        let mut warn = !self.quiet;
        switch(
            ui,
            "Avisar si hay dudas",
            "Los casos dudosos quedan fuera del total.",
            &mut warn,
        );
        self.quiet = !warn;
    }
}

impl Voice {
    fn show(&mut self, ui: &mut Ui, left: bool) {
        if left {
            group(ui, "sound", "Entrada de órdenes");
            gap(ui, 8.);
            segments(
                ui,
                "Modo de entrada",
                &mut self.source,
                &["Pulsar para hablar", "Solo texto"],
            );
            gap(ui, 24.);
            ui.add_enabled_ui(self.source == 0, |ui| {
                select(
                    ui,
                    "Reconocimiento de voz",
                    &mut self.speech,
                    &[
                        "Whisper base",
                        "Moonshine Tiny · ES",
                        "Moonshine Small · ES",
                    ],
                );
            });
            gap(ui, 32.);
            note(
                ui,
                "Micrófono en reposo",
                "Este ensayo solo configura la entrada. No escucha ni graba.",
            );
        } else {
            group(ui, "chat", "Interpretación");
            gap(ui, 8.);
            select(
                ui,
                "Órdenes habituales",
                &mut self.commands,
                &["Reglas locales", "Reglas y consulta al modelo local"],
            );
            gap(ui, 24.);
            select(
                ui,
                "Preguntas y órdenes ambiguas",
                &mut self.ambiguous,
                &["Qwen3-VL-2B · Bajo demanda", "Pedir aclaración al piloto"],
            );
            gap(ui, 32.);
            note(
                ui,
                "¿Hacia dónde está la plaza?",
                "Ejemplo de una pregunta para confirmar el sentido del cruce.",
            );
        }
    }
}

impl Vision {
    fn show(&mut self, ui: &mut Ui, left: bool) {
        if left {
            group(ui, "vision", "Detección");
            gap(ui, 8.);
            select(
                ui,
                "Modelo de detección",
                &mut self.detector,
                &["YOLO26n · ONNX", "YOLO26s · ONNX"],
            );
            gap(ui, 24.);
            segments(
                ui,
                "Resolución de entrada",
                &mut self.size,
                &["640 px", "960 px", "1280 px"],
            );
            gap(ui, 32.);
            note(
                ui,
                "Objetos pequeños",
                "Más resolución puede revelar detalles y aumentar el tiempo de proceso.",
            );
        } else {
            group(ui, "route", "Seguimiento");
            gap(ui, 8.);
            segments(
                ui,
                "Algoritmo de seguimiento",
                &mut self.tracking,
                &["BoT-SORT", "ByteTrack"],
            );
            gap(ui, 36.);
            switch(
                ui,
                "Reidentificación visual",
                "Comparar la apariencia al recuperar una pista.",
                &mut self.appearance,
            );
            gap(ui, 46.);
            note(
                ui,
                "Evitar duplicados",
                "Una coincidencia dudosa queda pendiente de revisión.",
            );
        }
    }
}

impl Memory {
    fn show(&mut self, ui: &mut Ui, left: bool) {
        if left {
            group(ui, "layers", "Archivo local");
            gap(ui, 8.);
            select(
                ui,
                "Imágenes que se guardan",
                &mut self.images,
                &[
                    "Cada cruce, incluidos los descartes",
                    "Solo casos dudosos",
                    "Sin imágenes",
                ],
            );
            gap(ui, 24.);
            select(
                ui,
                "Conservar el registro",
                &mut self.retention,
                &[
                    "Hasta que lo borre",
                    "7 días",
                    "30 días",
                    "Durante la sesión",
                ],
            );
            gap(ui, 32.);
            note(
                ui,
                "Política de ejemplo",
                "La carpeta de vuelos y los registros reales quedan intactos.",
            );
        } else {
            group(ui, "clock", "Revisión");
            gap(ui, 8.);
            let mut mark = !self.hide_gaps;
            switch(
                ui,
                "Marcar intervalos sin observación",
                "Distinguir huecos de recuentos a cero.",
                &mut mark,
            );
            self.hide_gaps = !mark;
            gap(ui, 32.);
            note(
                ui,
                "Conservar las correcciones",
                "La propuesta conserva la regla original junto a cada corrección.",
            );
        }
    }
}

impl Limits {
    fn show(&mut self, ui: &mut Ui, left: bool) {
        if left {
            group(ui, "pad", "DJI Neo · Vuelo manual");
            for (title, detail) in [
                (
                    "Solo observación",
                    "El mando permanece en manos del piloto.",
                ),
                (
                    "Pausa por pérdida de referencia",
                    "Si desaparece la línea, la propuesta pausa el recuento.",
                ),
                (
                    "Cancelar en cualquier momento",
                    "La decisión del piloto tiene prioridad.",
                ),
            ] {
                gap(ui, 16.);
                ui.label(RichText::new(t(title)).font(head(FONT_TITLE)).color(TXT));
                gap(ui, 7.);
                copy(ui, detail);
                gap(ui, 14.);
            }
        } else {
            group(ui, "video", "Simulador");
            gap(ui, 16.);
            switch(
                ui,
                "Ensayar navegación autónoma",
                "Preferencia de ejemplo. No activa el pilotaje.",
                &mut self.rehearsal,
            );
            gap(ui, 36.);
            select(
                ui,
                "Si falta una vista de la inspección",
                &mut self.missing,
                &["Marcar como parcial", "Pedir otra vista al piloto"],
            );
            gap(ui, 32.);
            note(
                ui,
                "Inspección de una bicicleta",
                "Si una rueda está oculta, falta una vista.",
            );
        }
    }
}

/// A schematic, not a crop of the private VisDrone evaluation frames.
fn diagram(ui: &mut Ui, selected: usize) {
    let width = ui.available_width();
    let (r, response) = ui.allocate_exact_size(vec2(width, width * 9. / 16.), Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Image,
            true,
            t("Esquema de un coche y una furgoneta en un cruce"),
        )
    });
    let p = ui.painter_at(r);
    let at = |x: f32, y: f32| r.min + vec2(r.width() * x, r.height() * y);
    p.rect_filled(r, RADIUS_PANEL, CHROME);
    p.rect_filled(Rect::from_min_max(at(0.13, 0.), at(0.87, 1.)), 0., G3);
    for x in [0.16, 0.84] {
        p.line_segment([at(x, 0.), at(x, 1.)], Stroke::new(1.5, EDGE));
    }
    for i in 0..10 {
        let y = i as f32 * 0.1;
        p.line_segment([at(0.5, y), at(0.5, y + 0.045)], Stroke::new(2., LINE));
    }
    for i in 0..18 {
        let x = 0.17 + i as f32 * 0.037;
        p.rect_filled(
            Rect::from_min_max(at(x, 0.63), at(x + 0.022, 0.74)),
            0.,
            EDGE,
        );
    }
    p.line_segment([at(0.07, 0.6), at(0.93, 0.6)], Stroke::new(2., ICE));
    for x in [0.07, 0.93] {
        p.circle_filled(at(x, 0.6), 4., ICE);
    }
    for (i, (x, y, len, label)) in [(0.67, 0.53, 0.26, "#20"), (0.33, 0.58, 0.36, "#07")]
        .into_iter()
        .enumerate()
    {
        let active = i == selected;
        let tint = if active {
            if i == 0 {
                GRN
            } else {
                RED
            }
        } else {
            MUT
        };
        let rect = Rect::from_center_size(at(x, y), vec2(width * 0.087, r.height() * len));
        p.rect_filled(rect, 5., tint);
        for f in [0.22, 0.78] {
            p.rect_filled(
                Rect::from_center_size(
                    rect.left_top() + vec2(rect.width() * 0.5, rect.height() * f),
                    vec2(rect.width() * 0.78, rect.height() * 0.13),
                ),
                2.,
                G1,
            );
        }
        if active {
            p.rect_stroke(
                rect.expand(5.),
                6.,
                Stroke::new(2., tint),
                StrokeKind::Inside,
            );
        }
        p.text(
            rect.center_top() - vec2(0., 11.),
            Align2::CENTER_BOTTOM,
            label,
            mono_bold(face::DATA15_BOLD.size),
            tint,
        );
    }
    p.text(
        r.min + vec2(12., 10.),
        Align2::LEFT_TOP,
        "339 / F57",
        mono(face::DATA13_REGULAR.size),
        MUT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::checks::Canvas;

    #[test]
    fn applying_one_profile_page_preserves_the_other_drafts() {
        let mut settings = Autopilot::default();
        settings.draft.mission.unit = 1;
        settings.draft.vision.size = 2;
        let canvas = Canvas::new(998.);
        canvas.click("Aplicar cambios", |ui| settings.show(ui));
        assert_eq!(settings.applied.mission.unit, 1);
        assert_eq!(settings.applied.vision.size, 0);
        settings.page = Page::Vision;
        canvas.click("Restablecer", |ui| settings.show(ui));
        assert_eq!(settings.draft.vision.size, 0);
        assert_eq!(settings.draft.mission.unit, 1);
        assert_eq!(settings.applied.mission.unit, 1);
    }

    #[test]
    fn five_pages_and_example_preserve_origin_at_both_widths() {
        for width in [998., 732.] {
            let canvas = Canvas::new(width);
            let mut settings = Autopilot::default();
            for (_, page) in PAGES {
                settings.page = page;
                let text = canvas.render(vec![], |ui| settings.show(ui));
                assert!(text.iter().any(|(s, _)| s == t("Simulación local")));
                if matches!(page, Page::Memory | Page::Mission) {
                    canvas.click("Revisar el cruce de ejemplo", |ui| settings.show(ui));
                    assert!(settings.review);
                    canvas.click("Furgoneta · 07", |ui| settings.show(ui));
                    assert_eq!(settings.example, 1);
                    canvas.click("Coche · 20", |ui| settings.show(ui));
                    assert_eq!(settings.example, 0);
                    canvas.click("Volver a los ajustes", |ui| settings.show(ui));
                    assert!(settings.page == page && !settings.review);
                }
            }
        }
    }
}
