//! Banco USB: revisión de solo lectura de una FC Betaflight por el VCP.
//!
//! Decisión de José (13-dic-2026): lectura pura. El banco no escribe nada en
//! la FC: ni `MSP_SET_ARMING_DISABLED`, ni CLI, ni canales RC, ni motores, ni
//! reinicios, calibraciones o borrados. Lo garantiza la lista blanca de
//! [`link::ALLOWED`]. No es una sesión de vuelo: vive en su propio hilo, al
//! lado del `Controller`, y publica un [`BenchState`].

pub mod axes;
pub mod blackbox;
pub mod checks;
pub mod failsafe;
pub mod firmware;
pub mod link;
#[cfg(any(test, debug_assertions))]
pub mod mock;
pub mod proto;

pub use axes::{AxisStep, AxisStepOutcome, AxisTest, AxisTestPhase};
pub use blackbox::{BblLogSummary, BlackboxDownload, BlackboxState};
pub use checks::{Check, Estado, Profile, Reading, METEOR75_PRO, NOTICE};
pub use firmware::{FirmwareCheckState, FirmwareChecker, ReleaseCatalog};
pub use link::{list_ports, BenchPort, OpenError};

use link::{FcLink, LinkError, Transport, REPLY_TIMEOUT};
use proto::cmd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Connecting,
    Live,
    /// El puerto desapareció (desenchufado o reinicio): esperando a que vuelva.
    Waiting,
    /// No se pudo abrir el puerto o la placa no contesta.
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct BenchState {
    pub phase: Phase,
    pub port: Option<BenchPort>,
    /// `true` cuando `Phase::Failed` se debe a puerto ocupado por otro programa.
    pub port_busy: bool,
    /// Segundos esperando reenumeración tras desaparecer el USB.
    pub waiting_elapsed_s: f32,
    pub reading: Reading,
    pub checks: Vec<Check>,
    pub blackbox: BlackboxState,
    /// Peticiones enviadas y rechazadas por la lista blanca.
    pub sent: u64,
    pub refused: u64,
    pub reconnects: u32,
}

enum BenchCmd {
    StartAxisTest,
    ResetAxisTest,
    SkipAxisStep,
    DownloadBlackbox { output_path: PathBuf },
    SetFirmwareCheck(FirmwareCheckState),
}

type Opener =
    Box<dyn FnMut(&BenchPort) -> Result<(BenchPort, Box<dyn Transport>), OpenError> + Send>;

/// Abre el puerto que sea la misma unidad: tras reenumerar, el nombre puede
/// cambiar, así que se busca por `serial_hash` y luego por VID:PID.
fn reopen(port: &BenchPort) -> Result<(BenchPort, Box<dyn Transport>), OpenError> {
    let available = list_ports();
    let Some(found) = link::find_reopen_port(port, &available) else {
        return Err(OpenError::NotFound(port.name.clone()));
    };
    let io = link::open(&found.name)?;
    Ok((found, io))
}

/// Espera máxima de reenumeración USB (~8 s, anexo C §1.3).
pub const RECONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// Periodo de lectura en vivo (~25 Hz).
const PERIOD: Duration = Duration::from_millis(40);
/// Espera entre intentos mientras el puerto no vuelve.
const RETRY: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Bench {
    state: Arc<Mutex<BenchState>>,
    stop: Arc<AtomicBool>,
    cancel_bb: Arc<AtomicBool>,
    cmd_tx: Option<mpsc::Sender<BenchCmd>>,
    worker: Option<JoinHandle<()>>,
    /// Workers told to stop whose port may still be open. The next worker
    /// joins them before opening, so `disconnect` never blocks its caller.
    stopping: Vec<JoinHandle<()>>,
}

impl Bench {
    /// Conecta con la FC de `port`. Solo se llama desde un botón de la UI.
    pub fn connect(&mut self, port: BenchPort) {
        self.connect_with_timeouts(port, Box::new(reopen), RECONNECT_TIMEOUT, RETRY);
    }

    #[cfg(test)]
    fn connect_with(&mut self, port: BenchPort, opener: Opener) {
        self.connect_with_timeouts(port, opener, RECONNECT_TIMEOUT, RETRY);
    }

    fn connect_with_timeouts(
        &mut self,
        port: BenchPort,
        opener: Opener,
        reconnect_timeout: Duration,
        retry_delay: Duration,
    ) {
        self.disconnect();
        let previous = std::mem::take(&mut self.stopping);
        self.stop = Arc::new(AtomicBool::new(false));
        self.cancel_bb = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        self.cmd_tx = Some(tx);
        *lock(&self.state) = BenchState {
            phase: Phase::Connecting,
            port: Some(port.clone()),
            ..Default::default()
        };
        let (state, stop, cancel_bb) = (
            self.state.clone(),
            self.stop.clone(),
            self.cancel_bb.clone(),
        );
        self.worker = std::thread::Builder::new()
            .name("bench".into())
            .spawn(move || {
                for w in previous {
                    let _ = w.join();
                }
                worker(
                    port,
                    opener,
                    state,
                    stop,
                    cancel_bb,
                    rx,
                    reconnect_timeout,
                    retry_delay,
                )
            })
            .ok();
    }

