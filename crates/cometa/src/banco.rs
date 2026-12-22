//! Página «Banco»: revisión por USB de una FC Betaflight, solo lectura.
//!
//! Vive en CONEXIÓN → Betaflight. Solo se usa sin sesión de vuelo, y mientras
//! está a la vista (o conectada) los botones de vuelo del mando no vuelan:
//! A conecta o desconecta, X exporta el informe y → cambia de puerto.
use crate::widgets::Kind;
use crate::{
    app::CometaApp,
    format,
    i18n::{t, text},
    menu::Tab,
    theme::*,
    widgets,
};
use cometa_core::bench::{
    self,
    axes::{AxisStep, AxisStepOutcome, AxisTestPhase},
    blackbox::BlackboxState,
    checks,
    firmware::{self, FirmwareCheckState, FirmwareChecker, ReleaseCatalog},
    proto::{self, feature, serial_fn},
    Bench, BenchPort, BenchState, Estado, Phase, METEOR75_PRO,
};
use cometa_core::sticks::{XINPUT_A, XINPUT_B, XINPUT_START, XINPUT_X, XINPUT_Y};
use egui::{Align2, Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Banco {
    pub bench: Bench,
    ports: Vec<BenchPort>,
    listed_at: Option<Instant>,
    /// Port enumeration running off the UI thread.
    listing: Option<JoinHandle<Vec<BenchPort>>>,
    /// The Betaflight click asked to connect as soon as the listing is in.
    connect_when_listed: bool,
    selected: usize,
    fw_checker: FirmwareChecker,
    last_fw_state: FirmwareCheckState,
    /// Export running off the UI thread; a notice arrives when it finishes.
    export_done: Option<JoinHandle<String>>,
    /// Asistente guiado de verificación de failsafe (100 % solo lectura).
    pub failsafe: bench::failsafe::FailsafeWizard,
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
    /// La enumeración va en un hilo: nunca bloquea la interfaz.
    fn refresh_ports(&mut self) {
        self.refresh_ports_with(bench::list_ports);
    }

    fn refresh_ports_with(&mut self, probe: fn() -> Vec<BenchPort>) {
        if self.listing.as_ref().is_some_and(|j| j.is_finished()) {
            if let Some(job) = self.listing.take() {
                self.ports = job.join().unwrap_or_default();
                self.selected = self.selected.min(self.ports.len().saturating_sub(1));
                if std::mem::take(&mut self.connect_when_listed) && !self.bench.active() {
                    if let [port] = self.ports.as_slice() {
                        self.bench.connect(port.clone());
                    }
                }
            }
        }
        if self.listing.is_some()
            || self
                .listed_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.listed_at = Some(Instant::now());
        self.listing = std::thread::Builder::new()
            .name("bench-ports".into())
            .spawn(probe)
            .ok();
    }

    /// One deliberate Betaflight click may open a unique FC in read-only mode.
    /// The ports are listed in the background; the connection follows.
    pub(crate) fn connect_single(&mut self) {
        if self.bench.active() {
            return;
        }
        self.connect_when_listed = true;
        self.listed_at = None;
        self.refresh_ports();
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

fn phase_text(s: &BenchState) -> (String, Tone) {
    match &s.phase {
        Phase::Idle => (t("Sin conectar").into(), Tone::Quiet),
        Phase::Connecting => (t("Conectando…").into(), Tone::Info),
        Phase::Live => (t("En vivo · solo lectura").into(), Tone::Ok),
        Phase::Waiting => (
            text(format!(
                "Desenchufado: esperando a que vuelva el dron… ({:.0}/8 s)",
                s.waiting_elapsed_s.min(8.0)
            )),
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
    // Aviso diferido de la exportación en hilo de fondo.
    if let Some(job) = app.banco.export_done.take_if(|j| j.is_finished()) {
        let note = job.join().unwrap_or_else(|_| "Error exportando".into());
        app.toast(note, Tone::Ok);
    }
    crate::menu::heading(ui, "Banco USB", METEOR75_PRO.name);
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
    let fw_state = app.banco.fw_checker.state();
    if fw_state != app.banco.last_fw_state {
        app.banco.last_fw_state = fw_state.clone();
        app.banco.bench.set_firmware_check(fw_state.clone());
    }
    let s = app.banco.bench.snapshot();
    if matches!(fw_state, FirmwareCheckState::Checking)
        || s.phase == Phase::Waiting
        || matches!(s.blackbox, BlackboxState::Downloading { .. })
    {
        ui.ctx().request_repaint_after(Duration::from_millis(120));
    }

    crate::menu::panel(ui, |ui| ports(app, ui, &s));
    if s.reading.status.is_none() && s.checks.is_empty() {
        if crate::preview_panel("failsafe") {
            failsafe_section(app, ui, &s);
        }
        firmware_section(app, ui, &s, &fw_state);
        camera(app, ui);
        return;
    }
    summary(ui, &s);
    flags(ui, &s);
    live(app, ui, &s);
    receiver(ui, &s);
    failsafe_section(app, ui, &s);
    config_msp(ui, &s);
    firmware_section(app, ui, &s, &fw_state);
    flash(app, ui, &s);
    camera(app, ui);
    ui.add_space(SPACE_2);
    if widgets::touch(
        ui,
        Vec2::new(ui.available_width(), CONTROL_H),
        "EXPORTAR INFORME",
        "Markdown y JSON · UID y serie enmascarados",
        Kind::Normal,
        FONT_SMALL,
        0.0,
        !s.checks.is_empty() && app.banco.export_done.is_none(),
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
            if crate::widgets::selectable_row(ui, &label, true, sel, !active).clicked() {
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
            FONT_BODY,
            0.0,
            can_connect,
        )
        .clicked()
        {
            app.banco.toggle();
        }
        let (status, tone) = phase_text(s);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.0;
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
        if s.port_busy {
            note(
                ui,
                "El puerto está en uso por otra aplicación. Cierra Betaflight Configurator y vuelve a pulsar CONECTAR.",
                RED,
            );
        }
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
            ui.spacing_mut().interact_size.y = 18.0;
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
                ui.spacing_mut().interact_size.y = 18.0;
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
            ui.spacing_mut().interact_size.y = 18.0;
            for n in &names {
                let (e, _) = checks::flag_verdict(n, &s.reading);
                widgets::chip(ui, n, tone(e), 26.0, mono(FONT_LABEL));
            }
        });
        for n in &names {
            let (e, why) = checks::flag_verdict(n, &s.reading);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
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

fn live(app: &mut CometaApp, ui: &mut Ui, s: &BenchState) {
    let r = &s.reading;
    widgets::section(ui, "En vivo", |ui| {
        wireframe(ui, r.attitude, s.phase == Phase::Live);
        let row = |ui: &mut Ui, k: &str, v: String| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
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

        // Sub-bloque B13: Test guiado de ejes sobre ATTITUDE en vivo.
        ui.add_space(SPACE_2);
        ui.separator();
        ui.label(
            RichText::new(t("Test guiado de ejes (B13)"))
                .font(medium(FONT_BODY))
                .color(TXT),
        );
        let ax = &r.axis_test;
        match ax.phase {
            AxisTestPhase::Idle => {
                note(
                    ui,
                    "Comprueba paso a paso que roll, pitch y yaw responden con el signo esperado.",
                    MUT,
                );
                if widgets::pill_button(
                    ui,
                    "Iniciar test de ejes",
                    Kind::Normal,
                    ui.is_enabled() && s.phase == Phase::Live,
                )
                .clicked()
                {
                    app.banco.bench.start_axis_test();
                }
            }
            AxisTestPhase::Running(step) => {
                ui.label(
                    RichText::new(format!(
                        "{} {}/6: {}",
                        t("Paso"),
                        step.index() + 1,
                        t(step.prompt())
                    ))
                    .font(medium(FONT_CAPTION))
                    .color(AMB),
                );
                ui.add(
                    egui::ProgressBar::new(ax.step_progress)
                        .desired_height(8.0)
                        .fill(GRN),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    if widgets::pill_button(ui, "Sin respuesta", Kind::Normal, true).clicked() {
                        app.banco.bench.skip_axis_step();
                    }
                    if widgets::pill_button(ui, "Reiniciar", Kind::Normal, true).clicked() {
                        app.banco.bench.reset_axis_test();
                    }
                });
            }
            AxisTestPhase::Finished => {
                let done_tone = if ax.has_no_response() {
                    Tone::Danger
                } else if ax.has_misaligned() {
                    Tone::Warn
                } else {
                    Tone::Ok
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    widgets::chip(
                        ui,
                        &format!("{}/6", ax.passed_count()),
                        done_tone,
                        24.0,
                        mono(FONT_LABEL),
                    );
                    if widgets::pill_button(
                        ui,
                        "Repetir test de ejes",
                        Kind::Normal,
                        ui.is_enabled() && s.phase == Phase::Live,
                    )
                    .clicked()
                    {
                        app.banco.bench.start_axis_test();
                    }
                });
            }
        }
        if ax.phase != AxisTestPhase::Idle {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                for step in AxisStep::ALL {
                    let out = ax.outcomes[step.index()];
                    let (suffix, st_tone) = match out {
                        AxisStepOutcome::Pending => ("…", Tone::Quiet),
                        AxisStepOutcome::Pass => ("OK", Tone::Ok),
                        AxisStepOutcome::Inverted => ("INV", Tone::Warn),
                        AxisStepOutcome::Crossed => ("CRUZ", Tone::Warn),
                        AxisStepOutcome::NoResponse => ("—", Tone::Danger),
                    };
                    widgets::chip(
                        ui,
                        &format!("{} · {suffix}", t(step.label())),
                        st_tone,
                        22.0,
                        mono(FONT_LABEL),
                    );
                }
            });
        }
    });
}

/// Pinta una barra de canal RC en el rango 900–2100 µs con marca central en 1500 µs.
fn rc_bar(ui: &mut Ui, label: &str, us: u16, active: bool) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [116.0, 18.0],
            egui::Label::new(RichText::new(label).font(mono(FONT_LABEL)).color(MUT))
                .halign(egui::Align::Min),
        );
        let bar_w = (ui.available_width() - 56.0).clamp(90.0, 260.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 12.0), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 3.0, G0);
        let norm = ((us as f32 - 900.0) / 1200.0).clamp(0.0, 1.0);
        let fill = Rect::from_min_max(
            rect.min,
            Pos2::new(rect.left() + rect.width() * norm, rect.bottom()),
        );
        p.rect_filled(fill, 3.0, if active { GRN } else { DIM });
        let mid_x = rect.left() + rect.width() * 0.5;
        p.line_segment(
            [
                Pos2::new(mid_x, rect.top()),
                Pos2::new(mid_x, rect.bottom()),
            ],
            Stroke::new(1.0, G2),
        );
        ui.label(
            RichText::new(format!("{us} µs"))
                .font(mono(FONT_LABEL))
                .color(if active { TXT } else { DIM }),
        );
    });
}

