//! Página «Banco»: revisión por USB de una FC Betaflight, solo lectura.
//!
//! Vive en CONEXIÓN → Betaflight. Solo se usa sin sesión de vuelo, y mientras
//! está a la vista (o conectada) los botones de vuelo del mando no vuelan:
//! A conecta o desconecta, X exporta el informe y → cambia de puerto.
use crate::{
    app::CometaApp,
    format,
    i18n::{t, text},
    menu::Tab,
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::bench::{
    self, checks, proto, Bench, BenchPort, BenchState, Estado, Phase, METEOR75_PRO,
};
use cometa_core::sticks::{XINPUT_A, XINPUT_B, XINPUT_START, XINPUT_X, XINPUT_Y};
use egui::{Align2, Color32, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Banco {
    pub bench: Bench,
    ports: Vec<BenchPort>,
    listed_at: Option<Instant>,
    selected: usize,
}

/// Botones del mando que vuelan: foto, grabar, despegar, aterrizar y sport.
const FLIGHT_BUTTONS: u16 = XINPUT_A | XINPUT_X | XINPUT_Y | XINPUT_B | XINPUT_START;

/// Quita los botones de vuelo cuando el banco tiene el mando.
pub fn flight_buttons(pressed: u16, bench_holds_pad: bool) -> u16 {
    if bench_holds_pad {
        pressed & !FLIGHT_BUTTONS
    } else {
        pressed
    }
}

/// ¿Está la página a la vista?
pub fn visible(app: &CometaApp) -> bool {
    app.menu_open
        && app.menu_tab == Tab::Connection
        && app.connect_brand == "betaflight"
        && app.demo.is_none()
}

impl Banco {
    /// El banco se queda los botones del mando si está a la vista o conectado.
    pub fn holds_pad(&self, visible: bool) -> bool {
        visible || self.bench.active()
    }

    /// Enumera puertos cada 2 s mientras la página está abierta (no abre ninguno).
    fn refresh_ports(&mut self) {
        if self
            .listed_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.listed_at = Some(Instant::now());
        self.ports = bench::list_ports();
        self.selected = self.selected.min(self.ports.len().saturating_sub(1));
    }

    pub fn next_port(&mut self) {
        if !self.ports.is_empty() && !self.bench.active() {
            self.selected = (self.selected + 1) % self.ports.len();
        }
    }

    /// Conectar o desconectar el puerto elegido (botón o A del mando).
    pub fn toggle(&mut self) {
        if self.bench.active() {
            self.bench.disconnect();
        } else if let Some(p) = self.ports.get(self.selected).cloned() {
            self.bench.connect(p);
        }
    }
}

fn tone(e: Estado) -> Tone {
    match e {
        Estado::Pass => Tone::Ok,
        Estado::Warn => Tone::Warn,
        Estado::Fail => Tone::Danger,
        Estado::Na => Tone::Quiet,
    }
}

fn phase_text(p: &Phase) -> (String, Tone) {
    match p {
        Phase::Idle => (t("Sin conectar").into(), Tone::Quiet),
        Phase::Connecting => (t("Conectando…").into(), Tone::Info),
        Phase::Live => (t("En vivo · solo lectura").into(), Tone::Ok),
        Phase::Waiting => (
            t("Desenchufado: esperando a que vuelva el dron…").into(),
            Tone::Warn,
        ),
        Phase::Failed(e) => (text(format!("No se pudo conectar: {e}")), Tone::Danger),
    }
}

fn note(ui: &mut Ui, s: &str, color: Color32) {
    ui.label(
        RichText::new(text(s))
            .font(proportional(FONT_SMALL))
            .color(color),
    );
}

pub fn show(app: &mut CometaApp, ui: &mut Ui) {
    ui.label(
        RichText::new(format!("{} · {}", t("Banco USB"), METEOR75_PRO.name))
            .font(head(FONT_TITLE))
            .color(TXT),
    );
    egui::Frame::new()
        .fill(AMB_BG)
        .stroke(Stroke::new(1.0, AMB_LINE))
        .corner_radius(RADIUS)
        .inner_margin(SPACE_2)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            note(ui, checks::NOTICE, AMB);
        });
    // No es una sesión de vuelo: con un enlace abierto, el banco se aparta.
    if format::in_link(app.snapshot.stage) {
        note(ui, "Cierra la sesión de vuelo para usar el banco.", MUT);
        return;
    }
    app.banco.refresh_ports();
    let s = app.banco.bench.snapshot();
    ports(app, ui, &s);
    if s.reading.status.is_none() && s.checks.is_empty() {
        camera(app, ui);
        return;
    }
    summary(ui, &s);
    flags(ui, &s);
    live(ui, &s);
    flash(ui, &s);
    camera(app, ui);
    ui.add_space(SPACE_2);
    if widgets::touch(
        ui,
        Vec2::new(ui.available_width(), CONTROL_H),
        "EXPORTAR INFORME",
        "Markdown y JSON · UID y serie enmascarados",
        Kind::Normal,
        12.0,
        0.0,
        !s.checks.is_empty(),
    )
    .clicked()
    {
        export(app);
    }
}

