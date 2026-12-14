//! Reproductor sincronizado de misiones (vídeo MP4/HEVC + telemetría CSV).
//! Sustituye el marcador de la pestaña Misiones → Reproductor (Fase 4).

use crate::app::CometaApp;
use crate::i18n::t;
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::cred;
use cometa_core::mp4_reader::{MediaSession, VideoFrame};
use egui::{ColorImage, CornerRadius, Rect, RichText, Stroke, TextureHandle, Ui, Vec2};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Estado del reproductor sincronizado en `CometaApp`.
pub struct MissionPlayer {
    loaded_id: Option<String>,
    session: MediaSession,
    pub time_s: f64,
    pub playing: bool,
    pub speed: f64,
    last_tick: Option<Instant>,
    frame_tex: Option<TextureHandle>,
    last_decoded_t: f64,
    last_failed_t: Option<f64>,
    decoding: bool,
    gen: u64,
    tx: mpsc::Sender<(u64, f64, Result<VideoFrame, String>)>,
    rx: mpsc::Receiver<(u64, f64, Result<VideoFrame, String>)>,
    error: String,
}

impl Default for MissionPlayer {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            loaded_id: None,
            session: MediaSession::default(),
            time_s: 0.0,
            playing: false,
            speed: 1.0,
            last_tick: None,
            frame_tex: None,
            last_decoded_t: -10.0,
            last_failed_t: None,
            decoding: false,
            gen: 0,
            tx,
            rx,
            error: String::new(),
        }
    }
}

