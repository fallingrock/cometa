//! A lesson belongs to a DemoState and cannot outlive it. The only output is
//! SimInput consumed by Sim::step. No controller, device or flight recorder.
use super::*;
use crate::{
    autopilot::{Action, Observation, Source},
    bridge::{act, tone},
    format::quantity,
    i18n::{fill, t},
};
use cometa_core::demo_guide::{End, Guide, SearchArea, Task, WATCH_RADIUS};
use cometa_core::demo_sim::{Phase, View};
use cometa_core::demo_world::World;
use serde_json::{json, Value};

// Only observes the simulated pose. There is deliberately no command output.
struct Drill {
    origin: [f64; 3],
    stage: usize,
    held: f64,
    elapsed: f64,
    misses: u32,
    collision: bool,
    offset: [f64; 3],
}

impl Drill {
    fn new(pos: [f64; 3]) -> Self {
        Self {
            origin: pos,
            stage: 0,
            held: 0.,
            elapsed: 0.,
            misses: 0,
            collision: false,
            offset: [0.; 3],
        }
    }
    fn observe(&mut self, pos: [f64; 3], collision: bool, dt: f64) {
        if self.finished() || !dt.is_finite() || dt <= 0. {
            return;
        }
        let dt = dt.min(0.1).min(60. - self.elapsed);
        self.elapsed += dt;
        let [e, n, up] = self.origin;
        let dx = e - pos[0];
        let dy = n - pos[1] + if self.stage == 1 { 4. } else { 0. };
        let dz = up - pos[2];
        self.offset = [dx, dy, dz];
        if !collision && dx.hypot(dy) <= 1. && dz.abs() <= 0.75 {
            self.held += dt;
            if self.held >= 3. {
                self.stage += 1;
                self.held = 0.;
                // The new instruction and its offset must change in the same frame.
                self.offset[1] = n - pos[1] + if self.stage == 1 { 4. } else { 0. };
            }
        } else {
            if self.held > 0. || (collision && !self.collision) {
                self.misses += 1;
            }
            self.held = 0.;
        }
        self.collision = collision;
    }
    fn finished(&self) -> bool {
        self.stage == 3 || self.elapsed >= 60.
    }
    fn progress(&self) -> f32 {
        ((self.stage as f64 + self.held / 3.) / 3.).clamp(0., 1.) as f32
    }
    fn score(&self) -> u32 {
        [0u32, 30, 65, 100][self.stage].saturating_sub(self.misses.saturating_mul(5))
    }
    /// The step, the way to it as the pilot flies it (not as a compass has it)
    /// and what is left of the minute.
    fn view(&self, yaw: f64) -> Value {
        let done = self.finished();
        let [east, north, up] = self.offset;
        let (label, detail) = if done {
            let score = fill("~ de 100 puntos", &[&self.score()]);
            let steps = fill("Posiciones ~ de 3, errores ~", &[&self.stage, &self.misses]);
            (score, steps)
        } else {
            let (sin, cos) = yaw.to_radians().sin_cos();
            let ahead = east * sin + north * cos;
            let right = east * cos - north * sin;
            let away = |by: f64, plus: &str, minus: &str| {
                let words = if by > 0. { plus } else { minus };
                (by.abs() >= 0.3).then(|| format!("{} {words}", quantity(Some(by.abs()), 1, "m")))
            };
            let way: Vec<_> = [
                away(ahead, t("adelante"), t("atrás")),
                away(right, t("a la derecha"), t("a la izquierda")),
                away(up, t("arriba"), t("abajo")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let way = if self.held > 0. || way.is_empty() {
                t("Quieto aquí").to_owned()
            } else {
                way.join(", ")
            };
            let label = [
                t("Mantén posición"),
                t("Avanza 4 m al norte"),
                t("Vuelve al inicio"),
            ][self.stage];
            (label.to_owned(), way)
        };
        let clock = if done {
            self.elapsed
        } else {
            60. - self.elapsed
        };
        json!({
            "step": self.stage,
            "label": label,
            "detail": detail,
            "time": quantity(Some(clock), 0, "s"),
            "progress": self.progress(),
            "done": done,
        })
    }
    fn status(&self) -> String {
        if self.finished() {
            let score = self.score();
            return format!(
                "{} · {score}/100 · {}/3 · {} {} · {:.1} s",
                t("Práctica"),
                self.stage,
                t("Errores"),
                self.misses,
                self.elapsed
            );
        }
        let [x, y, z] = self.offset;
        let label = ["Mantén posición", "Avanza 4 m al norte", "Vuelve al inicio"][self.stage];
        format!(
            "{}/3 {} · E {x:+.1} N {y:+.1} ↑ {z:+.1} m · {:.1}/3 s · {:.0} s",
            self.stage + 1,
            t(label),
            self.held,
            60. - self.elapsed
        )
    }
}

#[test]
fn manual_drill_scores_hold_travel_and_return_without_commands() {
    let mut d = Drill::new([0.; 3]);
    d.observe([0.; 3], false, 0.1);
    d.observe([3.; 3], true, 0.1);
    d.observe([3.; 3], true, 0.1);
    assert_eq!(d.misses, 1);
    for north in [0., 4., 0.] {
        for _ in 0..30 {
            d.observe([0., north, 0.], false, 0.1);
        }
    }
    assert!(d.finished() && d.status().contains("95/100"));
    assert_eq!(d.view(0.)["label"], "95 de 100 puntos");
    let mut d = Drill::new([0.; 3]);
    for _ in 0..601 {
        d.observe([2.; 3], false, 0.1);
    }
    assert!(d.finished() && d.stage == 0);
}

#[test]
fn the_exercise_points_the_way_the_pilot_flies_it() {
    let way = |pos: [f64; 3], yaw: f64| {
        let mut drill = Drill::new([0.; 3]);
        drill.observe(pos, false, 0.1);
        drill.view(yaw)["detail"].as_str().unwrap().to_owned()
    };
    // Three metres south of the mark: ahead looking north, behind looking south.
    assert_eq!(way([0., -3., 0.], 0.), "3,0\u{a0}m adelante");
    assert_eq!(way([0., -3., 0.], 180.), "3,0\u{a0}m atrás");
    assert_eq!(way([0., -3., 0.], 90.), "3,0\u{a0}m a la izquierda");
    assert_eq!(way([0., 0., 2.], 90.), "2,0\u{a0}m abajo");
    assert_eq!(way([0.1, 0., 0.], 90.), "Quieto aquí");
}

#[derive(Default)]
pub(super) struct Lesson {
    #[cfg(debug_assertions)]
    pub(super) still: bool,
    drill: Option<Drill>,
    pending: Option<(Task, SearchArea)>,
    run: Option<Guide>,
    banner: bool,
    review: bool,
    cursor: Option<f64>,
    delete_frame: Option<u64>,
}

fn name(task: Task) -> &'static str {
    match task {
        Task::Follow => "Sígueme",
        Task::Watch => "Vigilar",
        Task::Search => "Buscar",
    }
}

impl Lesson {
    pub(super) fn active(&self) -> bool {
        self.run.as_ref().is_some_and(|g| g.end().is_none())
    }
    fn recorded(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|g| g.end().is_some() && !g.samples().is_empty())
    }
    pub(super) fn finish(&mut self, reason: End) {
        self.pending = None;
        if let Some(run) = &mut self.run {
            run.finish(reason);
        }
    }
    pub(super) fn after_step(&mut self, sim: &Sim, manual_dt: f64) {
        if let Some(drill) = self.drill.as_mut().filter(|_| manual_dt > 0.) {
            let p = sim.pose();
            drill.observe([p.e, p.n, p.up], sim.collided_recently(), manual_dt);
        }
        if let Some(run) = &mut self.run {
            run.after_step(sim);
        }
    }
    // A held control can interrupt a lesson but must never re-start one.
    pub(super) fn input(
        &mut self,
        sim: &Sim,
        dt: f64,
        manual: SimInput,
        blocked: bool,
        idle: bool,
    ) -> SimInput {
        if blocked || !idle {
            self.finish(if blocked { End::Stopped } else { End::Manual });
        }
        if let Some(g) = self.run.as_mut().filter(|g| g.end().is_none()) {
            return g.step(sim, dt);
        }
        manual
    }
}