fn ports(app: &mut CometaApp, ui: &mut Ui, s: &BenchState) {
    widgets::section(ui, "Puerto USB", |ui| {
        let active = app.banco.bench.active();
        if app.banco.ports.is_empty() && !active {
            note(
                ui,
                "No se ve ninguna FC por USB. Usa un cable de datos y cierra el Configurator de Betaflight.",
                MUT,
            );
        }
        for (i, p) in app.banco.ports.clone().iter().enumerate() {
            let label = format!(
                "{}  ·  {:04X}:{:04X}{}{}",
                p.name,
                p.vid,
                p.pid,
                p.product
                    .as_ref()
                    .map_or(String::new(), |n| format!("  ·  {n}")),
                p.serial_hash
                    .as_ref()
                    .map_or(String::new(), |h| format!("  ·  #{h}")),
            );
            let sel = i == app.banco.selected;
            let r = ui.add_enabled(
                !active,
                egui::Button::selectable(sel, RichText::new(label).font(mono(FONT_CAPTION)))
                    .min_size(Vec2::new(ui.available_width(), TOUCH_MIN)),
            );
            if r.clicked() {
                app.banco.selected = i;
            }
        }
        let can_connect = active || !app.banco.ports.is_empty();
        if widgets::touch(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H_LG),
            if active { "DESCONECTAR" } else { "CONECTAR" },
            "solo lectura: Cometa no escribe nada en la FC",
            if active { Kind::Ghost } else { Kind::Primary },
            13.0,
            0.0,
            can_connect,
        )
        .clicked()
        {
            app.banco.toggle();
        }
        let (status, tone) = phase_text(&s.phase);
        ui.horizontal_wrapped(|ui| {
            widgets::chip(ui, &status, tone, 26.0, medium(FONT_LABEL));
            if s.sent > 0 {
                ui.label(
                    RichText::new(format!(
                        "MSP {}  ·  {} {}",
                        s.sent,
                        t("rechazadas por la lista blanca"),
                        s.refused
                    ))
                    .font(mono(FONT_LABEL))
                    .color(DIM),
                );
            }
        });
        note(
            ui,
            "Mando: A conecta o desconecta · X exporta el informe · → cambia de puerto",
            DIM,
        );
    });
}

fn summary(ui: &mut Ui, s: &BenchState) {
    widgets::section(ui, "Resumen", |ui| {
        let all = checks::overall(&s.checks);
        let count = |e| s.checks.iter().filter(|c| c.estado == e).count();
        ui.horizontal_wrapped(|ui| {
            widgets::chip(
                ui,
                bench::estado_label(all),
                tone(all),
                32.0,
                head(FONT_SUB),
            );
            ui.label(
                RichText::new(format!(
                    "PASS {}  ·  WARN {}  ·  FAIL {}  ·  N/A {}",
                    count(Estado::Pass),
                    count(Estado::Warn),
                    count(Estado::Fail),
                    count(Estado::Na)
                ))
                .font(mono(FONT_CAPTION))
                .color(MUT),
            );
        });
        for c in &s.checks {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(tone(c.estado).fg(), "●");
                ui.label(
                    RichText::new(format!("{}  {}", c.id, t(c.titulo)))
                        .font(medium(FONT_BODY))
                        .color(TXT),
                );
                ui.label(
                    RichText::new(text(&c.valor))
                        .font(mono(FONT_CAPTION))
                        .color(MUT),
                );
            });
            if !c.explicacion.is_empty() {
                note(ui, c.explicacion, MUT);
            }
            if !c.accion.is_empty() {
                note(ui, c.accion, AMB);
            }
        }
    });
}

fn flags(ui: &mut Ui, s: &BenchState) {
    widgets::section(ui, "Banderas de armado", |ui| {
        let names = s.reading.flags();
        if names.is_empty() {
            note(ui, "Ninguna bandera activa.", MUT);
        }
        ui.horizontal_wrapped(|ui| {
            for n in &names {
                let (e, _) = checks::flag_verdict(n, &s.reading);
                widgets::chip(ui, n, tone(e), 26.0, mono(FONT_LABEL));
            }
        });
        for n in &names {
            let (e, why) = checks::flag_verdict(n, &s.reading);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(n)
                        .font(mono(FONT_CAPTION))
                        .color(tone(e).fg()),
                );
                ui.label(
                    RichText::new(t(why))
                        .font(proportional(FONT_SMALL))
                        .color(MUT),
                );
            });
        }
    });
}