fn receiver(ui: &mut Ui, s: &BenchState) {
    let r = &s.reading;
    widgets::section(ui, "Receptor (B14–B15)", |ui| {
        let rxloss = r.has_flag("RXLOSS");
        let rssi = r.analog.map_or(0, |a| a.rssi);
        let rssi_pct = (rssi as f32 / 1023.0 * 100.0).clamp(0.0, 100.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            widgets::chip(
                ui,
                if rxloss {
                    t("RXLOSS · sin emisora")
                } else {
                    t("Enlace RC activo")
                },
                if rxloss { Tone::Quiet } else { Tone::Ok },
                24.0,
                mono(FONT_LABEL),
            );
            widgets::chip(
                ui,
                &format!("RSSI {rssi}/1023 ({rssi_pct:.0} %)"),
                if rxloss {
                    Tone::Quiet
                } else if rssi >= 150 {
                    Tone::Ok
                } else {
                    Tone::Warn
                },
                24.0,
                mono(FONT_LABEL),
            );
        });
        if rxloss {
            note(
                ui,
                "Sin emisora · no aplica (es normal sin emisora encendida y enlazada; no es fallo).",
                MUT,
            );
        }
        if let Some(rc) = &r.rc {
            let modes = r.modes.as_deref().unwrap_or(&[]);
            for (idx, &us) in rc.iter().take(12).enumerate() {
                let label = match idx {
                    0 => "CH1 Roll".to_string(),
                    1 => "CH2 Pitch".to_string(),
                    2 => "CH3 Yaw".to_string(),
                    3 => "CH4 Gas".to_string(),
                    aux_ch => {
                        let aux_idx = (aux_ch - 4) as u8;
                        let tags: Vec<String> = modes
                            .iter()
                            .filter(|m| m.aux == aux_idx)
                            .map(|m| proto::box_name(m.permanent_id))
                            .collect();
                        if tags.is_empty() {
                            format!("AUX{}", aux_idx + 1)
                        } else {
                            format!("AUX{} ({})", aux_idx + 1, tags.join("/"))
                        }
                    }
                };
                rc_bar(ui, &label, us, !rxloss);
            }
        } else {
            note(ui, "Sin lecturas MSP_RC todavía.", MUT);
        }
    });
}

