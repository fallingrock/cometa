//! Local mission review. The only clock is the elapsed time shared with Charts.
//! One worker holds one decoder. Changing mission, track or clip retires the
//! receiver, so a late reply can never appear in a different session.
use crate::{
    app::CometaApp,
    i18n::t,
    mission::{clock_sum, dt_text, dt_text_ms, Mission, Sample, Track},
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::mp4_reader::{VideoFrame, VideoReader};
use egui::{ColorImage, CornerRadius, Rect, RichText, Stroke, TextureHandle, Ui, Vec2};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

mod clock;
mod inspector;
mod review;
pub(crate) use review::{Cause, Review};
mod share;
mod subtitles;

struct Worker {
    path: PathBuf,
    tx: mpsc::SyncSender<f64>,
    rx: mpsc::Receiver<Result<VideoFrame, String>>,
    pending: Option<f64>,
}

impl Worker {
    fn new(track: &Track, ctx: &egui::Context) -> Result<Self, String> {
        let path = track.path.clone();
        let track = track.clone();
        let ctx = ctx.clone();
        let (tx, requests) = mpsc::sync_channel::<f64>(1);
        let (done, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("cometa-player".into())
            .spawn(move || {
                let mut reader = None;
                while let Ok(at) = requests.recv() {
                    let frame = (|| {
                        if reader.is_none() {
                            let changed = "El vídeo ha cambiado. Vuelve a abrir la sesión.";
                            if !track.is_current() {
                                return Err(changed.to_owned());
                            }
                            let opened = VideoReader::open(&track.path)?;
                            if !track.is_current() {
                                return Err(changed.to_owned());
                            }
                            reader = Some(opened);
                        }
                        reader.as_mut().unwrap().frame_at(at)
                    })();
                    if frame.is_err() {
                        reader = None;
                    }
                    if done.send(frame).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .map_err(|_| "No se pudo arrancar el decodificador de vídeo")?;
        Ok(Self {
            path,
            tx,
            rx,
            pending: None,
        })
    }
}

#[derive(Default)]
pub struct MissionPlayer {
    identity: Option<(String, u64)>,
    inspector: inspector::Inspector,
    details: Option<bool>,
    edit: Option<clock::Edit>,
    playing: bool,
    speed_index: usize,
    hud: bool,
    last_tick: Option<Instant>,
    worker: Option<Worker>,
    texture: Option<TextureHandle>,
    shown_pts: Option<f64>,
    completed: Option<f64>,
    error: Option<String>,
}

const SPEEDS: [(&str, f64); 4] = [("1×", 1.), ("0.5×", 0.5), ("2×", 2.), ("4×", 4.)];

fn stale_age(s: &Sample) -> Option<f64> {
    s.link_age_ms.filter(|ms| *ms > review::STALE_MS)
}

/// Keep timing markers in the recording, but never render them as measurements.
/// A stale row only supplies the diagnostic, as in the exported subtitles.
fn visible_reading(s: Sample) -> Option<Sample> {
    let empty = Sample {
        time: s.time,
        ..Default::default()
    };
    let s = s.for_review();
    (s != empty).then_some(s)
}

/// A blank frame can only be replaced by an independent observation at the
/// same instant. Subtracting a Unix origin loses a fraction of a microsecond.
fn simultaneous_reading(m: &Mission, elapsed: f64) -> Option<Sample> {
    const EPS: f64 = 0.000_001;
    let at = clock_sum(m.first(), elapsed);
    let i = m.samples.partition_point(|s| s.time < at - EPS);
    m.samples
        .get(i)
        .copied()
        .filter(|s| (s.time - at).abs() <= EPS)
        .and_then(visible_reading)
}

impl MissionPlayer {
    fn same_session(&self, revision: u64) -> bool {
        self.identity.as_ref().is_some_and(|(_, r)| *r == revision)
    }

    pub fn poll_export(&mut self, ctx: &egui::Context, revision: u64) -> Option<&'static str> {
        self.inspector.poll_export(ctx, self.same_session(revision))
    }

    pub fn finish_export(&mut self, revision: u64) {
        self.inspector.finish_export(self.same_session(revision));
    }

    fn clear(&mut self) {
        self.texture = None;
        self.shown_pts = None;
        self.completed = None;
        self.error = None;
    }
    pub fn suspend(&mut self) {
        self.edit = None;
        self.playing = false;
        self.last_tick = None;
        self.worker = None;
        self.clear();
    }
    fn select(&mut self, mission: &Mission, revision: u64) {
        if self
            .identity
            .as_ref()
            .is_none_or(|(id, r)| id != &mission.id || *r != revision)
        {
            self.suspend();
            self.identity = Some((mission.id.clone(), revision));
            self.inspector.reset();
            self.details = None;
            self.hud = false;
        }
    }
    fn advance(&mut self, time: &mut f64, duration: f64, ctx: &egui::Context) {
        *time = time.clamp(0., duration);
        if self.playing {
            let now = Instant::now();
            if let Some(last) = self.last_tick {
                let delta = now.duration_since(last).as_secs_f64() * SPEEDS[self.speed_index].1;
                *time = (*time + delta).min(duration);
            }
            self.playing = *time < duration;
            self.last_tick = Some(now);
            ctx.request_repaint_after(Duration::from_millis(32));
        } else {
            self.last_tick = None;
        }
    }
    fn seek(&mut self, time: &mut f64, target: f64) {
        self.edit = None;
        self.playing = false;
        self.last_tick = None;
        *time = target;
        self.clear();
    }
    fn load(&mut self, track: &Track, at: f64, ctx: &egui::Context) -> Result<(), String> {
        if self.worker.as_ref().is_none_or(|w| w.path != track.path) {
            self.clear();
            self.worker = Some(Worker::new(track, ctx)?);
        }
        let worker = self.worker.as_mut().unwrap();
        let tolerance = if self.playing { 0.20 } else { 0.000_001 };
        if let Some(request) = worker.pending {
            match worker.rx.try_recv() {
                Ok(result) => {
                    worker.pending = None;
                    if (at - request).abs() <= tolerance {
                        self.completed = Some(request);
                        let frame = result?;
                        self.error = None;
                        self.shown_pts = Some(frame.time_s);
                        let image = ColorImage::from_rgb(
                            [frame.width as usize, frame.height as usize],
                            &frame.rgb,
                        );
                        if let Some(tex) = &mut self.texture {
                            tex.set(image, egui::TextureOptions::LINEAR);
                        } else {
                            self.texture = Some(ctx.load_texture(
                                "mission-frame",
                                image,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("No se puede leer esta grabación".into())
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self
            .completed
            .is_some_and(|last| (last - at).abs() > tolerance)
        {
            self.texture = None;
            self.shown_pts = None;
            self.error = None;
        }
        let interval = if self.error.is_some() && self.playing {
            0.2
        } else {
            0.000_001
        };
        if worker.pending.is_none()
            && self
                .completed
                .is_none_or(|last| (last - at).abs() > interval)
        {
            worker
                .tx
                .try_send(at)
                .map_err(|_| "No se puede leer esta grabación")?;
            worker.pending = Some(at);
        }
        if worker.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(45));
        }
        Ok(())
    }
    fn poll(&mut self, m: &Mission, at: f64, ctx: &egui::Context) {
        let Some((clip, track)) = m.playback_clip_at(at, self.hud) else {
            self.worker = None;
            self.clear();
            return;
        };
        // The transport can stop exactly at the end. FFmpeg needs the
        // presentation time inside the selected track's half-open interval.
        let local = clock_sum(at, -clip.offset).min(track.duration.next_down());
        if let Err(message) = self.load(track, local, ctx) {
            self.clear();
            self.completed = Some(local);
            self.error = Some(message);
        }
    }
    fn reading(&self, m: &Mission, at: f64) -> (Option<Sample>, bool) {
        if let Some((clip, _)) = m.playback_clip_at(at, self.hud) {
            if m.standalone.is_some() {
                // Standalone samples are copies of the frame rows. They can
                // never fill gaps, even while the decoder is catching up.
                let pts = self.shown_pts.or_else(|| {
                    (self.worker.is_none() && self.error.is_none())
                        .then_some(clock_sum(at, -clip.offset))
                });
                let frame = pts
                    .and_then(|t| clip.frame_data(t))
                    .and_then(visible_reading);
                return (frame, frame.is_some());
            }
            if let Some(pts) = self.shown_pts {
                if let Some(row) = clip.frame_data(pts) {
                    // A decoded frame can use a finer time base than its
                    // metadata. Compare the matched row on the review clock.
                    let elapsed = clock_sum(clip.offset, row.time);
                    let Some(frame) = visible_reading(row) else {
                        return (simultaneous_reading(m, elapsed), false);
                    };
                    if frame.link_age_ms.is_none() {
                        // A coincident journal can supply a stale warning, but
                        // its age must never be labelled as a frame reading.
                        if let Some(stale) =
                            simultaneous_reading(m, elapsed).filter(|s| stale_age(s).is_some())
                        {
                            return (Some(stale), false);
                        }
                    }
                    return (Some(frame), true);
                }
                return (
                    m.reading_at(clock_sum(clip.offset, pts))
                        .and_then(visible_reading),
                    false,
                );
            }
        }
        if m.standalone.is_some() {
            return (None, false);
        }
        (m.reading_at(at).and_then(visible_reading), false)
    }
}

fn fit_aspect(bounds: Rect, size: Vec2) -> Rect {
    if size.x <= 0. || size.y <= 0. {
        return bounds;
    }
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    Rect::from_center_size(bounds.center(), size * scale)
}

pub fn show(app: &mut CometaApp, ui: &mut Ui) {
    let center = &mut app.missions;
    let selected = if center.following {
        app.journal.live.as_ref()
    } else {
        center.chosen.as_deref()
    };
    let p = &mut app.player;
    let Some(m) = selected else {
        p.suspend();
        if center.is_loading() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("Cargando misión…"));
            });
        } else {
            ui.colored_label(MUT, t("Elige una misión del historial para reproducirla"));
            if widgets::pill_button(ui, "Abrir CSV…", Kind::Primary, true).clicked() {
                app.pick_replay();
            }
        }
        return;
    };
    let time = &mut center.cursor_s;
    p.select(m, center.selection);
    let dur = m.playback_duration();
    p.advance(time, dur, ui.ctx());
    ui.spacing_mut().item_spacing.y = SPACE_1;
    let active_hud = m
        .playback_clip_at(*time, p.hud)
        .map_or(p.hud, |(clip, track)| {
            clip.hud.as_ref().is_some_and(|h| h.path == track.path)
        });
    let telemetry = m.videos.is_empty() && !m.samples.is_empty();
    let default_details = telemetry || ui.available_width() >= 880. || p.inspector.expanded();
    ui.horizontal(|ui| {
        if center.following {
            widgets::chip(ui, "En directo", Tone::Ok, 22., mono(FONT_LABEL));
        }
        let max_width =
            (ui.available_width() - if m.videos.is_empty() { 268. } else { 440. }).max(72.);
        ui.vertical(|ui| {
            ui.set_width(max_width);
            ui.label(
                RichText::new(elide(ui, &m.title(), &head(FONT_H1), max_width)).font(head(FONT_H1)),
            )
            .on_hover_text(m.title());
            if telemetry {
                ui.label(
                    RichText::new(t("Sin vídeo asociado"))
                        .color(MUT)
                        .font(proportional(FONT_SMALL)),
                );
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::pill_button(ui, "Gráficas", Kind::Normal, true).clicked() {
                center.charts.table = false;
                center.page = crate::atlas_ui::Page::Charts;
            }
            let show = p.details.unwrap_or(default_details);
            if widgets::pill_button(
                ui,
                if show {
                    if telemetry {
                        "Ampliar"
                    } else {
                        "Ampliar vídeo"
                    }
                } else {
                    "Detalles"
                },
                Kind::Normal,
                true,
            )
            .clicked()
            {
                p.details = Some(!show);
            }
            if !m.videos.is_empty() {
                ui.separator();
                for (label, hud) in [("HUD", true), ("Limpia", false)] {
                    let available = m.videos.iter().any(|clip| {
                        let track = if hud { &clip.hud } else { &clip.clean };
                        track.as_ref().is_some_and(|t| t.duration > 0.)
                    });
                    if widgets::pill_button(
                        ui,
                        label,
                        if active_hud == hud && available {
                            Kind::Selected
                        } else {
                            Kind::Ghost
                        },
                        available,
                    )
                    .clicked()
                    {
                        p.hud = hud;
                    }
                }
            }
        });
    });

    ui.add_space(SPACE_2);
    let width = ui.available_width();
    let show_details = p.details.unwrap_or(default_details);
    let room = ui.clip_rect().bottom() - ui.next_widget_position().y;
    let (video_w, side_w) = split_widths(width, show_details);
    let height = (room - SPACE_2 - TOUCH_MIN - SPACE_3).max(185.);
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let mut column = |bounds| {
        let mut column = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bounds)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        column.shrink_clip_rect(bounds);
        column
    };
    let rect = Rect::from_min_size(area.min, Vec2::new(video_w, height));
    let mut rail = column(Rect::from_min_size(
        area.right_top() - Vec2::new(side_w, 0.),
        Vec2::new(side_w, height),
    ));
    let mut overview = column(rect);
    ui.add_space(SPACE_2);
    if transport(ui, p, time, dur, m) {
        center.charts.table = false;
        center.page = crate::atlas_ui::Page::Charts;
        p.playing = false;
    }
    if telemetry {
        if m.points().next().is_some() {
            if center
                .map
                .thumbnail(&mut overview, m, height, Some(*time))
                .clicked()
            {
                center.page = crate::atlas_ui::Page::Map;
                center.map.fit(m);
            }
        } else {
            overview.colored_label(MUT, t("Sin posición GPS"));
            let room = rect.bottom() - overview.next_widget_position().y;
            if let Some(at) = center
                .charts
                .show(&mut overview, m, center.selection, *time, room)
            {
                p.seek(time, at);
                ui.ctx().request_repaint();
            }
        }
    }
    let mut panel = |ui: &mut Ui| {
        let mut displayed_warning = None;
        ui.spacing_mut().item_spacing.y = SPACE_2;
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        let show_first = telemetry && !p.inspector.expanded();
        if show_first {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t("Telemetría"))
                        .font(head(FONT_BODY))
                        .color(MUT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(dt_text(*time))
                            .font(mono_bold(FONT_BODY))
                            .color(GRN),
                    );
                });
            });
            ui.separator();
            let early_warning = if !center.following {
                center
                    .review
                    .as_ref()
                    .and_then(|r| p.inspector.warning_at(r, *time))
            } else {
                None
            };
            flight_details(ui, p, m, *time, early_warning);
            if !center.following {
                let d = center.charts.distance_at(m, center.selection, *time);
                if d.is_some() {
                    readings(
                        ui,
                        &[(
                            "Recorrido",
                            crate::missions_ui::charts::quantity(d, 0, "m"),
                            TXT,
                        )],
                    );
                }
            }
        }
        if let (false, Some(mission), Some(review)) =
            (center.following, &center.chosen, &center.review)
        {
            let (target, warning) = p.inspector.show(ui, mission, review, *time, p.hud);
            displayed_warning = warning;
            if let Some(at) = target {
                if at == *time {
                    p.playing = false;
                    p.last_tick = None;
                } else {
                    p.seek(time, at);
                }
                ui.ctx().request_repaint();
            }
        }

        if !center.following && center.review.is_some() {
            ui.separator();
        }
        // Resolve the frame after any seek from the timeline.
        p.poll(m, *time, ui.ctx());
        if !show_first {
            flight_details(ui, p, m, *time, displayed_warning);
        }
    };
    if show_details {
        egui::ScrollArea::vertical()
            .id_salt(("review-details", center.selection))
            .auto_shrink([false, false])
            .show(&mut rail, |ui| {
                ui.set_width((ui.available_width() - SPACE_2).max(160.));
                widgets::card(ui, G1, G2, |ui| {
                    ui.set_min_height((height - SPACE_3 * 2. - 2.).max(60.));
                    panel(ui);
                });
            });
    }
    // The transport can move this frame. Resolve the file and texture after it.
    if !show_details {
        p.poll(m, *time, ui.ctx());
    }
    if telemetry {
        return;
    }
    let active = m.playback_clip_at(*time, p.hud);
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(RADIUS_PANEL),
        egui::Color32::BLACK,
        Stroke::new(1., G2),
        egui::StrokeKind::Inside,
    );
    if let Some(tex) = &p.texture {
        painter.image(
            tex.id(),
            fit_aspect(rect, tex.resolution_vec2()),
            Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1., 1.)),
            egui::Color32::WHITE,
        );
    } else {
        let msg = if m.videos.is_empty() {
            "Misión solo con telemetría (sin grabación de vídeo)"
        } else if m.videos.iter().all(|v| v.primary().is_none()) {
            "No se puede leer esta grabación"
        } else if active.is_none() {
            "Sin vídeo en este intervalo"
        } else {
            p.error.as_deref().unwrap_or("Decodificando fotograma…")
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            t(msg),
            proportional(FONT_BODY),
            if p.error.is_some() { AMB } else { MUT },
        );
    }
}

