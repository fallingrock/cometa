//! Página «Banco»: revisión por USB de una FC Betaflight, solo lectura.
//!
//! Vive en CONEXIÓN → Betaflight. Solo se usa sin sesión de vuelo, y mientras
//! está a la vista (o conectada) los botones de vuelo del mando no vuelan.
use crate::{
    app::CometaApp,
    i18n::{t, text},
    theme::Tone,
};
use cometa_core::bench::{
    self,
    firmware::{FirmwareCheckState, FirmwareChecker},
    Bench, BenchPort, BenchState, Estado, Phase, METEOR75_PRO,
};
use cometa_core::sticks::{XINPUT_A, XINPUT_B, XINPUT_START, XINPUT_X, XINPUT_Y};
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Banco {
    pub bench: Bench,
    pub(crate) ports: Vec<BenchPort>,
    listed_at: Option<Instant>,
    /// Port enumeration running off the UI thread.
    listing: Option<JoinHandle<Vec<BenchPort>>>,
    /// The Betaflight click asked to connect as soon as the listing is in.
    connect_when_listed: bool,
    pub(crate) selected: usize,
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
    app.on_connect_page() && app.connect_brand == "betaflight" && app.demo.is_none()
}

impl Banco {
    /// El banco se queda los botones del mando si está a la vista o conectado.
    pub fn holds_pad(&self, visible: bool) -> bool {
        visible || self.bench.active()
    }

    /// Enumera puertos cada 2 s mientras la página está abierta (no abre ninguno).
    /// La enumeración va en un hilo: nunca bloquea la interfaz.
    pub(crate) fn refresh_ports(&mut self) {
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

pub(crate) fn phase_text(s: &BenchState) -> (String, Tone) {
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