/// Rota un punto del cuerpo (x adelante, y derecha, z arriba) con roll
/// (derecha abajo) y pitch (morro arriba) y lo proyecta en una vista desde
/// atrás y algo por encima.
fn project(p: [f32; 3], roll: f32, pitch: f32, center: Pos2, scale: f32) -> Pos2 {
    let [x, y, z] = p;
    let (sr, cr) = (-roll).sin_cos();
    let (y, z) = (y * cr - z * sr, y * sr + z * cr);
    let (sp, cp) = (-pitch).sin_cos();
    let (x, z) = (x * cp + z * sp, -x * sp + z * cp);
    let (st, ct) = 30f32.to_radians().sin_cos();
    center + Vec2::new(y, -(z * ct + x * st)) * scale
}

/// Dron de alambre (cuadricóptero en X) inclinado como dice `MSP_ATTITUDE`.
fn wireframe(ui: &mut Ui, a: Option<proto::Attitude>, live: bool) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().min(320.0), 170.0),
        Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, RADIUS, G0);
    let a = a.unwrap_or_default();
    let (roll, pitch) = (a.roll_deg.to_radians(), a.pitch_deg.to_radians());
    let c = rect.center();
    let scale = rect.height() * 0.42;
    let color = if live { GRN } else { DIM };
    let stroke = Stroke::new(2.0, color);
    let pt = |p| project(p, roll, pitch, c, scale);
    painter.line_segment(
        [Pos2::new(rect.left(), c.y), Pos2::new(rect.right(), c.y)],
        Stroke::new(1.0, G2),
    );
    for (mx, my) in [(0.7, 0.7), (0.7, -0.7), (-0.7, 0.7), (-0.7, -0.7)] {
        painter.line_segment([pt([0.0, 0.0, 0.0]), pt([mx, my, 0.0])], stroke);
        let ring: Vec<Pos2> = (0..=16)
            .map(|i| {
                let t = i as f32 / 16.0 * std::f32::consts::TAU;
                pt([mx + 0.3 * t.cos(), my + 0.3 * t.sin(), 0.0])
            })
            .collect();
        painter.add(egui::Shape::line(ring, Stroke::new(1.5, color)));
    }
    // Morro: flecha hacia delante.
    painter.add(egui::Shape::line(
        vec![
            pt([0.25, -0.15, 0.0]),
            pt([0.55, 0.0, 0.0]),
            pt([0.25, 0.15, 0.0]),
        ],
        Stroke::new(2.5, AMB),
    ));
    painter.text(
        rect.left_top() + Vec2::new(SPACE_2, SPACE_2),
        Align2::LEFT_TOP,
        format!(
            "roll {:+.1}°\npitch {:+.1}°\nyaw {:.0}°",
            a.roll_deg, a.pitch_deg, a.yaw_deg
        ),
        mono(FONT_CAPTION),
        TXT,
    );
}

fn live(ui: &mut Ui, s: &BenchState) {
    let r = &s.reading;
    widgets::section(ui, "En vivo", |ui| {
        wireframe(ui, r.attitude, s.phase == Phase::Live);
        let row = |ui: &mut Ui, k: &str, v: String| {
            ui.horizontal_wrapped(|ui| {
                ui.add_sized(
                    [132.0, 22.0],
                    egui::Label::new(RichText::new(t(k)).font(medium(FONT_CAPTION)).color(MUT))
                        .halign(egui::Align::Min),
                );
                ui.label(RichText::new(v).font(mono(FONT_CAPTION)).color(TXT));
            });
        };
        if let Some(i) = r.imu {
            let [ax, ay, az] = i.acc_g();
            let [gx, gy, gz] = i.gyro_dps();
            row(
                ui,
                "Acelerómetro",
                format!("{ax:+.3}  {ay:+.3}  {az:+.3} G"),
            );
            row(
                ui,
                "Giroscopio",
                format!("{gx:+.1}  {gy:+.1}  {gz:+.1} °/s"),
            );
        }
        if let Some(st) = &r.status {
            row(
                ui,
                "Procesador",
                format!(
                    "{} µs  ·  CPU {} %{}",
                    st.cycle_us,
                    st.load_pct,
                    st.cpu_temp_c
                        .map_or(String::new(), |c| format!("  ·  {c} °C"))
                ),
            );
        }
        match r.battery {
            Some(b) if b.cells > 0 => row(
                ui,
                "Batería",
                format!(
                    "{}S  ·  {:.2} V  ·  {:.2} A  ·  {} mAh",
                    b.cells, b.vbat_v, b.amps, b.mah_drawn
                ),
            ),
            Some(b) => row(
                ui,
                "Batería",
                format!("{}  ·  {:.2} V", t("Sin batería: solo USB."), b.vbat_v),
            ),
            None => {}
        }
    });
}

