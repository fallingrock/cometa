//! Banco USB: revisión de solo lectura de una FC Betaflight por el VCP.
//!
//! Decisión de José (13-dic-2026): lectura pura. El banco no escribe nada en
//! la FC: ni `MSP_SET_ARMING_DISABLED`, ni CLI, ni canales RC, ni motores, ni
//! reinicios, calibraciones o borrados. Lo garantiza la lista blanca de
//! [`link::ALLOWED`]. No es una sesión de vuelo: vive en su propio hilo, al
//! lado del `Controller`, y publica un [`BenchState`].

pub mod checks;
pub mod link;
#[cfg(test)]
mod mock;
pub mod proto;

pub use checks::{Check, Estado, Profile, Reading, METEOR75_PRO, NOTICE};
pub use link::{list_ports, BenchPort};

use link::{FcLink, LinkError, Transport, REPLY_TIMEOUT};
use proto::cmd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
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
    /// No se pudo abrir el puerto o la FC no contesta por MSP.
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct BenchState {
    pub phase: Phase,
    pub port: Option<BenchPort>,
    pub reading: Reading,
    pub checks: Vec<Check>,
    /// Peticiones enviadas y rechazadas por la lista blanca.
    pub sent: u64,
    pub refused: u64,
    pub reconnects: u32,
}

type Opener = Box<dyn FnMut(&BenchPort) -> Result<Box<dyn Transport>, String> + Send>;

/// Abre el puerto que sea la misma unidad: tras reenumerar, el nombre puede
/// cambiar, así que se busca por el resumen del número de serie USB.
fn reopen(port: &BenchPort) -> Result<Box<dyn Transport>, String> {
    let found = list_ports().into_iter().find(|p| match &port.serial_hash {
        Some(h) => p.serial_hash.as_ref() == Some(h),
        None => p.name == port.name,
    });
    match found {
        Some(p) => link::open(&p.name),
        None => Err("el puerto no está".into()),
    }
}