impl DemoState {
    pub(super) fn reason(&self) -> Option<&'static str> {
        if self.video.is_some() || self.fpv.is_none() {
            Some("Vuelve a la cámara del simulador para practicar.")
        } else if self.sim.profile().is_whoop() {
            Some("Selecciona el perfil asistido en Práctica.")
        } else if !self.snapshot.control_ready() {
            Some("Telemetría del simulador no disponible")
        } else if self.snapshot.dry
            || self.sim.phase() != Phase::Flying
            || self.sim.collided_recently()
            || self.snapshot.home.is_none()
            || self.snapshot.osd.as_ref().is_none_or(|o| o.sats == 0)
        {
            Some("Reinicia la demo en el aire desde Pausa.")
        } else {
            None
        }
    }

    pub(crate) fn virtual_pilot(&self) -> Option<[f64; 2]> {
        let run = self.lesson.run.as_ref()?;
        if run.task() != Task::Follow || self.reference_lost() {
            return None;
        }
        // Keep the walker's last known point after manual takeover. Reverting
        // to the default pilot near home would draw a fictitious jump.
        let [e, n] = run.samples().last()?.target;
        let [lat, lon] = self.sim.pose().home;
        Some([
            lat + n / 111_320.,
            lon + e / (111_320. * lat.to_radians().cos()),
        ])
    }
    pub(crate) fn reference_lost(&self) -> bool {
        self.lesson.run.as_ref().is_some_and(|g| {
            g.task() == Task::Follow && matches!(g.end(), Some(End::Lost | End::Unavailable))
        })
    }
}