fn split_widths(width: f32, details: bool) -> (f32, f32) {
    if !details {
        return (width, 0.);
    }
    let side = (width * 0.32).clamp(298., 420.).min(width * 0.44);
    (width - side - SPACE_3, side)
}

/// A single transport spans the full review area, including the telemetry
/// rail. The exact clock editor temporarily takes that row without moving it.
fn transport(ui: &mut Ui, p: &mut MissionPlayer, time: &mut f64, dur: f64, m: &Mission) -> bool {
    let mut charts = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        ui.spacing_mut().item_spacing.x = SPACE_2;
        if p.editing_time() {
            p.edit_clock(ui, time, dur);
            return;
        }
        let (button, play) = ui.allocate_exact_size(
            Vec2::splat(TOUCH_MIN),
            if dur > 0. {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let action = t(if p.playing { "Pausa" } else { "Reproducir" });
        play.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, dur > 0., action));
        let fill = if dur <= 0. {
            G3
        } else if play.hovered() {
            PRIMARY_HOVER
        } else {
            ACCENT
        };
        ui.painter().rect_filled(button, RADIUS, fill);
        if play.has_focus() {
            ui.painter().rect_stroke(
                button.expand(3.),
                RADIUS,
                Stroke::new(2., ICE),
                egui::StrokeKind::Inside,
            );
        }
        widgets::icon(
            ui.painter(),
            if p.playing { "pause" } else { "play" },
            button.center(),
            20.,
            if dur > 0. { INK } else { MUT },
        );
        let toggle = play
            .on_hover_text(action)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        let restart = widgets::pill_button(ui, "Inicio", Kind::Ghost, dur > 0.).clicked();
        p.clock(ui, *time, dur);
        let end = ui
            .painter()
            .layout_no_wrap(dt_text_ms(dur), mono(FONT_CAPTION), MUT);
        let width = (ui.available_width() - end.size().x - 84. - 2. * SPACE_2).max(64.);
        let (r, response) = ui.allocate_exact_size(
            Vec2::new(width, TOUCH_MIN),
            if dur > 0. {
                egui::Sense::click_and_drag()
            } else {
                egui::Sense::hover()
            },
        );
        response
            .widget_info(|| egui::WidgetInfo::slider(dur > 0., *time, t("Tiempo de reproducción")));
        let track = r.shrink2(Vec2::new(9., 0.));
        let x = |t: f64| {
            egui::lerp(
                track.x_range(),
                (t / dur.max(f64::EPSILON)).clamp(0., 1.) as f32,
            )
        };
        let y = track.center().y;
        let painter = ui.painter_at(r);
        painter.hline(track.x_range(), y, Stroke::new(4., LINE));
        painter.hline(track.left()..=x(*time), y, Stroke::new(4., GRN));
        painter.circle(egui::pos2(x(*time), y), 7., ACCENT, Stroke::new(1.5, G0));
        for clip in &m.videos {
            if clip.primary().is_some() {
                painter.hline(
                    x(clip.offset)..=x(clip.end()),
                    r.bottom() - 6.,
                    Stroke::new(2., if clip.estimated { AMB } else { GRN }),
                );
            }
        }
        let mut target = None;
        if dur > 0. {
            if response.dragged() || response.clicked_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    target =
                        Some(dur * f64::from(egui::remap_clamp(pos.x, track.x_range(), 0.0..=1.0)));
                    response.request_focus();
                }
            }
            if response.has_focus() {
                painter.rect_stroke(r, RADIUS, Stroke::new(2., ICE), egui::StrokeKind::Inside);
                charts = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                if !charts {
                    target = target
                        .or_else(|| crate::missions_ui::charts::step_time(&response, *time, dur));
                }
            }
        }
        let response_id = response.id;
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(t("Flechas ±1 s · Mayús ±10 s · Intro abre Gráficas"));
        ui.label(end);
        egui::ComboBox::from_id_salt("review-speed")
            .width(76.)
            .selected_text(SPEEDS[p.speed_index].0)
            .show_ui(ui, |ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                for i in [1, 0, 2, 3] {
                    ui.selectable_value(&mut p.speed_index, i, SPEEDS[i].0);
                }
            })
            .response
            .on_hover_text(t("Velocidad de reproducción"));
        let shortcut = ui.is_enabled()
            && !p.editing_time()
            && !egui::Popup::is_any_open(ui.ctx())
            && (ui.memory(|m| m.focused().is_none_or(|id| id == response_id)))
            && ui.input_mut(|i| {
                // Holding Space repeats key events; only a fresh press toggles.
                let fresh = i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: egui::Key::Space,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                            ..
                        }
                    )
                });
                fresh && i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
            });
        if let Some(target) = target.or(restart.then_some(0.)) {
            p.seek(time, target);
        } else if (toggle || shortcut) && dur > 0. {
            if !p.playing && *time >= dur {
                p.seek(time, 0.);
            }
            p.playing = !p.playing;
            p.last_tick = None;
            ui.ctx().request_repaint();
        }
    });
    charts
}