#[derive(Default)]
pub struct Bench {
    state: Arc<Mutex<BenchState>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Bench {
    /// Conecta con la FC de `port`. Solo se llama desde un botón de la UI.
    pub fn connect(&mut self, port: BenchPort) {
        self.connect_with(port, Box::new(reopen));
    }

    fn connect_with(&mut self, port: BenchPort, opener: Opener) {
        self.disconnect();
        self.stop = Arc::new(AtomicBool::new(false));
        *lock(&self.state) = BenchState {
            phase: Phase::Connecting,
            port: Some(port.clone()),
            ..Default::default()
        };
        let (state, stop) = (self.state.clone(), self.stop.clone());
        self.worker = std::thread::Builder::new()
            .name("bench".into())
            .spawn(move || worker(port, opener, state, stop))
            .ok();
    }

    pub fn disconnect(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        lock(&self.state).phase = Phase::Idle;
    }

    /// ¿Hay un trabajador en marcha (conectando, en vivo o esperando)?
    pub fn active(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    pub fn snapshot(&self) -> BenchState {
        lock(&self.state).clone()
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
        Err(LinkError::Timeout(_) | LinkError::Unsupported(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Saludo y datos que no cambian mientras está enchufado.
pub(crate) fn read_static(link: &mut FcLink, r: &mut Reading) -> Result<(), LinkError> {
    r.api = Some(link.handshake()?);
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
    r.serial = get(link, cmd::CF_SERIAL_CONFIG)?.map(|d| proto::cf_serial_config(&d));
    r.battery_config = get(link, cmd::BATTERY_CONFIG)?.and_then(|d| proto::battery_config(&d));
    r.arming = get(link, cmd::ARMING_CONFIG)?.and_then(|d| proto::arming_config(&d));
    Ok(())
}

/// Lecturas en vivo. Actitud e IMU en cada vuelta; el estado cada 3; batería
/// y ESC cada 10; la flash cada 100 (la vuelta 0 lo lee todo).
pub(crate) fn read_live(
    link: &mut FcLink,
    r: &mut Reading,
    tick: u64,
    dt_s: f32,
) -> Result<(), LinkError> {
    if let Some(a) = opt(link, cmd::ATTITUDE)?.and_then(|d| proto::attitude(&d)) {
        r.attitude = Some(a);
    }
    if let Some(i) = opt(link, cmd::RAW_IMU)?.and_then(|d| proto::raw_imu(&d)) {
        r.push_imu(i);
    }
    if tick.is_multiple_of(3) {
        r.status = opt(link, cmd::STATUS_EX)?.and_then(|d| proto::status(&d));
    }
    r.age_flags(dt_s);
    if tick.is_multiple_of(10) {
        r.analog = opt(link, cmd::ANALOG)?.and_then(|d| proto::analog(&d));
        r.battery = opt(link, cmd::BATTERY_STATE)?.and_then(|d| proto::battery_state(&d));
        r.motors = opt(link, cmd::MOTOR_TELEMETRY)?.and_then(|d| proto::motor_telemetry(&d));
    }
    if tick.is_multiple_of(100) {
        r.flash = opt(link, cmd::DATAFLASH_SUMMARY)?.and_then(|d| proto::dataflash_summary(&d));
    }
    Ok(())
}

/// Periodo de lectura en vivo (~25 Hz).
const PERIOD: Duration = Duration::from_millis(40);
/// Espera entre intentos mientras el puerto no vuelve.
const RETRY: Duration = Duration::from_millis(500);

fn worker(
    port: BenchPort,
    mut opener: Opener,
    state: Arc<Mutex<BenchState>>,
    stop: Arc<AtomicBool>,
) {
    let mut ever_live = false;
    while !stop.load(Ordering::Relaxed) {
        let outcome = opener(&port)
            .map_err(SessionEnd::Open)
            .and_then(|io| session(FcLink::new(io), &port, &state, &stop, &mut ever_live));
        let phase = match outcome {
            Ok(()) => break, // parado por el usuario
            // Antes de la primera conexión buena, un fallo es definitivo
            // (puerto ocupado, no es Betaflight…); después, es un reinicio o
            // un tirón del cable y se espera a que vuelva.
            Err(SessionEnd::Open(e)) if !ever_live => Phase::Failed(e),
            Err(SessionEnd::NoMsp) if !ever_live => {
                Phase::Failed("la FC no contesta por MSP".into())
            }
            Err(_) => Phase::Waiting,
        };
        let done = matches!(phase, Phase::Failed(_));
        {
            let mut s = lock(&state);
            if phase == Phase::Waiting && s.phase == Phase::Live {
                s.reconnects += 1;
            }
            s.phase = phase;
        }
        if done {
            break;
        }
        sleep_unless(&stop, RETRY);
    }
}

enum SessionEnd {
    Open(String),
    NoMsp,
    Gone,
}

fn session(
    mut link: FcLink,
    port: &BenchPort,
    state: &Mutex<BenchState>,
    stop: &AtomicBool,
    ever_live: &mut bool,
) -> Result<(), SessionEnd> {
    let gone = |e: LinkError| match e {
        LinkError::Gone(_) => SessionEnd::Gone,
        _ => SessionEnd::NoMsp,
    };
    let mut r = Reading {
        usb_serial_hash: port.serial_hash.clone(),
        ..Default::default()
    };
    read_static(&mut link, &mut r).map_err(gone)?;
    *ever_live = true;
    lock(state).phase = Phase::Live;
    let mut last = Instant::now();
    for tick in 0u64.. {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;
        read_live(&mut link, &mut r, tick, dt).map_err(gone)?;
        {
            let mut s = lock(state);
            if tick % 5 == 0 {
                s.checks = checks::run(&r, &METEOR75_PRO);
            }
            s.reading = r.clone();
            s.sent = link.sent;
            s.refused = link.refused;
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

    /// Un FC que se desenchufa a mitad y vuelve: el banco espera y reconecta,
    /// y en todo ese rato el FC solo ha recibido lecturas de la lista blanca.
    #[test]
    fn worker_survives_unplug_and_replug_and_only_reads() {
        let logs: Arc<Mutex<Vec<Arc<Mutex<MockLog>>>>> = Arc::default();
        let plugged = Arc::new(AtomicBool::new(true));
        let (l, p) = (logs.clone(), plugged.clone());
        let opener: Opener = Box::new(move |_| {
            if !p.load(Ordering::Relaxed) {
                return Err("el puerto no está".into());
            }
            let fc = MockFc::new(Scenario::usb_only());
            lock(&l).push(fc.log());
            Ok(Box::new(fc))
        });
        let mut bench = Bench::default();
        bench.connect_with(port(), opener);
        let s = wait(&bench, |s| s.phase == Phase::Live && s.checks.len() == 20);
        assert_eq!(s.phase, Phase::Live);
        assert_eq!(s.reading.usb_serial_hash, port().serial_hash);
        // Desenchufar: el mock rompe el puerto y el opener deja de encontrarlo.
        plugged.store(false, Ordering::Relaxed);
        lock(&lock(&logs)[0]).unplugged = true;
        let s = wait(&bench, |s| s.phase == Phase::Waiting);
        assert_eq!(s.phase, Phase::Waiting);
        assert_eq!(s.reconnects, 1);
        plugged.store(true, Ordering::Relaxed);
        let s = wait(&bench, |s| s.phase == Phase::Live && lock(&logs).len() == 2);
        assert_eq!(s.phase, Phase::Live);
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
    fn a_port_that_cannot_be_opened_fails_once() {
        let mut bench = Bench::default();
        bench.connect_with(port(), Box::new(|_| Err("ocupado".into())));
        let s = wait(&bench, |s| matches!(s.phase, Phase::Failed(_)));
        assert_eq!(s.phase, Phase::Failed("ocupado".into()));
    }

    #[test]
    fn a_silent_port_is_not_msp() {
        let mut bench = Bench::default();
        bench.connect_with(
            port(),
            Box::new(|_| {
                let mut fc = MockFc::new(Scenario::usb_only());
                fc.v1_only = true;
                // Ni v2 ni v1: un puerto que no habla MSP (CLI abierto, otra cosa).
                Ok(Box::new(Silent(fc)))
            }),
        );
        let s = wait(&bench, |s| matches!(s.phase, Phase::Failed(_)));
        assert_eq!(s.phase, Phase::Failed("la FC no contesta por MSP".into()));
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
            checks: checks::run(&reading, &METEOR75_PRO),
            reading: Reading {
                usb_serial_hash: port().serial_hash,
                ..reading
            },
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
        assert_eq!(v["comprobaciones"].as_array().unwrap().len(), 20);
        assert_eq!(v["lecturas"]["uid_hash"], uid.as_str());
    }
}