impl CometaApp {
    fn lesson_source(&self) -> Source {
        if let Some(d) = &self.demo {
            if let Some(msg) = d.reason() {
                return Source::Blocked(msg);
            }
            let pose = d.sim.pose();
            return Source::Simulator {
                recorded: d.lesson.recorded(),
                start: [pose.e, pose.n],
                rotation: (pose.yaw - cometa_core::demo_sim::START_YAW).to_radians(),
            };
        }
        if self.capture.is_some()
            || self.banco.bench.active()
            || !self.controller.idle_for_demo()
            || self.auto_connect.is_some()
            || !matches!(
                self.snapshot.stage,
                Stage::Idle | Stage::Error | Stage::Disconnected
            )
            || !matches!(self.banner_stage.as_str(), "idle" | "error")
        {
            let frame = self.video_image().filter(|_| {
                self.video_live && self.recent_frame() && !self.snapshot.video_recovering
            });
            let vision = if !self
                .library
                .catalog
                .models
                .iter()
                .any(|d| crate::models::supports(d, self.settings.detect_mode))
            {
                Observation::NeedsModel
            } else if !self.settings.detect {
                Observation::Off
            } else if crate::models::active(self).is_empty()
                || self
                    .detection
                    .as_ref()
                    .is_some_and(|d| !d.unavailable_reason().is_empty())
            {
                Observation::Error
            } else if frame.is_none() {
                Observation::NoFrame
            } else if let Some(result) = self.current_detection() {
                Observation::Live(result.confirmed.len())
            } else {
                Observation::Waiting
            };
            let position = crate::record::reading(&self.snapshot, self.capture.is_some(), 0.)
                .gps
                .is_some();
            return Source::Connected {
                frame,
                vision,
                position,
            };
        }
        Source::Offline
    }

    pub(crate) fn can_draw_practice_area(&self) -> bool {
        matches!(
            self.lesson_source(),
            Source::Offline
                | Source::Simulator {
                    recorded: false,
                    ..
                }
        )
    }

    pub(crate) fn draw_practice_area(&mut self, ui: &mut Ui) {
        let source = self.lesson_source();
        if self.autopilot.missions_editor(ui, source) {
            self.show_tab(Tab::Autopilot);
        }
    }

    pub(crate) fn manual_practice(&mut self, ui: &mut Ui) -> bool {
        let Some(d) = &mut self.demo else {
            return false;
        };
        if let Some(drill) = &d.lesson.drill {
            ui.label(egui::RichText::new(drill.status()).font(medium(FONT_BODY)));
            ui.add(egui::ProgressBar::new(drill.progress()).desired_height(SPACE_2));
            if widgets::pill_button(
                ui,
                if drill.finished() {
                    "Cerrar"
                } else {
                    "Cancelar"
                },
                Kind::Ghost,
                true,
            )
            .clicked()
            {
                d.lesson.drill = None;
                return false;
            }
        }
        ui.label(t(
            "Mantén cada posición 3 s. Cada colisión o salida de la zona resta 5 puntos.",
        ));
        widgets::pill_button(
            ui,
            if d.lesson.drill.is_none() {
                "Iniciar ejercicio"
            } else {
                "Repetir ejercicio"
            },
            widgets::Kind::Normal,
            self.bench.is_none() && !d.sim.profile().is_whoop() && !self.dry,
        )
        .clicked()
    }

    pub(crate) fn start_manual_practice(&mut self) {
        if let Some(d) = &mut self.demo {
            let p = d.sim.pose();
            d.lesson.drill = Some(Drill::new([p.e, p.n, p.up]));
            self.menu_open = false;
        }
    }

