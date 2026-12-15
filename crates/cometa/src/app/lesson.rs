//! A lesson belongs to a DemoState and cannot outlive it. The only output is
//! SimInput consumed by Sim::step. No controller, device or flight recorder.
use super::*;
use crate::{
    autopilot::{Action, Source},
    i18n::t,
    missions_ui::charts::quantity,
};
use cometa_core::demo_guide::{End, Guide, Task};
use cometa_core::demo_sim::{Phase, View};

#[derive(Default)]
pub(super) struct Lesson {
    #[cfg(debug_assertions)]
    pub(super) still: bool,
    pending: Option<Task>,
    run: Option<Guide>,
    banner: bool,
    review: bool,
    cursor: Option<f64>,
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
    pub(super) fn after_step(&mut self, sim: &Sim) {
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
            let frame = self
                .video_image()
                .filter(|_| self.video_live && self.recent_frame());
            let detecting = frame.is_some() && self.current_detection().is_some();
            let position = crate::record::reading(&self.snapshot, self.capture.is_some(), 0.)
                .gps
                .is_some();
            return Source::Connected {
                frame,
                detecting,
                position,
            };
        }
        Source::Offline
    }

    pub(crate) fn lesson_menu(&mut self, ui: &mut Ui) {
        let source = self.lesson_source();
        match self.autopilot.workspace(ui, source) {
            Some(Action::Prepare(task)) => self.prepare_lesson(ui.ctx(), task),
            Some(Action::Review) => self.open_lesson_review(),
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
        if matches!(self.lesson_source(), Source::Offline) {
            self.toggle_demo(ctx);
        }
        let Some(d) = &mut self.demo else { return };
        if let Some(reason) = d.reason() {
            self.toast(t(reason), Tone::Warn);
            return;
        }
        d.lesson.finish(End::Stopped);
        d.lesson.pending = Some(task);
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
        let Some(task) = d.lesson.pending.take() else {
            return;
        };
        if d.reason().is_some() {
            return;
        }
        d.lesson = Lesson {
            run: Some(Guide::new(task, &d.sim)),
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
        self.autopilot.preload_map(ui);
        let Some(lesson) = self.demo.as_mut().map(|d| &mut d.lesson) else {
            return;
        };
        if let Some(run) = &lesson.run {
            if crate::guide_replay::show(ui, run, &mut lesson.cursor) {
                self.menu_open = false;
                lesson.cursor = None;
            }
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
        if !video.contains(c) {
            return;
        }
        let p = ui.painter_at(video);
        let follow = g.task() == Task::Follow;
        if follow {
            super::walker::draw(ui, video, &pose, g);
        } else {
            for (w, color) in [(4., INK), (2., ICE)] {
                p.circle_stroke(c, 13., Stroke::new(w, color));
            }
            p.circle_filled(c, 3., ICE);
        }
        let what = match g.task() {
            Task::Follow => "Piloto virtual",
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
            c - Vec2::new(0., if follow { 0.72 * scale + 24. } else { 35. }),
            size,
        );
        p.rect_filled(at, 5., HUD_PANEL);
        p.galley(at.min + Vec2::new(8., 4.), label, ICE);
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
        let Some(task) = pending.or_else(|| run.map(Guide::task)) else {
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
        let detail = if pending.is_some() {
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
        ) {
            return;
        }
        let Some(d) = &mut self.demo else { return };
        if d.reason().is_some() {
            return;
        }
        let task = if panel == "guided-search" {
            Task::Search
        } else {
            Task::Follow
        };
        d.lesson.pending = Some(task);
        d.lesson.still = true;
        if panel == "guided-ready" {
            return;
        }
        let mut g = Guide::new(task, &d.sim);
        let cfg = DemoState::sim_config(&self.settings);
        for _ in 0..400 {
            let input = g.step(&d.sim, 0.025);
            d.sim.step(0.025, &input, &cfg);
            g.after_step(&d.sim);
        }
        *lock(&d.pose) = d.sim.pose();
        if matches!(panel, "guided-end" | "guided-replay") {
            g.finish(End::Lost);
        }
        d.lesson = Lesson {
            run: Some(g),
            banner: true,
            still: true,
            ..Default::default()
        };
        if panel == "guided-replay" {
            self.open_lesson_review();
        }
    }
}