fn config_msp(ui: &mut Ui, s: &BenchState) {
    let r = &s.reading;
    widgets::section(ui, "Configuración MSP (B20–B22)", |ui| {
        if let Some(f) = r.features {
            if f & feature::RX_MSP != 0 {
                egui::Frame::new()
                    .fill(RED_BG)
                    .stroke(Stroke::new(1.0, RED_LINE))
                    .corner_radius(RADIUS)
                    .inner_margin(SPACE_2)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        note(
                            ui,
                            "RX_MSP activo: el receptor ELRS no manda. Vuelve a poner RX_SERIAL en el Configurator.",
                            RED,
                        );
                    });
            }
        }

        // B20: Modos frente al baseline.
        ui.label(
            RichText::new(t("Modos (MSP_MODE_RANGES)"))
                .font(medium(FONT_CAPTION))
                .color(TXT),
        );
        if let Some(modes) = &r.modes {
            let active_ids = r.active_box_ids();
            if modes.is_empty() {
                note(ui, "No hay modos configurados.", RED);
            }
            for m in modes {
                let matches_profile = METEOR75_PRO.modes.contains(m);
                let is_active = active_ids.contains(&m.permanent_id);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    widgets::chip(
                        ui,
                        &checks::mode_text(m),
                        if matches_profile {
                            Tone::Ok
                        } else {
                            Tone::Warn
                        },
                        22.0,
                        mono(FONT_LABEL),
                    );
                    if is_active {
                        widgets::chip(ui, t("ACTIVO"), Tone::Info, 22.0, mono(FONT_LABEL));
                    }
                });
            }
        } else {
            note(ui, "Sin datos todavía.", MUT);
        }

        // B21: Features y puertos serie.
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new(t("Features y puertos serie"))
                .font(medium(FONT_CAPTION))
                .color(TXT),
        );
        if let Some(f) = r.features {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                for name in feature::names(f) {
                    let chip_tone = if name == "RX_MSP" {
                        Tone::Danger
                    } else {
                        Tone::Quiet
                    };
                    widgets::chip(ui, &name, chip_tone, 22.0, mono(FONT_LABEL));
                }
                if f & feature::TELEMETRY == 0 {
                    widgets::chip(
                        ui,
                        t("TELEMETRY apagada"),
                        Tone::Warn,
                        22.0,
                        mono(FONT_LABEL),
                    );
                }
            });
        }
        if let Some(rx) = r.rx {
            let prov = if rx.serialrx_provider == proto::SERIALRX_CRSF {
                "CRSF (9)".to_string()
            } else {
                format!("{}", rx.serialrx_provider)
            };
            ui.label(
                RichText::new(format!(
                    "{}: {prov}  ·  min {} / mid {} / max {} µs",
                    t("Proveedor RX"),
                    rx.mincheck,
                    rx.midrc,
                    rx.maxcheck
                ))
                .font(mono(FONT_LABEL))
                .color(MUT),
            );
        }
        if let Some(serial) = &r.serial {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                for p in serial.iter().filter(|p| p.functions != 0) {
                    let lbl = format!(
                        "{}: {}",
                        proto::serial_port_name(p.identifier),
                        serial_fn::labels(p.functions).join("+")
                    );
                    widgets::chip(ui, &lbl, Tone::Quiet, 22.0, mono(FONT_LABEL));
                }
            });
        }

        // B22: Failsafe.
        if let Some(fs) = r.failsafe {
            ui.add_space(SPACE_1);
            let proc_name = match fs.procedure {
                0 => "LAND",
                1 => "DROP",
                2 => "GPS RESCUE",
                _ => "?",
            };
            let ok = fs.procedure == METEOR75_PRO.failsafe_procedure
                && fs.delay_ds == METEOR75_PRO.failsafe_delay_ds;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                ui.label(
                    RichText::new(t("Failsafe"))
                        .font(medium(FONT_CAPTION))
                        .color(TXT),
                );
                widgets::chip(
                    ui,
                    &format!("{proc_name} · {:.1} s", fs.delay_ds as f32 / 10.0),
                    if ok { Tone::Ok } else { Tone::Warn },
                    22.0,
                    mono(FONT_LABEL),
                );
            });
        }
    });
}