impl MissionPlayer {
    fn ensure_loaded(&mut self, mission_id: &str, video: Option<PathBuf>) {
        if self.loaded_id.as_deref() == Some(mission_id) {
            return;
        }
        self.gen = self.gen.wrapping_add(1);
        self.loaded_id = Some(mission_id.to_string());
        let csv_path = find_mission_csv(mission_id);
        self.session = MediaSession::open(video.as_deref(), csv_path.as_deref());
        self.time_s = 0.0;
        self.playing = false;
        self.last_tick = None;
        self.frame_tex = None;
        self.last_decoded_t = -10.0;
        self.last_failed_t = None;
        self.decoding = false;
        self.error.clear();
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((gen, target, res)) = self.rx.try_recv() {
            if gen != self.gen {
                continue;
            }
            self.decoding = false;
            match res {
                Ok(vf) => {
                    self.error.clear();
                    self.last_failed_t = None;
                    self.last_decoded_t = vf.time_s;
                    let img =
                        ColorImage::from_rgb([vf.width as usize, vf.height as usize], &vf.rgb);
                    self.frame_tex = Some(ctx.load_texture(
                        "mission-player-frame",
                        img,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                Err(e) => {
                    self.last_failed_t = Some(target);
                    self.error = e;
                }
            }
        }
        if self.playing && self.session.duration_s > 0.0 {
            let now = Instant::now();
            if let Some(prev) = self.last_tick {
                let dt = now.duration_since(prev).as_secs_f64() * self.speed;
                self.time_s = (self.time_s + dt).min(self.session.duration_s);
                if self.time_s >= self.session.duration_s {
                    self.playing = false;
                }
            }
            self.last_tick = Some(now);
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            self.last_tick = None;
        }
        let failed_here = self
            .last_failed_t
            .is_some_and(|ft| (self.time_s - ft).abs() < 0.25);
        if !self.decoding
            && !failed_here
            && self.session.video_path.is_some()
            && (self.time_s - self.last_decoded_t).abs() >= 0.25
        {
            self.decoding = true;
            let gen = self.gen;
            let session = self.session.clone();
            let target = self.time_s;
            let tx = self.tx.clone();
            if std::thread::Builder::new()
                .name("cometa-player-decode".into())
                .spawn(move || {
                    let _ = tx.send((gen, target, session.frame_at(target)));
                })
                .is_err()
            {
                self.decoding = false;
                self.last_failed_t = Some(target);
                self.error = "No se pudo arrancar el decodificador de vídeo".into();
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }
}

fn find_mission_csv(mission_id: &str) -> Option<PathBuf> {
    let dir = cred::flights_dir();
    let direct = dir.join(format!("{mission_id}.csv"));
    if direct.is_file() {
        return Some(direct);
    }
    let nested = dir.join(mission_id).with_extension("csv");
    if nested.is_file() {
        return Some(nested);
    }
    None
}

/// Dibuja la vista Reproductor dentro de `Misiones → Reproductor`.
pub fn show(app: &mut CometaApp, ui: &mut Ui) {
    let selected = if app.missions.following {
        app.journal.live.clone()
    } else {
        app.missions.chosen.clone()
    };

    let Some(mission) = selected else {
        widgets::card(ui, G1, G2, |ui| {
            ui.set_min_height(120.0);
            ui.vertical_centered(|ui| {
                ui.add_space(SPACE_4);
                ui.label(
                    RichText::new(t("Elige una misión del historial para reproducirla"))
                        .font(head(FONT_SUB))
                        .color(MUT),
                );
            });
        });
        return;
    };

    let video = mission.videos.first().cloned();
    app.player.ensure_loaded(&mission.id, video);
    app.player.poll(ui.ctx());

    // 1. Lienzo de vídeo 16:9 (o tarjeta de telemetría sola si no hay vídeo).
    let avail_w = ui.available_width();
    let video_h = (avail_w * 9.0 / 16.0).clamp(180.0, 380.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, video_h), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(RADIUS_PANEL),
        G1,
        Stroke::new(1.0, G2),
        egui::StrokeKind::Inside,
    );
    if let Some(tex) = &app.player.frame_tex {
        let img_rect = fit_aspect(rect, tex.resolution_vec2());
        painter.image(
            tex.id(),
            img_rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else {
        let msg = if app.player.session.video_path.is_none() {
            t("Misión solo con telemetría (sin grabación de vídeo)")
        } else if !app.player.error.is_empty() {
            &app.player.error
        } else {
            t("Decodificando fotograma…")
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            msg,
            proportional(FONT_BODY),
            MUT,
        );
    }

    ui.add_space(SPACE_2);

    // 2. Barra de transporte: Play/Pausa, timeline, velocidad.
    let dur = app.player.session.duration_s.max(0.1);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        let play_lbl = if app.player.playing {
            "Pausa"
        } else {
            "Reproducir"
        };
        if widgets::pill_button(
            ui,
            play_lbl,
            Kind::Primary,
            app.player.session.duration_s > 0.0,
        )
        .clicked()
        {
            app.player.playing = !app.player.playing;
        }
        if widgets::pill_button(ui, "Inicio", Kind::Ghost, true).clicked() {
            app.player.time_s = 0.0;
            app.player.last_decoded_t = -10.0;
            app.player.last_failed_t = None;
        }
        for (lbl, spd) in [("0.5×", 0.5), ("1×", 1.0), ("2×", 2.0)] {
            let kind = if (app.player.speed - spd).abs() < 0.01 {
                Kind::Selected
            } else {
                Kind::Normal
            };
            if widgets::pill_button(ui, lbl, kind, true).clicked() {
                app.player.speed = spd;
            }
        }
        ui.label(
            RichText::new(format!("{:.1} s / {:.1} s", app.player.time_s, dur))
                .font(mono(FONT_MONO_DATA))
                .color(TXT),
        );
    });
    ui.add(egui::Slider::new(&mut app.player.time_s, 0.0..=dur).show_value(false));

    ui.add_space(SPACE_2);

    // 3. Tarjeta de telemetría sincronizada en el instante actual.
    if let Some(s) = app.player.session.sample_at(app.player.time_s) {
        widgets::card(ui, G3, G2, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 22.0;
                ui.label(
                    RichText::new(format!("Alt {:.1} m", s.alt_m))
                        .font(mono(FONT_MONO_DATA))
                        .color(TXT),
                );
                ui.label(
                    RichText::new(format!("Vel {:.1} m/s", s.speed_ms))
                        .font(mono(FONT_MONO_DATA))
                        .color(TXT),
                );
                ui.label(
                    RichText::new(format!("Bat {:.0} %", s.batt_soc))
                        .font(mono(FONT_MONO_DATA))
                        .color(if s.batt_soc <= 20.0 { AMB } else { GRN }),
                );
                ui.label(
                    RichText::new(format!("GPS {} sat", s.sats))
                        .font(mono(FONT_MONO_DATA))
                        .color(MUT),
                );
                if let (Some(lat), Some(lon)) = (s.lat, s.lon) {
                    if lat.abs() > 1e-4 || lon.abs() > 1e-4 {
                        ui.label(
                            RichText::new(format!("{lat:.5}, {lon:.5}"))
                                .font(mono(FONT_LABEL))
                                .color(DIM),
                        );
                    }
                }
            });
        });
    }
}

fn fit_aspect(bounds: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return bounds;
    }
    let aspect = size.x / size.y;
    let b_aspect = bounds.width() / bounds.height().max(1.0);
    let draw_size = if aspect > b_aspect {
        Vec2::new(bounds.width(), bounds.width() / aspect)
    } else {
        Vec2::new(bounds.height() * aspect, bounds.height())
    };
    Rect::from_center_size(bounds.center(), draw_size)
}