fn flight_details(
    ui: &mut Ui,
    p: &MissionPlayer,
    m: &Mission,
    time: f64,
    displayed_warning: Option<review::Cause>,
) {
    let active = m.playback_clip_at(time, p.hud);
    let (reading, from_frame) = p.reading(m, time);
    let stale = reading.as_ref().and_then(stale_age);
    if let Some((clip, track)) = active {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.;
            let label = if clip.hud.as_ref().is_some_and(|h| h.path == track.path) {
                "HUD"
            } else {
                "Limpia"
            };
            let index = m
                .videos
                .iter()
                .position(|v| std::ptr::eq(v, clip))
                .unwrap_or_default()
                + 1;
            ui.colored_label(MUT, format!("MP4 {index:02} · {}", t(label)));
            if let Some(pts) = p.shown_pts {
                ui.label(
                    RichText::new(format!("{} · {:.3} s", t("Fotograma"), pts))
                        .font(mono(FONT_LABEL)),
                );
            }
        });
        if clip.estimated {
            ui.colored_label(AMB, t("Hora aproximada"));
        }
        if clip.partial {
            ui.colored_label(AMB, t("Grabación parcial"));
        }
        if from_frame {
            ui.colored_label(
                if stale.is_some() { AMB } else { GRN },
                t("Datos del fotograma"),
            );
        } else if reading.is_some() {
            ui.colored_label(MUT, t("Datos de la misión"));
        }
    }
    if let Some(age) = stale {
        let label = if displayed_warning == Some(review::Cause::StaleTelemetry) {
            "Edad telemetría"
        } else {
            review::Cause::StaleTelemetry.label()
        };
        ui.colored_label(AMB, format!("{} · {age:.0} ms", t(label)));
    } else if let Some(s) = reading {
        let val = crate::missions_ui::charts::quantity;
        readings(
            ui,
            &[
                ("Altitud", val(s.altitude, 1, "m"), TXT),
                ("Velocidad", val(s.speed, 1, "m/s"), TXT),
                (
                    "Batería",
                    if s.battery.is_some() {
                        val(s.battery, 0, "%")
                    } else {
                        val(s.batt_mv, 0, "mV")
                    },
                    if s.battery.is_some_and(|b| b <= 20.) {
                        AMB
                    } else {
                        TXT
                    },
                ),
                ("Edad telemetría", val(s.link_age_ms, 0, "ms"), ICE),
            ],
        );
        if s.sats.is_some() {
            readings(
                ui,
                &[("Satélites", val(s.sats.map(f64::from), 0, "sat"), TXT)],
            );
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.;
            if let Some([lat, lon]) = s.gps {
                ui.label(
                    RichText::new(format!("GPS  {lat:.6}, {lon:.6}"))
                        .font(mono(FONT_LABEL))
                        .color(MUT),
                );
            }
            if let Some(deg) = s.yaw {
                ui.label(
                    RichText::new(format!(
                        "{} {:.0}°",
                        t("Rumbo"),
                        deg.round().rem_euclid(360.)
                    ))
                    .font(mono(FONT_LABEL))
                    .color(MUT),
                );
            }
        });
    } else {
        ui.colored_label(MUT, t("Sin telemetría en este instante"));
    }
}

fn readings(ui: &mut Ui, items: &[(&str, String, egui::Color32)]) {
    ui.spacing_mut().interact_size.y = 24.;
    for (name, value, color) in items {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t(name)).font(medium(FONT_SMALL)).color(MUT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(value).font(mono_bold(FONT_SUB)).color(*color));
            });
        });
    }
}

#[cfg(test)]
mod tests;