fn firmware_section(
    app: &mut CometaApp,
    ui: &mut Ui,
    s: &BenchState,
    fw_state: &FirmwareCheckState,
) {
    widgets::section(ui, "Firmware frente a la última versión", |ui| {
        let installed = s.reading.version;
        let api = s.reading.api;
        if let Some(v) = installed {
            ui.label(
                RichText::new(format!(
                    "{}: {}  ·  API {}",
                    t("Instalado"),
                    proto::version_text(v),
                    api.map_or_else(|| "—".into(), |a| format!("{}.{}", a.0, a.1))
                ))
                .font(mono(FONT_CAPTION))
                .color(TXT),
            );
        }
        let checking = matches!(fw_state, FirmwareCheckState::Checking);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            let btn_label = match fw_state {
                FirmwareCheckState::Checking => t("Comprobando…"),
                FirmwareCheckState::Checked { .. } => t("Volver a comprobar"),
                _ => t("Comprobar última versión"),
            };
            if widgets::pill_button(ui, btn_label, Kind::Normal, ui.is_enabled() && !checking)
                .clicked()
            {
                let force = matches!(fw_state, FirmwareCheckState::Checked { .. });
                app.banco.fw_checker.check(force);
            }
            if ui.link(t("Betaflight Configurator (oficial)")).clicked() {
                crate::app::open_url(firmware::CONFIGURATOR_URL);
            }
        });

        match fw_state {
            FirmwareCheckState::NotChecked => {
                note(
                    ui,
                    "Comprobación opcional bajo demanda en GitHub (caché 24 h). Referencia local: 4.5.5 y 2026.12.2.",
                    MUT,
                );
            }
            FirmwareCheckState::Checking => {
                note(ui, "Consultando releases de Betaflight en GitHub…", MUT);
            }
            FirmwareCheckState::Offline => {
                widgets::chip(
                    ui,
                    t("No comprobado (sin conexión)"),
                    Tone::Quiet,
                    24.0,
                    mono(FONT_LABEL),
                );
            }
            FirmwareCheckState::Error(e) => {
                note(ui, e, AMB);
            }
            FirmwareCheckState::Checked {
                catalog,
                from_cache,
            } => {
                let ref_v = installed.unwrap_or(METEOR75_PRO.firmware);
                let cmp = firmware::compare_firmware(ref_v, api, catalog);
                let latest_45 = catalog
                    .latest_45
                    .map_or_else(|| "—".into(), proto::version_text);
                let latest_gen = catalog
                    .latest_general
                    .map_or_else(|| "—".into(), proto::version_text);
                ui.label(
                    RichText::new(format!(
                        "4.5.x: {latest_45}  ·  {}: {latest_gen}{}",
                        t("Última general"),
                        if *from_cache {
                            format!("  ·  {}", t("caché 24 h"))
                        } else {
                            String::new()
                        }
                    ))
                    .font(mono(FONT_LABEL))
                    .color(MUT),
                );
                if let Some(branch) = cmp.same_branch_update {
                    note(
                        ui,
                        &format!(
                            "{}: {} → {}",
                            t("Actualización en la misma rama"),
                            proto::version_text(ref_v),
                            proto::version_text(branch)
                        ),
                        AMB,
                    );
                }
                if let Some(major) = cmp.major_jump {
                    let api_text = cmp.api_jump.map_or_else(String::new, |(a, b)| {
                        format!(" (API {}.{} → {}.{})", a.0, a.1, b.0, b.1)
                    });
                    note(
                        ui,
                        &format!(
                            "{}: {}{api_text}",
                            t("Salto mayor disponible"),
                            proto::version_text(major)
                        ),
                        MUT,
                    );
                }
                if cmp.same_branch_update.is_none() && cmp.major_jump.is_none() {
                    note(ui, "Al día con la última versión conocida.", GRN);
                }
            }
        }
        if matches!(fw_state, FirmwareCheckState::NotChecked) {
            if let Some(v) = installed {
                let cmp = firmware::compare_firmware(v, api, &ReleaseCatalog::reference());
                if let Some(branch) = cmp.same_branch_update {
                    note(
                        ui,
                        &format!(
                            "{}: {} → {}",
                            t("Actualización en la misma rama"),
                            proto::version_text(v),
                            proto::version_text(branch)
                        ),
                        AMB,
                    );
                }
                if let Some(major) = cmp.major_jump {
                    let api_text = cmp.api_jump.map_or_else(String::new, |(a, b)| {
                        format!(" (API {}.{} → {}.{})", a.0, a.1, b.0, b.1)
                    });
                    note(
                        ui,
                        &format!(
                            "{}: {}{api_text}",
                            t("Salto mayor disponible"),
                            proto::version_text(major)
                        ),
                        MUT,
                    );
                }
            }
        }
        note(
            ui,
            "Cometa no flashea nada: cualquier actualización se hace en el Betaflight Configurator.",
            DIM,
        );
    });
}