    /// A pretend board, for developing the page without one. Debug builds only.
    #[cfg(debug_assertions)]
    pub fn connect_mock(&mut self, port: BenchPort, scenario: mock::Scenario) {
        let (born, log) = (Instant::now(), Arc::default());
        self.connect_with_timeouts(
            port,
            Box::new(move |port| {
                let mut fc = mock::MockFc::new(scenario.clone());
                (fc.born, fc.shared) = (born, Arc::clone(&log));
                Ok((port.clone(), Box::new(fc) as Box<dyn Transport>))
            }),
            RECONNECT_TIMEOUT,
            RETRY,
        );
    }

    pub fn disconnect(&mut self) {
        self.cancel_bb.store(true, Ordering::Relaxed);
        self.stop.store(true, Ordering::Relaxed);
        self.cmd_tx = None;
        // Never join here: the worker may be inside a serial timeout or a
        // reconnect wait, and callers run on the UI thread.
        self.stopping.retain(|w| !w.is_finished());
        if let Some(w) = self.worker.take() {
            self.stopping.push(w);
        }
        // A fresh state: a worker that is still stopping must not write into it.
        let mut last = self.snapshot();
        last.phase = Phase::Idle;
        self.state = Arc::new(Mutex::new(last));
    }

    /// ¿Hay un trabajador en marcha (conectando, en vivo o esperando)?
    pub fn active(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    pub fn snapshot(&self) -> BenchState {
        lock(&self.state).clone()
    }

    pub fn start_axis_test(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(BenchCmd::StartAxisTest);
        }
    }