    pub(crate) fn manual_banner(&self, ui: &Ui, rect: Rect) -> bool {
        let Some(drill) = self.demo.as_ref().and_then(|d| d.lesson.drill.as_ref()) else {
            return false;
        };
        let p = ui.painter_at(rect);
        let width = (rect.width() - 2. * SPACE_5).clamp(1., 560.);
        let galley = p.layout(drill.status(), medium(FONT_SMALL), TXT, width);
        let bounds =
            Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 102.), galley.size());
        let panel = bounds
            .expand2(Vec2::new(SPACE_3, SPACE_2))
            .with_max_y(bounds.bottom() + 14.);
        p.rect_filled(panel, RADIUS, HUD_PANEL);
        p.galley(bounds.min, galley, TXT);
        let segment = (bounds.width() - 2. * SPACE_1) / 3.;
        for i in 0..3 {
            let at = bounds.left_bottom() + Vec2::new(i as f32 * (segment + SPACE_1), SPACE_1);
            let rail = Rect::from_min_size(at, Vec2::new(segment.max(0.), 3.));
            p.rect_filled(rail, RADIUS_SM, G4);
            let part = (drill.progress() * 3. - i as f32).clamp(0., 1.);
            if part > 0. {
                p.rect_filled(
                    rail.with_max_x(rail.left() + rail.width() * part),
                    RADIUS_SM,
                    if i < drill.stage { GRN } else { ICE },
                );
            }
        }
        true
    }

    pub(crate) fn lesson_menu(&mut self, ui: &mut Ui) {
        let source = self.lesson_source();
        match self.autopilot.workspace(ui, source) {
            Some(Action::Prepare(task)) => self.prepare_lesson(ui.ctx(), task),
            Some(Action::Review) => self.open_lesson_review(),
            Some(Action::Store) => {
                self.library.open_live_store();
                self.show_tab(Tab::Fauna);
            }
            Some(Action::Vision) => {
                self.library.open = false;
                self.library.examples_open = false;
                self.show_tab(Tab::Fauna);
            }
            _ => {}
        }
    }

    pub(super) fn prepare_lesson(&mut self, ctx: &egui::Context, task: Task) {
        if self.confirm.is_some() || self.bench.is_some() || !self.window_focused {
            return;
        }
        let area = self.autopilot.search_area();
        if matches!(self.lesson_source(), Source::Offline) {
            self.toggle_demo(ctx);
        }
        let Some(d) = &mut self.demo else { return };
        if let Some(reason) = d.reason() {
            self.toast(t(reason), Tone::Warn);
            return;
        }
        d.lesson.finish(End::Stopped);
        d.lesson.drill = None;
        d.lesson.pending = Some((task, area));
        d.lesson.review = false;
        d.lesson.banner = false;
        self.menu_open = false;
        self.demo_paused = false;
        self.sticks_hold = true;
        self.key_axes = [0.; 5];
        ctx.memory_mut(|m| m.stop_text_input());
    }

    pub(super) fn prepared_lesson(&self) -> bool {
        self.demo
            .as_ref()
            .is_some_and(|d| d.lesson.pending.is_some())
    }
    pub(super) fn lesson_frame_ready(&self) -> bool {
        self.video_live && self.recent_frame() && self.scene_ready()
    }
    pub(super) fn start_lesson(&mut self) {
        if !self.lesson_frame_ready()
            || self.menu_open
            || !self.window_focused
            || self.demo_paused
            || self.confirm.is_some()
            || self.map_studio.open
            || self.dry
            || self.sticks_hold
            || self.pad_hold_frame
            || self.bench.is_some()
            || self.key_axes.iter().any(|a| a.abs() > 0.0)
            || self.pad_reading.is_some_and(|p| {
                [p.lx, p.ly, p.rx, p.ry]
                    .iter()
                    .any(|v| !v.is_finite() || v.abs() >= 0.06)
            })
        {
            return;
        }
        let Some(d) = &mut self.demo else { return };
        if d.reason().is_some() {
            return;
        }
        let Some((task, area)) = d.lesson.pending.take() else {
            return;
        };
        d.lesson = Lesson {
            run: Some(Guide::with_area(task, &d.sim, area)),
            banner: true,
            ..Default::default()
        };
        d.sim_at = Instant::now();
    }

    pub(super) fn stop_lesson(&mut self, reason: End) {
        if let Some(d) = &mut self.demo {
            d.lesson.finish(reason);
        }
    }
    pub(super) fn guiding(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.lesson.active())
    }
    pub(super) fn guide_label(&self) -> Option<&'static str> {
        self.demo
            .as_ref()?
            .lesson
            .run
            .as_ref()
            .filter(|g| g.end().is_none())
            .map(|g| name(g.task()))
    }
    pub(crate) fn has_lesson(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.lesson.recorded())
    }
    pub(crate) fn reviewing_lesson(&self) -> bool {
        self.demo
            .as_ref()
            .is_some_and(|d| d.lesson.review && d.lesson.recorded())
    }
    pub(crate) fn set_lesson_review(&mut self, open: bool) {
        if let Some(d) = &mut self.demo {
            d.lesson.review = open && d.lesson.recorded();
            d.lesson.cursor = None;
            d.lesson.delete_frame = None;
        }
    }
    pub(super) fn open_lesson_review(&mut self) {
        if !self.has_lesson() {
            return;
        }
        self.set_lesson_review(true);
        self.show_tab(Tab::Replay);
    }
    pub(crate) fn draw_lesson_review(&mut self, ui: &mut Ui) {
        use crate::guide_replay::{self, ReviewAction};
        self.autopilot.preload_map(ui);
        let Some(lesson) = self.demo.as_mut().map(|d| &mut d.lesson) else {
            return;
        };
        if !lesson.review || !lesson.recorded() {
            return;
        }
        let frame = ui.ctx().cumulative_frame_nr();
        // A confirmation cannot carry over to another tab or another recording.
        let confirm = lesson
            .delete_frame
            .take()
            .is_some_and(|last| frame.abs_diff(last) <= 1 && ui.input(|i| i.focused));
        if let Some(run) = &lesson.run {
            match guide_replay::show(ui, run, &mut lesson.cursor, confirm) {
                ReviewAction::Stay => return,
                ReviewAction::Confirm => {
                    lesson.delete_frame = Some(frame);
                    return;
                }
                ReviewAction::Resize => {
                    if let Some(area) = run.search_area() {
                        self.autopilot.resize_area(area);
                        self.set_lesson_review(false);
                        self.show_tab(Tab::Autopilot);
                    }
                    return;
                }
                ReviewAction::Delete => {
                    *lesson = Lesson::default();
                }
                ReviewAction::Back => {
                    lesson.cursor = None;
                }
            }
            self.menu_open = false;
        }
    }

    // The target marker comes from the same world pose and projection as the
    // simulated camera. It is never a vision detection or a real-world location.
    fn draw_reference(ui: &Ui, video: Rect, d: &DemoState, g: &Guide) {
        let pose = d.sim.pose();
        let cam = View::new(&pose);
        let [e, n] = g.target();
        let h = cometa_core::demo_world::World::bundled().ground_h(e, n);
        let v = [
            e - cam.pos[0],
            n - cam.pos[1],
            h + if g.task() == Task::Follow { 1.2 } else { 0. } - cam.pos[2],
        ];
        let dot = |a: [f64; 3]| a[0] * v[0] + a[1] * v[1] + a[2] * v[2];
        let depth = dot(cam.f);
        if depth < 0.2 {
            return;
        }
        let scale = video.width() * 0.5 / (depth * pose.hfov_tan()) as f32;
        let c = video.center() + Vec2::new(dot(cam.r) as f32, -dot(cam.u) as f32) * scale;
        let on_screen = video.contains(c);
        let p = ui.painter_at(video);
        let follow = g.task() == Task::Follow;
        let watching = g.task() == Task::Watch;
        if watching {
            // Project the zone on the same terrain as the simulated walker.
            let ring = (0..48)
                .filter_map(|i| {
                    let a = std::f64::consts::TAU * f64::from(i) / 48.;
                    let east = e + a.cos() * cometa_core::demo_guide::WATCH_RADIUS;
                    let north = n + a.sin() * cometa_core::demo_guide::WATCH_RADIUS;
                    let up = cometa_core::demo_world::World::bundled().ground_h(east, north);
                    let offset = [east - cam.pos[0], north - cam.pos[1], up - cam.pos[2]];
                    let project =
                        |axis: [f64; 3]| axis.iter().zip(offset).map(|(a, b)| a * b).sum::<f64>();
                    let depth = project(cam.f);
                    if depth < 0.2 {
                        return None;
                    }
                    let scale = video.width() * 0.5 / (depth * pose.hfov_tan()) as f32;
                    Some(
                        video.center()
                            + Vec2::new(project(cam.r) as f32, -project(cam.u) as f32) * scale,
                    )
                })
                .collect::<Vec<_>>();
            if ring.len() == 48 {
                p.add(egui::Shape::closed_line(ring.clone(), Stroke::new(4., INK)));
                p.add(egui::Shape::closed_line(
                    ring,
                    Stroke::new(
                        2.,
                        if g.visitor_inside(g.elapsed()) {
                            AMB
                        } else {
                            ICE
                        },
                    ),
                ));
            }
        }
        if follow || watching {
            super::walker::draw(ui, video, &pose, g);
        } else if on_screen {
            for (w, color) in [(4., INK), (2., ICE)] {
                p.circle_stroke(c, 13., Stroke::new(w, color));
            }
            p.circle_filled(c, 3., ICE);
        }
        if !on_screen {
            return;
        }
        let what = match g.task() {
            Task::Follow => "Piloto virtual",
            Task::Watch if g.visitor_inside(g.elapsed()) => "Cruce simulado",
            Task::Watch => "Punto de observación",
            Task::Search => "Centro del barrido",
        };
        let dist = (pose.e - e).hypot(pose.n - n);
        let label = p.layout_no_wrap(
            format!("{}  ·  {}", t(what), quantity(Some(dist), 1, "m")),
            medium(FONT_BADGE),
            ICE,
        );
        let size = label.size() + Vec2::new(16., 8.);
        let at = Rect::from_center_size(
            c - Vec2::new(
                0.,
                if follow {
                    0.72 * scale + 24.
                } else if watching {
                    1.9 * scale + 18.
                } else {
                    35.
                },
            ),
            size,
        );
        p.rect_filled(at, 5., HUD_PANEL);
        p.galley(at.min + Vec2::new(8., 4.), label, ICE);
    }

    /// A guided manoeuvre for the page: waiting for the pilot, flying or over.
    pub(super) fn lesson_view(&self) -> Option<Value> {
        let lesson = &self.demo.as_ref()?.lesson;
        if !self.lesson_visible() {
            return None;
        }
        if let Some((task, area)) = lesson.pending {
            let ready = !self.sticks_hold && self.lesson_frame_ready();
            return Some(json!({
                "state": "ready",
                "title": t(name(task)),
                "status": if self.sticks_hold { t("Centra los mandos") } else { t("Simulación local") },
                "detail": if task == Task::Search { area.to_string() } else { String::new() },
                "tone": tone(if self.sticks_hold { Tone::Warn } else { Tone::Info }),
                "start": act(t("Iniciar simulación"), ready, None),
            }));
        }
        let run = lesson.run.as_ref()?;
        let (state, status, level) = match run.end() {
            None => ("running", t("Simulación local"), Tone::Info),
            Some(End::Complete) => ("ended", t("Maniobra completada"), Tone::Ok),
            Some(End::Manual) => ("ended", t("Control manual"), Tone::Info),
            Some(End::Stopped) => ("ended", t("Maniobra detenida"), Tone::Info),
            Some(End::Lost) => ("ended", t("Referencia perdida"), Tone::Warn),
            Some(End::Unavailable) => ("ended", t("Simulación interrumpida"), Tone::Warn),
        };
        let time = quantity(Some(run.elapsed()), 1, "s");
        Some(json!({
            "state": state,
            "title": t(name(run.task())),
            "status": status,
            "detail": match run.coverage() {
                Some((done, all)) => fill("~, pasadas ~ de ~", &[&time, &done, &all]),
                None => time,
            },
            "tone": tone(level),
            "start": null,
        }))
    }

    pub(super) fn drill_view(&self) -> Option<Value> {
        let demo = self.demo.as_ref()?;
        let drill = demo.lesson.drill.as_ref()?;
        Some(drill.view(demo.sim.pose().yaw))
    }

    pub(super) fn close_lesson(&mut self) {
        if let Some(demo) = &mut self.demo {
            demo.lesson.banner = false;
        }
    }

    pub(super) fn close_drill(&mut self) {
        if let Some(demo) = &mut self.demo {
            demo.lesson.drill = None;
        }
    }

    /// Where the reference of the manoeuvre falls in the picture, in parts of
    /// it. It comes from the same pose and projection as the simulated camera:
    /// never a vision detection nor a place in the real world.
    pub(super) fn lesson_aim(&self) -> Option<Value> {
        let demo = self.demo.as_ref().filter(|demo| demo.video.is_none())?;
        let guide = demo.lesson.run.as_ref().filter(|g| g.end().is_none())?;
        let (w, h) = self.shown?;
        let pose = demo.sim.pose();
        let view = View::new(&pose);
        let world = World::bundled();
        let place = |east: f64, north: f64, above: f64| {
            let point = [east, north, world.ground_h(east, north) + above];
            let to: [f64; 3] = std::array::from_fn(|i| point[i] - view.pos[i]);
            let along = |axis: [f64; 3]| axis[0] * to[0] + axis[1] * to[1] + axis[2] * to[2];
            let depth = along(view.f);
            let scale = 0.5 / (depth * pose.hfov_tan());
            let down = scale * f64::from(w) / f64::from(h);
            let part = |v: f64| (v * 1e4).round() / 1e4;
            (depth >= 0.2).then(|| {
                [
                    part(0.5 + along(view.r) * scale),
                    part(0.5 - along(view.u) * down),
                ]
            })
        };
        let task = guide.task();
        let [east, north] = guide.target();
        let [x, y] = place(east, north, if task == Task::Follow { 1.2 } else { 0. })?;
        let inside = task == Task::Watch && guide.visitor_inside(guide.elapsed());
        let what = match task {
            Task::Follow => t("Piloto virtual"),
            Task::Watch if inside => t("Cruce simulado"),
            Task::Watch => t("Punto de observación"),
            Task::Search => t("Centro del barrido"),
        };
        // Half a ring behind the camera is not a ring.
        let ring: Option<Vec<_>> = (task == Task::Watch)
            .then(|| {
                (0..48)
                    .map(|i| {
                        let (sin, cos) = (std::f64::consts::TAU * f64::from(i) / 48.).sin_cos();
                        place(east + cos * WATCH_RADIUS, north + sin * WATCH_RADIUS, 0.)
                    })
                    .collect()
            })
            .flatten();
        let away = (pose.e - east).hypot(pose.n - north);
        Some(json!({
            "x": x,
            "y": y,
            "label": format!("{what}, {}", quantity(Some(away), 1, "m")),
            "tone": tone(if inside { Tone::Warn } else { Tone::Info }),
            "ring": ring,
        }))
    }

    pub(super) fn lesson_visible(&self) -> bool {
        self.demo
            .as_ref()
            .is_some_and(|d| d.video.is_none() && (d.lesson.pending.is_some() || d.lesson.banner))
    }

    pub(super) fn lesson_hud(&mut self, ui: &mut Ui, area: Rect, video: Rect) {
        use deck::Surface::{Glass, Light};
        let Some(d) = &self.demo else { return };
        let pending = d.lesson.pending;
        let running = d.lesson.active();
        let run = d.lesson.run.as_ref();
        let ended = run.and_then(Guide::end);
        let Some(task) = pending
            .map(|(task, _)| task)
            .or_else(|| run.map(Guide::task))
        else {
            return;
        };
        if running {
            if let Some(g) = run {
                Self::draw_reference(ui, video, d, g);
            }
        }
        let status = if pending.is_some() {
            if self.sticks_hold {
                "Centra los mandos"
            } else {
                "Simulación local"
            }
        } else {
            match ended {
                Some(End::Lost) => "Referencia perdida",
                Some(End::Manual) => "Control manual",
                Some(End::Stopped) => "Maniobra detenida",
                Some(End::Complete) => "Maniobra completada.",
                Some(End::Unavailable) => "Simulación interrumpida",
                None => "Simulación local",
            }
        };
        let detail = if let Some((Task::Search, area)) = pending {
            format!("{} · {area}", t(name(task)))
        } else if pending.is_some() {
            t(name(task)).to_owned()
        } else {
            let at = run.map_or(0., Guide::elapsed);
            let coverage = run
                .and_then(Guide::coverage)
                .map(|(a, b)| format!("  {a}/{b}"))
                .unwrap_or_default();
            format!(
                "{} · {}{coverage}",
                t(name(task)),
                quantity(Some(at), 1, "s")
            )
        };
        let w = (area.width() - 32.).min(if area.width() >= 850. { 600. } else { 650. });
        let rect = Rect::from_center_size(
            Pos2::new(
                area.center().x,
                area.bottom() - if self.immersive { 188. } else { 128. },
            ),
            Vec2::new(w, 60.),
        );
        let p = ui.painter_at(rect);
        p.rect(
            rect,
            9.,
            HUD_PANEL,
            Stroke::new(1., HUD_LINE),
            StrokeKind::Inside,
        );
        let place = |right: f32, width: f32| {
            Rect::from_min_size(
                Pos2::new(rect.right() - right - width, rect.top() + 6.),
                Vec2::new(width, 48.),
            )
        };
        let bw = ((w - 180.) * 0.5).clamp(125., 194.);
        let second = place(6., bw);
        let first = place(bw + 14., bw);
        let text = ui.painter_at(rect.with_max_x(first.left() - 2.));
        text.text(
            rect.left_top() + Vec2::new(14., 10.),
            Align2::LEFT_TOP,
            t(status),
            medium(FONT_BADGE),
            if ended == Some(End::Lost) && pending.is_none() {
                AMB
            } else {
                ICE
            },
        );
        text.text(
            rect.left_top() + Vec2::new(14., 30.),
            Align2::LEFT_TOP,
            detail,
            head(FONT_SUB),
            TXT,
        );
        if pending.is_some() {
            if deck::action(ui, first, "close", "Cancelar", "", Glass, 14.).clicked() {
                self.stop_lesson(End::Stopped);
                return;
            }
            let start = deck::action(
                ui,
                second,
                "play",
                "Iniciar simulación",
                if self.pad_reading.is_some() {
                    "A"
                } else {
                    "Enter"
                },
                Light,
                14.,
            );
            // A second, distinct click, not a timer or a repeating key.
            let repeat = ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { repeat: true, .. }))
            });
            if start.clicked() && !repeat && !self.sticks_hold {
                self.start_lesson();
            }
        } else if running {
            if deck::action(ui, first, "", "Simular pérdida", "", Glass, 14.).clicked() {
                self.stop_lesson(End::Lost);
            } else if deck::action(
                ui,
                second,
                "pad",
                "Tomar control",
                if self.pad_reading.is_some() {
                    "A"
                } else {
                    "Space"
                },
                Light,
                14.,
            )
            .clicked()
            {
                self.stop_lesson(End::Manual);
            }
        } else if deck::action(ui, first, "close", "Cerrar", "", Glass, 14.).clicked() {
            if let Some(d) = &mut self.demo {
                d.lesson.banner = false;
            }
        } else if deck::action(ui, second, "replay", "Ver qué pasó", "F4", Light, 14.).clicked() {
            self.open_lesson_review();
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn preview_lesson(&mut self, panel: &str) {
        if !matches!(
            panel,
            "guided"
                | "guided-wide"
                | "guided-ready"
                | "guided-end"
                | "guided-replay"
                | "guided-search"
                | "guided-search-replay"
                | "guided-polygon-replay"
                | "guided-watch"
                | "guided-watch-replay"
        ) {
            return;
        }
        let Some(d) = &mut self.demo else { return };
        if d.reason().is_some() {
            return;
        }
        let task = if matches!(
            panel,
            "guided-search" | "guided-search-replay" | "guided-polygon-replay"
        ) {
            Task::Search
        } else if panel.starts_with("guided-watch") {
            Task::Watch
        } else {
            Task::Follow
        };
        let area = if panel == "guided-polygon-replay" {
            crate::autopilot::example_ring()
        } else {
            SearchArea::default()
        };
        d.lesson.pending = Some((task, area));
        d.lesson.still = true;
        if panel == "guided-ready" {
            return;
        }
        let mut g = Guide::with_area(task, &d.sim, area);
        let cfg = DemoState::sim_config(&self.settings);
        let frames = if matches!(panel, "guided-search-replay" | "guided-polygon-replay") {
            820
        } else if panel.starts_with("guided-watch") {
            245
        } else {
            400
        };
        for _ in 0..frames {
            let input = g.step(&d.sim, 0.025);
            d.sim.step(0.025, &input, &cfg);
            g.after_step(&d.sim);
        }
        *lock(&d.pose) = d.sim.pose();
        if matches!(panel, "guided-end" | "guided-replay") {
            g.finish(End::Lost);
        } else if matches!(
            panel,
            "guided-search-replay" | "guided-polygon-replay" | "guided-watch-replay"
        ) {
            g.finish(End::Manual);
        }
        d.lesson = Lesson {
            run: Some(g),
            banner: true,
            still: true,
            ..Default::default()
        };
        if matches!(
            panel,
            "guided-replay"
                | "guided-search-replay"
                | "guided-polygon-replay"
                | "guided-watch-replay"
        ) {
            self.open_lesson_review();
        }
    }
}