fn flash(app: &mut CometaApp, ui: &mut Ui, s: &BenchState) {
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
                "{:.1} / {:.1} MB  ·  {pct:.1} %  ({} B)",
                f.used_bytes as f32 / 1_048_576.0,
                f.total_bytes as f32 / 1_048_576.0,
                f.used_bytes
            ))
            .font(mono(FONT_CAPTION))
            .color(MUT),
        );

        let is_v2 = s.reading.v2.unwrap_or(false);
        let status = s.reading.status.as_ref();
        let armed = status.is_some_and(|st| st.armed());
        let disarmed = status.is_some_and(|st| !st.armed());
        if !is_v2 {
            note(
                ui,
                "La descarga requiere MSP v2 (esta sesión cayó a MSP v1).",
                AMB,
            );
        } else if status.is_none() {
            note(
                ui,
                "Estado de armado desconocido (sin MSP_STATUS): no se descarga por seguridad.",
                AMB,
            );
        } else if armed {
            note(ui, "No se descarga la caja negra con el dron armado.", RED);
        }

        match &s.blackbox {
            BlackboxState::Downloading { done, total } => {
                let frac = if *total > 0 {
                    *done as f32 / *total as f32
                } else {
                    0.0
                };
                ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_height(14.0)
                        .text(format!("{done} / {total} B ({:.0} %)", frac * 100.0)),
                );
                note(
                    ui,
                    "Sondeo en pausa durante la descarga para usar el puerto en exclusiva.",
                    MUT,
                );
                if widgets::pill_button(ui, "Cancelar descarga", Kind::Warn, true).clicked() {
                    app.banco.bench.cancel_blackbox_download();
                }
            }
            other => {
                let can_download =
                    s.phase == Phase::Live && is_v2 && disarmed && f.ready && f.used_bytes > 0;
                if widgets::touch(
                    ui,
                    Vec2::new(ui.available_width(), CONTROL_H),
                    "DESCARGAR CAJA NEGRA (.BBL)",
                    "solo lectura por MSP v2 · verifica SHA-256 · nunca borra la flash",
                    Kind::Normal,
                    FONT_SMALL,
                    0.0,
                    can_download,
                )
                .clicked()
                {
                    let now = chrono::Local::now();
                    let out = cometa_core::cred::flights_dir()
                        .join("banco")
                        .join(format!("blackbox-{}.bbl", now.format("%Y%m%d-%H%M%S")));
                    app.banco.bench.start_blackbox_download(out);
                }
                match other {
                    BlackboxState::Done(dl) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().interact_size.y = 18.0;
                            widgets::chip(
                                ui,
                                t("SHA-256 verificado"),
                                Tone::Ok,
                                24.0,
                                mono(FONT_LABEL),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} B  ·  {}…",
                                    dl.bytes,
                                    &dl.sha256[..16.min(dl.sha256.len())]
                                ))
                                .font(mono(FONT_LABEL))
                                .color(TXT),
                            );
                        });
                        ui.label(
                            RichText::new(dl.path.display().to_string())
                                .font(mono(FONT_LABEL))
                                .color(MUT),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                t("Registros encontrados"),
                                dl.logs.len()
                            ))
                            .font(medium(FONT_CAPTION))
                            .color(TXT),
                        );
                        for log in &dl.logs {
                            let dt = log
                                .log_start_datetime
                                .as_deref()
                                .unwrap_or_else(|| t("Sin RTC"));
                            let vbat = log.vbatref_cv.map_or_else(
                                || "—".to_string(),
                                |cv| format!("{:.2} V", cv as f32 / 100.0),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "#{}  ·  offset {}  ·  {} B  ·  {dt}  ·  vbatref {vbat}",
                                    log.index, log.offset, log.size_bytes
                                ))
                                .font(mono(FONT_LABEL))
                                .color(MUT),
                            );
                        }
                    }
                    BlackboxState::Cancelled => {
                        note(ui, "Descarga cancelada.", AMB);
                    }
                    BlackboxState::Failed(msg) => {
                        note(ui, msg, RED);
                    }
                    _ => {}
                }
            }
        }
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
        if widgets::pill_button(ui, "Abrir la capturadora en BETAFPV", Kind::Normal, true).clicked()
        {
            app.connect_brand = "betafpv".into();
            app.lab.open = false;
        }
    });
}