fn flash(ui: &mut Ui, s: &BenchState) {
    let Some(f) = s.reading.flash.filter(|f| f.supported) else {
        return;
    };
    widgets::section(ui, "Caja negra (flash)", |ui| {
        let pct = f.used_pct().unwrap_or(0.0);
        ui.add(
            egui::ProgressBar::new(pct / 100.0)
                .desired_height(10.0)
                .fill(if pct >= 80.0 { AMB } else { GRN }),
        );
        ui.label(
            RichText::new(format!(
                "{:.1} / {:.1} MB  ·  {pct:.1} %",
                f.used_bytes as f32 / 1_048_576.0,
                f.total_bytes as f32 / 1_048_576.0
            ))
            .font(mono(FONT_CAPTION))
            .color(MUT),
        );
    });
}

fn camera(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Cámara (capturadora)", |ui| {
        let tex = app
            .video_tex
            .as_ref()
            .filter(|_| app.capture.is_some() && app.video_live);
        if let Some(tex) = tex {
            let w = ui.available_width().min(480.0);
            ui.add(egui::Image::new(tex).max_size(Vec2::new(w, w * 9.0 / 16.0)));
            return;
        }
        note(
            ui,
            "La FC no manda vídeo por USB. Para ver la cámara, conecta la salida HDMI de las gafas o del receptor a una capturadora.",
            MUT,
        );
        if ui.button(t("Abrir la capturadora en BETAFPV")).clicked() {
            app.connect_brand = "betafpv".into();
            app.lab.open = false;
        }
    });
}

/// Guarda el informe (Markdown y JSON) junto a los vuelos, en `banco/`.
pub fn export(app: &mut CometaApp) {
    let s = app.banco.bench.snapshot();
    if s.checks.is_empty() {
        app.toast("Conecta la FC antes de exportar el informe", Tone::Warn);
        return;
    }
    let now = chrono::Local::now();
    let when = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let dir = cometa_core::cred::flights_dir().join("banco");
    let base = dir.join(format!("banco-{}", now.format("%Y%m%d-%H%M%S")));
    let md = bench::report_markdown(&s, &METEOR75_PRO, &when, &|x| text(x));
    let json = bench::report_json(&s, &METEOR75_PRO, &when);
    let saved = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(base.with_extension("md"), md))
        .and_then(|_| {
            std::fs::write(
                base.with_extension("json"),
                serde_json::to_string_pretty(&json).unwrap_or_default(),
            )
        });
    match saved {
        Ok(()) => app.toast(
            format!("Informe guardado · {}", base.with_extension("md").display()),
            Tone::Ok,
        ),
        Err(e) => app.toast(format!("No se pudo guardar el informe · {e}"), Tone::Danger),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::sticks::{XINPUT_DPAD_RIGHT, XINPUT_DPAD_UP};

    #[test]
    fn the_bench_keeps_flight_buttons_away_from_flight() {
        let all = FLIGHT_BUTTONS | XINPUT_DPAD_UP | XINPUT_DPAD_RIGHT;
        assert_eq!(
            flight_buttons(all, true),
            XINPUT_DPAD_UP | XINPUT_DPAD_RIGHT
        );
        assert_eq!(flight_buttons(all, false), all);
        for b in [XINPUT_A, XINPUT_X, XINPUT_Y, XINPUT_B, XINPUT_START] {
            assert_eq!(flight_buttons(b, true), 0, "{b:#06x}");
        }
        let idle = Banco::default();
        assert!(!idle.holds_pad(false));
        assert!(idle.holds_pad(true));
    }

    #[test]
    fn wireframe_tilts_the_right_way() {
        let c = Pos2::ZERO;
        // Roll positivo: el lado derecho baja (y de pantalla crece hacia abajo).
        let right = project([0.0, 1.0, 0.0], 20f32.to_radians(), 0.0, c, 1.0);
        assert!(right.y > 0.0);
        // Pitch positivo: el morro sube.
        let nose = project([1.0, 0.0, 0.0], 0.0, 20f32.to_radians(), c, 1.0);
        let flat = project([1.0, 0.0, 0.0], 0.0, 0.0, c, 1.0);
        assert!(nose.y < flat.y);
    }

    #[test]
    fn phases_have_text_and_tone() {
        assert_eq!(phase_text(&Phase::Live).1, Tone::Ok);
        assert_eq!(phase_text(&Phase::Waiting).1, Tone::Warn);
        assert_eq!(phase_text(&Phase::Failed("x".into())).1, Tone::Danger);
    }
}