    pub fn reset_axis_test(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(BenchCmd::ResetAxisTest);
        }
    }

    pub fn skip_axis_step(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(BenchCmd::SkipAxisStep);
        }
    }

    pub fn start_blackbox_download(&self, output_path: PathBuf) {
        self.cancel_bb.store(false, Ordering::Relaxed);
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(BenchCmd::DownloadBlackbox { output_path });
        }
    }

    pub fn cancel_blackbox_download(&self) {
        self.cancel_bb.store(true, Ordering::Relaxed);
    }

    pub fn set_firmware_check(&self, fw: FirmwareCheckState) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(BenchCmd::SetFirmwareCheck(fw.clone()));
        }
        let mut s = lock(&self.state);
        if s.reading.firmware_check != fw {
            s.reading.firmware_check = fw;
            if !s.checks.is_empty() {
                s.checks = checks::run(&s.reading, &METEOR75_PRO);
            }
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Una lectura opcional: si el FC no la soporta o no contesta, `None`.
fn opt(link: &mut FcLink, code: u16) -> Result<Option<Vec<u8>>, LinkError> {
    match link.request(code, REPLY_TIMEOUT) {
        Ok(d) => Ok(Some(d)),
        Err(LinkError::Timeout(_) | LinkError::Unsupported(_) | LinkError::Refused(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// What the bench would publish after a moment with a pretend board.
#[cfg(any(test, debug_assertions))]
pub fn mock_state(scenario: mock::Scenario) -> BenchState {
    let mut link = FcLink::new(Box::new(mock::MockFc::new(scenario)));
    let mut reading = Reading::default();
    let mut live = || -> Result<(), LinkError> {
        read_static(&mut link, &mut reading)?;
        (0..101).try_for_each(|tick| read_live(&mut link, &mut reading, tick, 0.04))
    };
    live().expect("the pretend board answers");
    BenchState {
        phase: Phase::Live,
        checks: checks::run(&reading, &METEOR75_PRO),
        sent: link.sent,
        refused: link.refused,
        reading,
        ..Default::default()
    }
}

/// Saludo y datos que no cambian mientras está enchufado.
pub(crate) fn read_static(link: &mut FcLink, r: &mut Reading) -> Result<(), LinkError> {
    r.api = Some(link.handshake()?);
    r.v2 = Some(link.v2);
    let get = |link: &mut FcLink, code| opt(link, code);
    r.variant = get(link, cmd::FC_VARIANT)?.and_then(|d| proto::fc_variant(&d));
    r.version = get(link, cmd::FC_VERSION)?.and_then(|d| proto::fc_version(&d));
    r.board = get(link, cmd::BOARD_INFO)?.and_then(|d| proto::board_info(&d));
    r.uid_hash = get(link, cmd::UID)?
        .and_then(|d| proto::uid(&d))
        .map(|u| link::short_hash(&u));
    r.features = get(link, cmd::FEATURE_CONFIG)?.and_then(|d| proto::feature_config(&d));
    r.rx = get(link, cmd::RX_CONFIG)?.and_then(|d| proto::rx_config(&d));
    r.failsafe = get(link, cmd::FAILSAFE_CONFIG)?.and_then(|d| proto::failsafe_config(&d));
    r.modes = get(link, cmd::MODE_RANGES)?.map(|d| proto::mode_ranges(&d));
    r.box_ids = get(link, cmd::BOXIDS)?.map(|d| proto::box_ids(&d));
    // Preferimos MSP2_COMMON_SERIAL_CONFIG (máscara 32 bits) con fallback a CF_SERIAL_CONFIG.
    let serial_v2 = if link.v2 {
        get(link, cmd::MSP2_COMMON_SERIAL_CONFIG)?
            .map(|d| proto::msp2_serial_config(&d))
            .filter(|v| !v.is_empty())
    } else {
        None
    };
    r.serial = match serial_v2 {
        Some(v) => Some(v),
        None => get(link, cmd::CF_SERIAL_CONFIG)?.map(|d| proto::cf_serial_config(&d)),
    };
    r.battery_config = get(link, cmd::BATTERY_CONFIG)?.and_then(|d| proto::battery_config(&d));
    r.arming = get(link, cmd::ARMING_CONFIG)?.and_then(|d| proto::arming_config(&d));
    Ok(())
}

/// Lecturas en vivo. Actitud e IMU en cada vuelta; RC cada 2; estado cada 3;
/// batería y ESC cada 10; flash cada 100 (la vuelta 0 lo lee todo).
pub(crate) fn read_live(
    link: &mut FcLink,
    r: &mut Reading,
    tick: u64,
    dt_s: f32,
) -> Result<(), LinkError> {
    // Both samples are requested on every poll. A USB bridge may stay open
    // after the FC stops responding. Never republish an old pose as live.
    let attitude = opt(link, cmd::ATTITUDE)?.and_then(|d| proto::attitude(&d));
    let imu = opt(link, cmd::RAW_IMU)?.and_then(|d| proto::raw_imu(&d));
    if attitude.is_none() && imu.is_none() {
        return Err(LinkError::Timeout(cmd::ATTITUDE));
    }
    r.attitude = attitude;
    if let Some(a) = attitude {
        if r.axis_test.is_running() {
            r.axis_test.update(a, dt_s);
        }
    }
    if let Some(i) = imu {
        r.push_imu(i);
    }
    if tick.is_multiple_of(3) {
        r.status = opt(link, cmd::STATUS_EX)?.and_then(|d| proto::status(&d));
    }
    r.age_flags(dt_s);
    if tick.is_multiple_of(2) {
        if let Some(ch) = opt(link, cmd::RC)?.map(|d| proto::rc(&d)) {
            r.push_rc(ch, dt_s * 2.0);
        }
    }
    r.power_age_s += dt_s;
    if tick.is_multiple_of(10) {
        if let Some(v) = opt(link, cmd::ANALOG)?.and_then(|d| proto::analog(&d)) {
            r.analog = Some(v);
        }
        if let Some(v) = opt(link, cmd::BATTERY_STATE)?.and_then(|d| proto::battery_state(&d)) {
            r.battery = Some(v);
            r.power_age_s = 0.0;
        }
        if let Some(v) = opt(link, cmd::MOTOR_TELEMETRY)?.and_then(|d| proto::motor_telemetry(&d)) {
            r.motors = Some(v);
        }
    }
    if tick.is_multiple_of(100) {
        if let Some(v) =
            opt(link, cmd::DATAFLASH_SUMMARY)?.and_then(|d| proto::dataflash_summary(&d))
        {
            r.flash = Some(v);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn worker(
    mut port: BenchPort,
    mut opener: Opener,
    state: Arc<Mutex<BenchState>>,
    stop: Arc<AtomicBool>,
    cancel_bb: Arc<AtomicBool>,
    cmd_rx: mpsc::Receiver<BenchCmd>,
    reconnect_timeout: Duration,
    retry_delay: Duration,
) {
    let mut ever_live = false;
    let mut waiting_since: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        let outcome = opener(&port)
            .map_err(SessionEnd::Open)
            .and_then(|(found, io)| {
                port = found.clone();
                lock(&state).port = Some(found);
                session(
                    FcLink::new(io),
                    &port,
                    &state,
                    &stop,
                    &cancel_bb,
                    &cmd_rx,
                    &mut ever_live,
                )
            });
        let ended = format!("{outcome:?}");
        let (phase, port_busy, waiting_elapsed_s) = match outcome {
            Ok(()) => break, // parado por el usuario
            // Puerto ocupado por otro programa (p. ej. Betaflight Configurator):
            // mensaje específico sin quedarse esperando a ciegas.
            Err(SessionEnd::Open(ref e)) if e.is_busy() => (Phase::Failed(e.message()), true, 0.0),
            // Antes de la primera conexión buena, un fallo es definitivo.
            Err(SessionEnd::Open(e)) if !ever_live => (Phase::Failed(e.message()), false, 0.0),
            Err(SessionEnd::NoMsp) if !ever_live => {
                (Phase::Failed("La placa no contesta".into()), false, 0.0)
            }
            // Tras haber estado en vivo: esperar hasta ~8 s a que reenumere por serie o VID:PID.
            Err(_) => {
                // A port opening is not a successful handshake. Only a new
                // live session gets a new reconnect window.
                if lock(&state).phase == Phase::Live {
                    waiting_since = None;
                }
                let since = *waiting_since.get_or_insert_with(Instant::now);
                let elapsed = since.elapsed();
                if elapsed >= reconnect_timeout {
                    (
                        Phase::Failed(
                            "La placa no ha vuelto · Desenchúfala y vuelve a enchufarla.".into(),
                        ),
                        false,
                        elapsed.as_secs_f32(),
                    )
                } else {
                    (Phase::Waiting, false, elapsed.as_secs_f32())
                }
            }
        };
        let done = matches!(phase, Phase::Failed(_));
        {
            let mut s = lock(&state);
            if phase == Phase::Waiting && s.phase == Phase::Live {
                s.reconnects += 1;
            }
            s.checks.clear();
            let firmware_check = s.reading.firmware_check.clone();
            s.reading = Reading {
                firmware_check,
                ..Reading::default()
            };
            s.phase = phase;
            s.port_busy = port_busy;
            s.waiting_elapsed_s = waiting_elapsed_s;
        }
        if done {
            crate::logbuf::warn("bench", &format!("session_failed end={ended}"));
            break;
        }
        sleep_unless(&stop, retry_delay);
    }
}

#[derive(Debug)]
enum SessionEnd {
    Open(OpenError),
    NoMsp,
    Gone,
}

#[allow(clippy::too_many_arguments)]
fn session(
    mut link: FcLink,
    port: &BenchPort,
    state: &Mutex<BenchState>,
    stop: &AtomicBool,
    cancel_bb: &AtomicBool,
    cmd_rx: &mpsc::Receiver<BenchCmd>,
    ever_live: &mut bool,
) -> Result<(), SessionEnd> {
    let gone = |e: LinkError| match e {
        LinkError::Gone(_) => SessionEnd::Gone,
        _ => SessionEnd::NoMsp,
    };
    let prev_fw = lock(state).reading.firmware_check.clone();
    let mut r = Reading {
        usb_serial_hash: port.serial_hash.clone(),
        firmware_check: prev_fw,
        ..Default::default()
    };
    read_static(&mut link, &mut r).map_err(gone)?;
    let mut last = Instant::now();
    for tick in 0u64.. {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }

        // Procesar órdenes de la UI antes del sondeo en vivo.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                BenchCmd::StartAxisTest => {
                    let base = r.attitude.unwrap_or_default();
                    r.axis_test.start(base);
                }
                BenchCmd::ResetAxisTest => {
                    r.axis_test.reset();
                }
                BenchCmd::SkipAxisStep => {
                    let cur = r.attitude.unwrap_or_default();
                    r.axis_test.mark_no_response(cur);
                }
                BenchCmd::SetFirmwareCheck(fw) => {
                    r.firmware_check = fw;
                }
                BenchCmd::DownloadBlackbox { output_path } => {
                    // Exclusividad del puerto: el sondeo periódico queda pausado aquí.
                    if let Some(st) = opt(&mut link, cmd::STATUS_EX)
                        .map_err(gone)?
                        .and_then(|d| proto::status(&d))
                    {
                        r.status = Some(st);
                    }
                    if let Some(fl) = opt(&mut link, cmd::DATAFLASH_SUMMARY)
                        .map_err(gone)?
                        .and_then(|d| proto::dataflash_summary(&d))
                    {
                        r.flash = Some(fl);
                    }
                    let res = blackbox::download_to_file(
                        &mut link,
                        r.status.as_ref(),
                        r.flash,
                        &output_path,
                        cancel_bb,
                        |done, total| {
                            let mut s = lock(state);
                            s.blackbox = BlackboxState::Downloading { done, total };
                        },
                    );
                    match res {
                        Ok(dl) => {
                            let mut s = lock(state);
                            s.blackbox = BlackboxState::Done(dl);
                            s.sent = link.sent;
                            s.refused = link.refused;
                        }
                        Err(blackbox::DownloadError::Cancelled) => {
                            lock(state).blackbox = BlackboxState::Cancelled;
                        }
                        Err(blackbox::DownloadError::LinkGone(msg)) => {
                            let e = blackbox::DownloadError::LinkGone(msg);
                            lock(state).blackbox = BlackboxState::Failed(e.message());
                            crate::logbuf::warn("bench", &format!("blackbox_failed err={e:?}"));
                            return Err(SessionEnd::Gone);
                        }
                        Err(e) => {
                            lock(state).blackbox = BlackboxState::Failed(e.message());
                            crate::logbuf::warn("bench", &format!("blackbox_failed err={e:?}"));
                        }
                    }
                    last = Instant::now();
                }
            }
        }

        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;
        read_live(&mut link, &mut r, tick, dt).map_err(gone)?;
        {
            let mut s = lock(state);
            if tick.is_multiple_of(5) || r.axis_test.is_running() {
                s.checks = checks::run(&r, &METEOR75_PRO);
            }
            s.reading = r.clone();
            s.sent = link.sent;
            s.refused = link.refused;
            *ever_live = true;
            s.port_busy = false;
            s.waiting_elapsed_s = 0.0;
            s.phase = Phase::Live;
        }
        std::thread::sleep(PERIOD.saturating_sub(now.elapsed()));
    }
    Ok(())
}

fn sleep_unless(stop: &AtomicBool, total: Duration) {
    let t0 = Instant::now();
    while !stop.load(Ordering::Relaxed) && t0.elapsed() < total {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Etiqueta neutra del estado, igual en todos los idiomas.
pub fn estado_label(e: Estado) -> &'static str {
    match e {
        Estado::Pass => "PASS",
        Estado::Warn => "WARN",
        Estado::Fail => "FAIL",
        Estado::Na => "N/A",
    }
}

/// Informe JSON. Los identificadores de la unidad van solo como resumen.
pub fn report_json(s: &BenchState, p: &Profile, when: &str) -> serde_json::Value {
    serde_json::json!({
        "informe": "cometa-banco-usb",
        "version_cometa": crate::VERSION,
        "fecha": when,
        "perfil": p.name,
        "solo_lectura": true,
        "peticiones": { "enviadas": s.sent, "rechazadas": s.refused },
        "estado_global": estado_label(checks::overall(&s.checks)),
        "comprobaciones": s.checks,
        "lecturas": s.reading,
        "blackbox": s.blackbox,
    })
}

/// Informe Markdown en el idioma de la UI (`tr` traduce cada texto fijo).
pub fn report_markdown(
    s: &BenchState,
    p: &Profile,
    when: &str,
    tr: &dyn Fn(&str) -> String,
) -> String {
    let r = &s.reading;
    let dash = || "—".to_string();
    let mut md = format!(
        "# {} · {}\n\n{when}\n\n> {}\n\n",
        tr("Informe del banco USB"),
        p.name,
        tr(NOTICE)
    );
    md.push_str(&format!("## {}\n\n", tr("Controladora")));
    let board = r.board.clone().unwrap_or_default();
    for (k, v) in [
        (
            "Firmware",
            format!(
                "{} {}",
                r.variant.clone().unwrap_or_else(dash),
                r.version.map_or_else(dash, proto::version_text)
            ),
        ),
        (
            "API MSP",
            r.api.map_or_else(dash, |a| format!("{}.{}", a.0, a.1)),
        ),
        (
            "Placa",
            format!(
                "{} · {} · {}",
                board.board_name, board.board_id, board.manufacturer
            ),
        ),
        (
            "UID",
            r.uid_hash.as_ref().map_or_else(dash, |h| format!("#{h}")),
        ),
        (
            "Serie USB",
            r.usb_serial_hash
                .as_ref()
                .map_or_else(dash, |h| format!("#{h}")),
        ),
    ] {
        md.push_str(&format!("- {}: {v}\n", tr(k)));
    }
    md.push_str(&format!(
        "\n{}: **{}**\n\n## {}\n\n| ID | {} | | {} | {} |\n|---|---|---|---|---|\n",
        tr("Estado global"),
        estado_label(checks::overall(&s.checks)),
        tr("Comprobaciones"),
        tr("Comprobación"),
        tr("Valor"),
        tr("Explicación"),
    ));
    for c in &s.checks {
        let mut text = tr(c.explicacion);
        if !c.accion.is_empty() {
            text = format!("{text} {}", tr(c.accion));
        }
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            c.id,
            tr(c.titulo),
            estado_label(c.estado),
            tr(&c.valor),
            text
        ));
    }
    md.push_str(&format!("\n## {}\n\n", tr("Banderas de armado")));
    let flags = r.flags();
    if flags.is_empty() {
        md.push_str("- —\n");
    }
    for f in flags {
        let (e, text) = checks::flag_verdict(&f, r);
        md.push_str(&format!("- {f} ({}): {}\n", estado_label(e), tr(text)));
    }
    if let BlackboxState::Done(dl) = &s.blackbox {
        md.push_str(&format!("\n## {}\n\n", tr("Caja negra descargada")));
        md.push_str(&format!(
            "- SHA-256: `{}` ({} B · {} {})\n",
            dl.sha256,
            dl.bytes,
            dl.logs.len(),
            tr("registros")
        ));
        for log in &dl.logs {
            let dt = log.log_start_datetime.as_deref().unwrap_or("Sin RTC");
            let vbat = log
                .vbatref_cv
                .map_or_else(dash, |cv| format!("{:.2} V", cv as f32 / 100.0));
            md.push_str(&format!(
                "- #{}: offset {} · {} B · {} · vbatref {}\n",
                log.index, log.offset, log.size_bytes, dt, vbat
            ));
        }
    }
    md.push_str(&format!(
        "\n{}: {} · {}: {}\n",
        tr("Peticiones MSP"),
        s.sent,
        tr("rechazadas por la lista blanca"),
        s.refused
    ));
    md
}

#[cfg(test)]
mod tests {
    use super::*;
    use mock::{MockFc, MockLog, Scenario};

    fn port() -> BenchPort {
        BenchPort {
            name: "/dev/mock".into(),
            vid: 0x0483,
            pid: 0x5740,
            product: None,
            serial_hash: Some(link::short_hash(b"serial")),
        }
    }

    fn wait(bench: &Bench, what: impl Fn(&BenchState) -> bool) -> BenchState {
        let t0 = Instant::now();
        loop {
            let s = bench.snapshot();
            if what(&s) || t0.elapsed() > Duration::from_secs(5) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Un FC que se desenchufa a mitad y vuelve (incluso con otro nombre COM):
    /// el banco espera y reconecta, y en todo ese rato solo envía lecturas de la lista blanca.
    #[test]
    fn worker_survives_unplug_and_replug_and_only_reads() {
        let logs: Arc<Mutex<Vec<Arc<Mutex<MockLog>>>>> = Arc::default();
        let plugged = Arc::new(AtomicBool::new(true));
        let (l, p) = (logs.clone(), plugged.clone());
        let opener: Opener = Box::new(move |cur| {
            if !p.load(Ordering::Relaxed) {
                return Err(OpenError::NotFound(cur.name.clone()));
            }
            let n = lock(&l).len();
            let mut found = cur.clone();
            if n > 0 {
                // Simula renumeración COM en Windows tras volver el USB.
                found.name = "/dev/mock-renumbered".into();
            }
            let fc = MockFc::new(Scenario::usb_only());
            lock(&l).push(fc.log());
            Ok((found, Box::new(fc)))
        });
        let mut bench = Bench::default();
        bench.connect_with(port(), opener);
        let s = wait(&bench, |s| s.phase == Phase::Live && s.checks.len() == 22);
        assert_eq!(s.phase, Phase::Live);
        assert_eq!(s.reading.usb_serial_hash, port().serial_hash);
        // Desenchufar: el mock rompe el puerto y el opener deja de encontrarlo.
        plugged.store(false, Ordering::Relaxed);
        lock(&lock(&logs)[0]).unplugged = true;
        let s = wait(&bench, |s| s.phase == Phase::Waiting);
        assert_eq!(s.phase, Phase::Waiting);
        assert_eq!(s.reconnects, 1);
        assert!(s.checks.is_empty() && s.reading.status.is_none());
        plugged.store(true, Ordering::Relaxed);
        let s = wait(&bench, |s| s.phase == Phase::Live && lock(&logs).len() == 2);
        assert_eq!(s.phase, Phase::Live);
        assert_eq!(
            s.port.as_ref().map(|p| p.name.as_str()),
            Some("/dev/mock-renumbered")
        );
        assert!(bench.active());
        bench.disconnect();
        assert!(!bench.active());
        assert_eq!(bench.snapshot().phase, Phase::Idle);
        for log in lock(&logs).iter() {
            let received = lock(log).received.clone();
            assert!(!received.is_empty());
            assert!(
                received.iter().all(|c| link::is_allowed(*c)),
                "{received:?}"
            );
        }
    }

    #[test]
    fn disconnect_does_not_block_on_a_busy_worker() {
        let entered = Arc::new(AtomicBool::new(false));
        let e = entered.clone();
        let opener: Opener = Box::new(move |cur| {
            e.store(true, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(800));
            Err(OpenError::NotFound(cur.name.clone()))
        });
        let mut bench = Bench::default();
        bench.connect_with(port(), opener);
        while !entered.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let t0 = Instant::now();
        bench.disconnect();
        assert!(
            t0.elapsed() < Duration::from_millis(300),
            "{:?}",
            t0.elapsed()
        );
        assert!(!bench.active());
        assert_eq!(bench.snapshot().phase, Phase::Idle);
        // The stopping worker cannot overwrite the idle state when it wakes.
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(bench.snapshot().phase, Phase::Idle);
    }

    #[test]
    fn worker_fails_cleanly_when_reenumeration_times_out() {
        let logs: Arc<Mutex<Vec<Arc<Mutex<MockLog>>>>> = Arc::default();
        let plugged = Arc::new(AtomicBool::new(true));
        let (l, p) = (logs.clone(), plugged.clone());
        let opener: Opener = Box::new(move |cur| {
            if !p.load(Ordering::Relaxed) {
                return Err(OpenError::NotFound(cur.name.clone()));
            }
            let fc = MockFc::new(Scenario::usb_only());
            lock(&l).push(fc.log());
            Ok((cur.clone(), Box::new(fc)))
        });
        let mut bench = Bench::default();
        bench.connect_with_timeouts(
            port(),
            opener,
            Duration::from_millis(120),
            Duration::from_millis(25),
        );
        let s = wait(&bench, |s| s.phase == Phase::Live);
        assert_eq!(s.phase, Phase::Live);
        plugged.store(false, Ordering::Relaxed);
        lock(&lock(&logs)[0]).unplugged = true;
        let s = wait(&bench, |s| matches!(s.phase, Phase::Failed(_)));
        match &s.phase {
            Phase::Failed(msg) => assert!(msg.contains("no ha vuelto"), "{msg}"),
            other => panic!("esperaba Failed tras timeout, obtuve {other:?}"),
        }
    }

    #[test]
    fn silent_bridge_cannot_keep_publishing_the_last_pose() {
        let fc = MockFc::new(Scenario::usb_only());
        let log = fc.log();
        let mut link = FcLink::new(Box::new(fc));
        let mut reading = Reading::default();
        read_live(&mut link, &mut reading, 0, 0.).unwrap();
        assert!(reading.attitude.is_some());
        lock(&log).silent = true;
        assert!(matches!(
            read_live(&mut link, &mut reading, 1, 0.05),
            Err(LinkError::Timeout(_))
        ));
    }

    #[test]
    fn a_reopened_port_without_msp_does_not_extend_the_reconnect_window() {
        let live = MockFc::new(Scenario::usb_only());
        let log = live.log();
        let mut first = Some(live);
        let mut bench = Bench::default();
        bench.connect_with_timeouts(
            port(),
            Box::new(move |cur| {
                let fc = first.take().unwrap_or_else(|| {
                    let fc = MockFc::new(Scenario::usb_only());
                    lock(&fc.log()).unplugged = true;
                    fc
                });
                Ok((cur.clone(), Box::new(fc)))
            }),
            Duration::from_millis(140),
            Duration::from_millis(25),
        );
        wait(&bench, |s| s.phase == Phase::Live);
        lock(&log).unplugged = true;
        let ended = wait(&bench, |s| matches!(s.phase, Phase::Failed(_)));
        assert!(matches!(ended.phase, Phase::Failed(_)));
        assert_eq!(ended.reconnects, 1);
        assert!(ended.checks.is_empty());
    }

    #[test]
    fn a_busy_port_reports_specific_message() {
        let mut bench = Bench::default();
        bench.connect_with(port(), Box::new(|_| Err(OpenError::Busy("COM4".into()))));
        let s = wait(&bench, |s| matches!(s.phase, Phase::Failed(_)));
        assert!(s.port_busy);
        match s.phase {
            Phase::Failed(msg) => {
                assert!(msg.contains("Puerto ocupado (COM4)"), "{msg}");
                assert!(msg.contains("Betaflight Configurator"), "{msg}");
            }
            other => panic!("esperaba Failed, obtuve {other:?}"),
        }
    }

    #[test]
    fn a_silent_port_is_not_msp() {
        let mut bench = Bench::default();
        bench.connect_with(
            port(),
            Box::new(|cur| {
                let mut fc = MockFc::new(Scenario::usb_only());
                fc.v1_only = true;
                // Ni v2 ni v1: un puerto que no habla MSP (CLI abierto, otra cosa).
                Ok((cur.clone(), Box::new(Silent(fc))))
            }),
        );
        let s = wait(&bench, |s| matches!(s.phase, Phase::Failed(_)));
        assert_eq!(s.phase, Phase::Failed("La placa no contesta".into()));
    }

    #[test]
    fn worker_downloads_blackbox_with_port_exclusivity() {
        let mut bbl = b"H Product:Blackbox flight data recorder\n\
            H Log start datetime:2026-03-07T11:22:22.000+00:00\n\
            H vbatref:403\n\
            payload-zero"
            .to_vec();
        bbl.resize(5000, 0xFF);
        bbl.extend_from_slice(
            b"H Product:Blackbox flight data recorder\n\
              H Log start datetime:0000-01-01T00:00:00.000+00:00\n\
              H vbatref:422\n\
              payload-one",
        );

        let logs: Arc<Mutex<Vec<Arc<Mutex<MockLog>>>>> = Arc::default();
        let l = logs.clone();
        let bbl_clone = bbl.clone();
        let opener: Opener = Box::new(move |cur| {
            let mut sc = Scenario::usb_only();
            sc.flash_used = bbl_clone.len() as u32;
            sc.flash_data = bbl_clone.clone();
            sc.flash_max_chunk = 2048;
            let fc = MockFc::new(sc);
            lock(&l).push(fc.log());
            Ok((cur.clone(), Box::new(fc)))
        });

        let mut bench = Bench::default();
        bench.connect_with(port(), opener);
        let s = wait(&bench, |s| {
            s.phase == Phase::Live && s.reading.flash.is_some()
        });
        assert_eq!(s.phase, Phase::Live);

        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("flight.bbl");
        bench.start_blackbox_download(out.clone());
        let s = wait(&bench, |s| matches!(s.blackbox, BlackboxState::Done(_)));
        match &s.blackbox {
            BlackboxState::Done(dl) => {
                assert!(dl.verified);
                assert_eq!(dl.bytes, bbl.len());
                assert_eq!(dl.sha256, crate::update::sha256_hex(&bbl));
                assert_eq!(dl.logs.len(), 2);
                assert_eq!(dl.logs[0].vbatref_cv, Some(403));
                assert_eq!(dl.logs[1].vbatref_cv, Some(422));
                assert_eq!(dl.logs[1].log_start_datetime, None);
            }
            other => panic!("esperaba Done, obtuve {other:?}"),
        }
        bench.disconnect();
        let received = lock(&lock(&logs)[0]).received.clone();
        assert!(received.contains(&cmd::DATAFLASH_READ));
        assert!(received.iter().all(|c| link::is_allowed(*c)));
    }

    struct Silent(MockFc);
    impl std::io::Read for Silent {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::TimedOut.into())
        }
    }
    impl std::io::Write for Silent {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn report_masks_the_unit_ids() {
        let reading = checks::tests_support::reading(&Scenario::usb_only());
        let state = BenchState {
            phase: Phase::Live,
            port: Some(port()),
            port_busy: false,
            waiting_elapsed_s: 0.0,
            checks: checks::run(&reading, &METEOR75_PRO),
            reading: Reading {
                usb_serial_hash: port().serial_hash,
                ..reading
            },
            blackbox: BlackboxState::Idle,
            sent: 30,
            refused: 0,
            reconnects: 0,
        };
        let md = report_markdown(&state, &METEOR75_PRO, "2026-12-13 20:00", &|s| {
            s.to_string()
        });
        let uid = link::short_hash(b"MOCK-UID-001");
        let usb = link::short_hash(b"serial");
        let golden = format!(
            "# Informe del banco USB · Meteor75 Pro P1 / HD\n\n2026-12-13 20:00\n\n> {NOTICE}\n\n\
             ## Controladora\n\n\
             - Firmware: BTFL 4.5.3\n\
             - API MSP: 1.46\n\
             - Placa: BETAFPVG473 · SG47 · BEFH\n\
             - UID: #{uid}\n\
             - Serie USB: #{usb}\n\n\
             Estado global: **WARN**\n"
        );
        assert!(md.starts_with(&golden), "{md}");
        assert!(md.contains("| B08 | Banderas de armado | PASS | RXLOSS DSHOT_TELEM |"));
        assert!(md.contains("- RXLOSS (PASS): No llega señal del receptor."));
        let json = report_json(&state, &METEOR75_PRO, "2026-12-13 20:00").to_string();
        assert!(json.contains(&uid) && json.contains(&usb));
        for text in [&md, &json] {
            assert!(!text.contains("MOCK-UID-001"), "UID en claro");
            assert!(!text.contains("ZZZZ"), "firma de la placa");
        }
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["solo_lectura"], true);
        assert_eq!(v["comprobaciones"].as_array().unwrap().len(), 22);
        assert_eq!(v["lecturas"]["uid_hash"], uid.as_str());
    }

    #[test]
    fn a_report_never_carries_the_folders_of_the_user() {
        let mut state = mock_state(Scenario::usb_only());
        state.blackbox = BlackboxState::Done(BlackboxDownload {
            path: PathBuf::from("/Users/someone/Downloads/blackbox.bbl"),
            bytes: 1,
            sha256: "0".into(),
            verified: true,
            logs: Vec::new(),
        });
        let json = report_json(&state, &METEOR75_PRO, "now").to_string();
        assert!(json.contains("blackbox.bbl") && !json.contains("someone"));
    }

    #[test]
    fn a_battery_that_stops_answering_grows_old() {
        let mut link = FcLink::new(Box::new(MockFc::new(Scenario::with_battery())));
        let mut r = Reading::default();
        read_static(&mut link, &mut r).unwrap();
        read_live(&mut link, &mut r, 0, 0.04).unwrap();
        assert_eq!(r.power_age_s, 0.0);
        (1..10).for_each(|tick| read_live(&mut link, &mut r, tick, 0.5).unwrap());
        assert!(r.power_age_s > 4.0 && r.battery.is_some());
    }

    #[test]
    fn a_port_without_permission_says_how_to_get_it() {
        let error = OpenError::Other("Permission denied (os error 13)".into());
        assert!(!error.is_busy() && error.message().contains("dialout"));
    }
}