fn failsafe_section(app: &mut CometaApp, ui: &mut Ui, s: &BenchState) {
    use bench::failsafe::FailsafeStep;
    app.banco.failsafe.observe(&s.reading);
    let step = app.banco.failsafe.step;
    let (badge, tone) = match step {
        FailsafeStep::Idle => ("Listo", Tone::Quiet),
        FailsafeStep::CheckRcLink => ("Paso 1/4 · Enlace RC", Tone::Info),
        FailsafeStep::TurnOffTx => ("Paso 2/4 · Apaga emisora", Tone::Warn),
        FailsafeStep::ConfirmFailsafe => ("Paso 3/4 · Comprobando", Tone::Warn),
        FailsafeStep::TurnOnTx => ("Paso 4/4 · Enciende emisora", Tone::Info),
        FailsafeStep::Passed => ("Failsafe OK", Tone::Ok),
        FailsafeStep::Failed => ("Failsafe FALLO", Tone::Danger),
    };
    widgets::section(ui, "Verificación guiada de failsafe (solo lectura)", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            widgets::chip(ui, badge, tone, 22.0, mono(FONT_LABEL));
            let can_start = matches!(
                step,
                FailsafeStep::Idle | FailsafeStep::Passed | FailsafeStep::Failed
            );
            if widgets::pill_button(ui, "Iniciar prueba", Kind::Primary, can_start).clicked() {
                app.banco.failsafe.start();
            }
            if step != FailsafeStep::Idle
                && widgets::pill_button(ui, "Reiniciar", Kind::Ghost, true).clicked()
            {
                app.banco.failsafe.reset();
            }
        });
        if !app.banco.failsafe.detail.is_empty() {
            note(
                ui,
                &app.banco.failsafe.detail,
                if step == FailsafeStep::Failed {
                    RED
                } else if step == FailsafeStep::Passed {
                    GRN
                } else {
                    TXT
                },
            );
        } else {
            note(
                ui,
                "Observa los canales RC y RXLOSS mientras apagas y vuelves a encender tu emisora (hélices desmontadas).",
                MUT,
            );
        }
    });
}

/// Guarda el informe (Markdown y JSON) junto a los vuelos, en `banco/`.
/// La escritura va en un hilo: el aviso llega en el siguiente repintado.
pub fn export(app: &mut CometaApp) {
    if app.banco.export_done.is_some() {
        return;
    }
    let s = app.banco.bench.snapshot();
    if s.checks.is_empty() {
        app.toast("Conecta la FC antes de exportar el informe", Tone::Warn);
        return;
    }
    let now = chrono::Local::now();
    let when = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let base = cometa_core::cred::flights_dir()
        .join("banco")
        .join(format!("banco-{}", now.format("%Y%m%d-%H%M%S")));
    let mut md = bench::report_markdown(&s, &METEOR75_PRO, &when, &|x| text(x));
    md.push_str("\n\n## Failsafe guiado\n\n");
    md.push_str(&app.banco.failsafe.report_line());
    md.push('\n');
    let json = bench::report_json(&s, &METEOR75_PRO, &when);
    app.banco.export_done = Some(std::thread::spawn(move || {
        let dir = base.parent().map(std::path::Path::to_path_buf);
        let saved = dir
            .as_deref()
            .map(std::fs::create_dir_all)
            .unwrap_or(Ok(()))
            .and_then(|_| std::fs::write(base.with_extension("md"), md))
            .and_then(|_| {
                std::fs::write(
                    base.with_extension("json"),
                    serde_json::to_string_pretty(&json).unwrap_or_default(),
                )
            });
        match saved {
            Ok(()) => format!("Informe guardado · {}", base.with_extension("md").display()),
            Err(e) => format!("No se pudo guardar el informe · {e}"),
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::sticks::{XINPUT_DPAD_RIGHT, XINPUT_DPAD_UP};

    #[test]
    fn port_listing_never_blocks_the_caller_and_lands_later() {
        fn slow() -> Vec<BenchPort> {
            std::thread::sleep(Duration::from_millis(300));
            vec![BenchPort {
                name: "COM9".into(),
                vid: 0x0483,
                pid: 0x5740,
                product: None,
                serial_hash: None,
            }]
        }
        let mut banco = Banco::default();
        let t0 = Instant::now();
        banco.refresh_ports_with(slow);
        assert!(
            t0.elapsed() < Duration::from_millis(100),
            "{:?}",
            t0.elapsed()
        );
        assert!(banco.ports.is_empty());
        while banco.ports.is_empty() && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
            banco.refresh_ports_with(slow);
        }
        assert_eq!(banco.ports.len(), 1);
    }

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
        let live = BenchState {
            phase: Phase::Live,
            ..Default::default()
        };
        let waiting = BenchState {
            phase: Phase::Waiting,
            waiting_elapsed_s: 3.0,
            ..Default::default()
        };
        let failed = BenchState {
            phase: Phase::Failed("x".into()),
            ..Default::default()
        };
        assert_eq!(phase_text(&live).1, Tone::Ok);
        assert_eq!(phase_text(&waiting).1, Tone::Warn);
        assert_eq!(phase_text(&failed).1, Tone::Danger);
    }
}
