//! Where the pilot stands and where the drone was last seen.
//!
//! A USB GNSS receiver (NMEA 0183, RTK when the receiver has it) comes first;
//! the Windows location service and an internet (IP) lookup are optional
//! fallbacks. Receiver and Windows positions stay on this device; the IP
//! fallback asks a public geolocation service with the public IP.
use crate::ports;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Receiver,
    Windows,
    Internet,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    pub alt_m: Option<f64>,
    /// Horizontal error in metres: reported (GST, Windows) or estimated from HDOP.
    pub accuracy_m: f64,
    pub reported: bool,
    /// NMEA GGA quality: 1 GPS, 2 DGPS/SBAS, 4 RTK fixed, 5 RTK float.
    pub quality: u8,
    pub sats: Option<u8>,
    pub source: Source,
    pub at: Instant,
}

impl Fix {
    pub fn point(&self) -> [f64; 2] {
        [self.lat, self.lon]
    }
    /// Spanish parts joined by " · " so the interface can translate each one.
    pub fn label(&self) -> String {
        let mut parts = vec![match self.source {
            Source::Receiver => "Receptor GNSS",
            Source::Windows => "Ubicación de Windows",
            Source::Internet => "Ubicación por internet (IP)",
        }
        .to_owned()];
        if self.source == Source::Receiver {
            parts.push(
                match self.quality {
                    4 => "RTK fijo",
                    5 => "RTK flotante",
                    2 | 9 => "DGPS",
                    6 => "Estimada",
                    _ => "GPS",
                }
                .into(),
            );
        }
        let sign = if self.reported { "±" } else { "≈±" };
        parts.push(if self.accuracy_m >= 1000. {
            format!("{sign}{:.0} km", self.accuracy_m / 1000.)
        } else if self.accuracy_m < 1. {
            format!("{sign}{:.2} m", self.accuracy_m)
        } else {
            format!("{sign}{:.0} m", self.accuracy_m)
        });
        if let Some(n) = self.sats {
            parts.push(format!("{n} sat"));
        }
        parts.join(" · ")
    }
    /// Good enough to measure from. One from the internet, good to kilometres, only
    /// says which town the pilot is in.
    pub fn is_precise(&self) -> bool {
        self.accuracy_m <= 100.
    }
    /// Receiver updates every second; Windows can cache; IP is a coarse last resort.
    pub fn is_fresh(&self) -> bool {
        let limit = match self.source {
            Source::Receiver => Duration::from_secs(10),
            Source::Windows => Duration::from_secs(180),
            Source::Internet => Duration::from_secs(6 * 3600),
        };
        self.at.elapsed() < limit
    }
}

/// The text between `$` and `*` when the checksum matches.
fn sentence(line: &str) -> Option<&str> {
    let (data, sum) = line.trim().strip_prefix('$')?.split_once('*')?;
    let want = u8::from_str_radix(sum.get(..2)?, 16).ok()?;
    (data.bytes().fold(0, |a, b| a ^ b) == want).then_some(data)
}

fn degrees(value: &str, hemisphere: &str, whole: usize) -> Option<f64> {
    let d: f64 = value.get(..whole)?.parse().ok()?;
    let m: f64 = value.get(whole..)?.parse().ok()?;
    if !(0.0..60.0).contains(&m) {
        return None;
    }
    match hemisphere {
        "N" | "E" => Some(d + m / 60.),
        "S" | "W" => Some(-(d + m / 60.)),
        _ => None,
    }
}

/// Typical horizontal error for a fix type when the receiver reports none.
fn estimate(quality: u8, hdop: Option<f64>) -> f64 {
    let h = hdop.filter(|h| h.is_finite() && *h > 0.).unwrap_or(2.);
    match quality {
        4 => 0.03,
        5 => 0.5,
        2 | 9 => h.max(0.8),
        _ => (h * 2.5).max(1.5),
    }
}

#[derive(Default)]
pub struct Nmea {
    gst: Option<(Instant, f64)>,
}

impl Nmea {
    /// One line in, a fix out for every valid position report (GGA). GST, sent
    /// by survey and RTK receivers, replaces the HDOP estimate with a measurement.
    pub fn feed(&mut self, line: &str, at: Instant) -> Option<Fix> {
        let f: Vec<&str> = sentence(line)?.split(',').collect();
        match f.first()?.get(2..)? {
            "GST" if f.len() >= 8 => {
                let (lat, lon): (f64, f64) = (f[6].parse().ok()?, f[7].parse().ok()?);
                let error = lat.hypot(lon);
                self.gst = error.is_finite().then_some((at, error));
                None
            }
            "GGA" if f.len() >= 10 => {
                let quality: u8 = f[6].parse().ok()?;
                // 0 no fix, 7 manual input, 8 simulator.
                if matches!(quality, 0 | 7 | 8) {
                    return None;
                }
                let lat = degrees(f[2], f[3], 2).filter(|v| v.abs() <= 90.)?;
                let lon = degrees(f[4], f[5], 3).filter(|v| v.abs() <= 180.)?;
                let reported = self
                    .gst
                    .filter(|(t, _)| at.saturating_duration_since(*t) < Duration::from_millis(2500))
                    .map(|g| g.1);
                Some(Fix {
                    lat,
                    lon,
                    alt_m: f[9].parse().ok(),
                    accuracy_m: reported.unwrap_or_else(|| estimate(quality, f[8].parse().ok())),
                    reported: reported.is_some(),
                    quality,
                    sats: f[7].parse().ok(),
                    source: Source::Receiver,
                    at,
                })
            }
            _ => None,
        }
    }
}

const BAUDS: [u32; 4] = [9600, 38400, 115200, 4800];
const NO_NMEA: &str = "Sin datos NMEA";
const NO_DATA: &str = "Sin datos";
const NO_FIX: &str = "Sin fijación";
/// Valid sentences but no position for this long: no sky view or a cold start.
const NO_FIX_AFTER: Duration = Duration::from_secs(10);
/// A saved port that stayed silent is tried again after this long.
const RETRY_SILENT: Duration = Duration::from_secs(30);

/// Serial ports whose USB vendor only makes GNSS receivers (u-blox, Septentrio,
/// NovAtel). Opening any other port could take it from a flight controller.
pub fn receivers() -> Vec<String> {
    serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) if matches!(u.vid, 0x1546 | 0x152a | 0x09d7) => {
                Some(p.port_name)
            }
            _ => None,
        })
        .collect()
}

/// Listens to every other port for valid NMEA. Only on an explicit request: a
/// flight controller loses its port while it is open here. It is still a probe,
/// so the gate skips controllers, USB-serial bridges and unidentified ports.
pub fn probe(skip: &[String]) -> Option<String> {
    let list = serialport::available_ports().unwrap_or_default();
    for name in probe_ports(&list, skip) {
        for baud in BAUDS {
            let open = || ports::abrir(&name, baud, Duration::from_millis(250), false);
            // The previous receiver thread may still hold the port (exclusive on Windows).
            let Ok(mut dev) = open().or_else(|_| {
                std::thread::sleep(Duration::from_millis(400));
                open()
            }) else {
                break;
            };
            let start = Instant::now();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 256];
            while start.elapsed() < Duration::from_millis(1600) {
                if let Ok(n) = dev.read(&mut chunk) {
                    buf.extend_from_slice(&chunk[..n]);
                }
                if String::from_utf8_lossy(&buf)
                    .lines()
                    .any(|l| sentence(l).is_some())
                {
                    return Some(name);
                }
            }
        }
    }
    None
}

/// Ports a probe may listen to: what the gate allows without an explicit choice.
fn probe_ports(list: &[serialport::SerialPortInfo], skip: &[String]) -> Vec<String> {
    list.iter()
        .map(|p| p.port_name.clone())
        .filter(|name| !skip.contains(name) && ports::decidir(list, name, false).is_ok())
        .collect()
}

#[derive(Default)]
pub struct Pilot {
    receiver: Mutex<Option<Fix>>,
    windows: Mutex<Option<Fix>>,
    internet: Mutex<Option<Fix>>,
    status: Mutex<String>,
    stop: AtomicBool,
}

impl Pilot {
    /// `port`: a chosen serial port, or empty to open known GNSS receivers only.
    pub fn start(port: String, windows: bool, internet: bool) -> Arc<Self> {
        let pilot = Arc::new(Self::default());
        let worker = pilot.clone();
        let spawned = std::thread::Builder::new()
            .name("pilot-position".into())
            .spawn(move || worker.run(&port));
        if let Err(e) = spawned {
            pilot.say(e.to_string());
        }
        if windows || internet {
            let fallback = pilot.clone();
            let _ = std::thread::Builder::new()
                .name("pilot-fallback".into())
                .spawn(move || fallback.run_fallback(windows, internet));
        }
        pilot
    }
    /// Best fresh source: USB receiver, then the more accurate of Windows/IP.
    pub fn latest(&self) -> Option<Fix> {
        let get = |m: &Mutex<Option<Fix>>| {
            m.lock()
                .unwrap_or_else(|e| e.into_inner())
                .filter(Fix::is_fresh)
        };
        if let Some(fix) = get(&self.receiver) {
            return Some(fix);
        }
        match (get(&self.windows), get(&self.internet)) {
            (Some(w), Some(i)) => Some(if i.accuracy_m + 1. < w.accuracy_m {
                i
            } else {
                w
            }),
            (Some(f), None) | (None, Some(f)) => Some(f),
            (None, None) => None,
        }
    }
    /// Where the pilot stands, to measure from them.
    pub fn precise(&self) -> Option<Fix> {
        self.latest().filter(Fix::is_precise)
    }
    pub fn status(&self) -> String {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
    fn say(&self, text: impl Into<String>) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
    }
    fn set_at(&self, slot: &Mutex<Option<Fix>>, fix: Fix) {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(fix);
    }
    fn set_receiver(&self, fix: Fix) {
        self.set_at(&self.receiver, fix);
    }
    fn set_windows(&self, fix: Fix) {
        self.set_at(&self.windows, fix);
    }
    fn set_internet(&self, fix: Fix) {
        self.set_at(&self.internet, fix);
    }
    fn has_receiver(&self) -> bool {
        self.receiver
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|f| f.is_fresh())
    }
    fn sleep(&self, total: Duration) {
        let mut left = total;
        while !self.stop.load(Relaxed) && !left.is_zero() {
            let step = left.min(Duration::from_millis(100));
            std::thread::sleep(step);
            left = left.saturating_sub(step);
        }
    }
    fn run_fallback(&self, windows: bool, internet: bool) {
        let mut last_windows: Option<Instant> = None;
        let mut last_ip: Option<Instant> = None;
        while !self.stop.load(Relaxed) {
            // The fast IP lookup goes first: it gives an approximate position
            // while Windows (up to 8 s) is still answering.
            if internet && last_ip.is_none_or(|t| t.elapsed() >= Duration::from_secs(600)) {
                last_ip = Some(Instant::now());
                match internet_fix() {
                    Ok(fix) => self.set_internet(fix),
                    Err(e) if !self.has_receiver() && self.latest().is_none() => self.say(e),
                    Err(_) => {}
                }
            }
            if windows && last_windows.is_none_or(|t| t.elapsed() >= Duration::from_secs(15)) {
                last_windows = Some(Instant::now());
                match windows_fix() {
                    Ok(fix) => self.set_windows(fix),
                    Err(e) if !self.has_receiver() && self.latest().is_none() => self.say(e),
                    Err(_) => {}
                }
            }
            self.sleep(Duration::from_secs(1));
        }
    }
    fn run(&self, port: &str) {
        let mut silent_since: Option<Instant> = None;
        // Why the saved port rests: no NMEA, or the gate refused to open it.
        let mut rest_reason = String::from(NO_NMEA);
        while !self.stop.load(Relaxed) {
            let resting = silent_since.is_some_and(|t| t.elapsed() < RETRY_SILENT);
            let chosen = Some(port.to_owned()).filter(|p| !p.is_empty() && !resting);
            if let Some(name) = chosen.clone().or_else(|| receivers().into_iter().next()) {
                self.say(format!("Receptor GNSS · {name}"));
                if let Err(e) = self.stream(&name) {
                    // Windows renumbers COM ports: a saved port that opens but never
                    // speaks NMEA, or that the gate refuses, may now be the radio or
                    // the flight controller. Leave it alone for a while and fall
                    // back to known receivers.
                    let refused = [NO_NMEA, NO_DATA, ports::CONTROLADORA, ports::SOLO_ELEGIDO];
                    if refused.contains(&e.as_str()) && chosen.as_deref() == Some(name.as_str()) {
                        silent_since = Some(Instant::now());
                        rest_reason.clone_from(&e);
                    }
                    self.say(format!("Receptor GNSS · {name} · {e}"));
                }
            } else if resting {
                self.say(format!("Receptor GNSS · {port} · {rest_reason}"));
            } else if !self.has_receiver() {
                self.say("Sin receptor GNSS");
            }
            self.sleep(Duration::from_secs(2));
        }
    }
    /// Reads until the receiver goes silent, is unplugged or `stop` is set.
    fn stream(&self, port: &str) -> Result<(), String> {
        for baud in BAUDS {
            // A saved name is not a fresh choice: Windows renumbers COM ports.
            let mut dev = ports::abrir(port, baud, Duration::from_millis(300), false)?;
            let mut nmea = Nmea::default();
            let (mut buf, mut chunk) = (Vec::new(), [0u8; 512]);
            let (mut valid, mut synced) = (Instant::now(), false);
            let (mut fixed, mut waiting) = (Instant::now(), false);
            while !self.stop.load(Relaxed) {
                match dev.read(&mut chunk) {
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(e) => return Err(e.to_string()),
                }
                while let Some(end) = buf.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = buf.drain(..=end).collect();
                    let Ok(text) = std::str::from_utf8(&line) else {
                        continue;
                    };
                    if sentence(text).is_some() {
                        (valid, synced) = (Instant::now(), true);
                    }
                    if let Some(fix) = nmea.feed(text, Instant::now()) {
                        self.set_receiver(fix);
                        fixed = Instant::now();
                        if waiting {
                            waiting = false;
                            self.say(format!("Receptor GNSS · {port}"));
                        }
                    }
                }
                if buf.len() > 4096 {
                    buf.clear();
                }
                if valid.elapsed() > Duration::from_secs(if synced { 5 } else { 2 }) {
                    break;
                }
                if synced && fixed.elapsed() > NO_FIX_AFTER && !waiting {
                    self.say(format!("Receptor GNSS · {port} · {NO_FIX}"));
                    waiting = true;
                }
            }
            if synced || self.stop.load(Relaxed) {
                return Err(NO_DATA.into());
            }
        }
        Err(NO_NMEA.into())
    }
}

/// Public HTTPS IP geolocation; no account or key. Two providers for redundancy.
fn internet_fix() -> Result<Fix, String> {
    let rt = crate::runtime::io()?;
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .user_agent(concat!("Cometa/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())?;
        for (url, parse) in [
            (
                "https://ipwho.is/",
                parse_ipwho as fn(&serde_json::Value) -> Option<(f64, f64)>,
            ),
            ("https://ipapi.co/json/", parse_ipapi),
        ] {
            let Ok(res) = client.get(url).send().await else {
                continue;
            };
            if !res.status().is_success() {
                continue;
            }
            let Ok(value) = res.json::<serde_json::Value>().await else {
                continue;
            };
            if let Some((lat, lon)) = parse(&value) {
                return Ok(Fix {
                    lat,
                    lon,
                    alt_m: None,
                    // City-level: coarse on purpose, never used for flight safety.
                    accuracy_m: 5000.,
                    reported: false,
                    quality: 6,
                    sats: None,
                    source: Source::Internet,
                    at: Instant::now(),
                });
            }
        }
        Err("Sin ubicación por internet (IP)".into())
    })
}

fn parse_ipwho(v: &serde_json::Value) -> Option<(f64, f64)> {
    if !v.get("success").and_then(|x| x.as_bool()).unwrap_or(true) {
        return None;
    }
    if v.get("country_code").and_then(|x| x.as_str()) == Some("XX") {
        return None;
    }
    let pair = (v.get("latitude")?.as_f64()?, v.get("longitude")?.as_f64()?);
    valid_latlon(&pair).then_some(pair)
}

fn parse_ipapi(v: &serde_json::Value) -> Option<(f64, f64)> {
    if v.get("error").is_some_and(|e| !e.is_null() && e != false) {
        return None;
    }
    Some((v.get("latitude")?.as_f64()?, v.get("longitude")?.as_f64()?)).filter(valid_latlon)
}

fn valid_latlon(pair: &(f64, f64)) -> bool {
    let (lat, lon) = *pair;
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
        && (lat != 0.0 || lon != 0.0)
}

#[cfg(windows)]
fn windows_fix() -> Result<Fix, String> {
    use windows::Devices::Geolocation::{Geolocator, PositionAccuracy, PositionSource};
    use windows::Foundation::TimeSpan;
    let denied = |_| "La ubicación de Windows no está disponible o está desactivada".to_owned();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let geo = Geolocator::new().map_err(denied)?;
        geo.SetDesiredAccuracy(PositionAccuracy::High)
            .map_err(denied)?;
        // TimeSpan counts 100 ns: accept a 1 s old reading, wait 8 s at most.
        let pending = geo
            .GetGeopositionAsyncWithAgeAndTimeout(
                TimeSpan {
                    Duration: 10_000_000,
                },
                TimeSpan {
                    Duration: 80_000_000,
                },
            )
            .map_err(denied)?;
        let coordinate = pending
            .await
            .map_err(denied)?
            .Coordinate()
            .map_err(denied)?;
        let p = coordinate
            .Point()
            .and_then(|p| p.Position())
            .map_err(denied)?;
        let satellite = coordinate
            .PositionSource()
            .is_ok_and(|s| s == PositionSource::Satellite);
        Ok(Fix {
            lat: p.Latitude,
            lon: p.Longitude,
            alt_m: Some(p.Altitude).filter(|a| *a != 0.),
            accuracy_m: coordinate.Accuracy().map_err(denied)?,
            reported: true,
            quality: if satellite { 1 } else { 6 },
            sats: None,
            source: Source::Windows,
            at: Instant::now(),
        })
    })
}

#[cfg(not(windows))]
fn windows_fix() -> Result<Fix, String> {
    Err("La ubicación del sistema solo está disponible en Windows".into())
}

/// The drone's last good position: written every second while it is seen, so
/// a crash or a lost link still leaves where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastSeen {
    pub lat: f64,
    pub lon: f64,
    pub alt_m: f64,
    pub heading_deg: Option<f64>,
    pub speed_ms: Option<f64>,
    pub battery: Option<u8>,
    pub sats: u8,
    pub home: Option<[f64; 2]>,
    pub pilot: Option<[f64; 2]>,
    /// Local time, RFC 3339.
    pub time: String,
}

pub const LAST_FILE: &str = "ultima-posicion.json";

/// Local time `age` ago, for `LastSeen::time`: a position is as old as its data.
pub fn stamp(age: Duration) -> String {
    let at = chrono::Local::now() - chrono::TimeDelta::from_std(age).unwrap_or_default();
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}
const HEADER: &str =
    "time,lat,lon,alt_m,heading_deg,speed_ms,battery,sats,home_lat,home_lon,pilot_lat,pilot_lon";

pub fn last_seen(dir: &Path) -> Option<LastSeen> {
    let bytes = std::fs::read(dir.join(LAST_FILE)).ok()?;
    serde_json::from_slice::<LastSeen>(&bytes)
        .ok()
        .filter(|s| s.lat.abs() <= 90. && s.lon.abs() <= 180.)
}

fn write(dir: &Path, s: &LastSeen) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut tmp, s)?;
    tmp.as_file().sync_all()?;
    // OneDrive or the antivirus can hold the JSON for a moment: that second's CSV row
    // is still written, and the JSON error is reported after it.
    let json = tmp
        .persist(dir.join(LAST_FILE))
        .map(drop)
        .map_err(|e| e.error);
    let day = s.time.get(..10).unwrap_or("sin-fecha");
    let path = dir.join(format!("posiciones-{day}.csv"));
    let new = !path.exists();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    if new {
        writeln!(file, "{HEADER}")?;
    }
    let opt =
        |v: Option<f64>, digits: usize| v.map(|v| format!("{v:.digits$}")).unwrap_or_default();
    let pair = |p: Option<[f64; 2]>| {
        p.map(|[a, b]| format!("{a:.7},{b:.7}"))
            .unwrap_or_else(|| ",".into())
    };
    writeln!(
        file,
        "{},{:.7},{:.7},{:.1},{},{},{},{},{},{}",
        s.time,
        s.lat,
        s.lon,
        s.alt_m,
        opt(s.heading_deg, 0),
        opt(s.speed_ms, 1),
        s.battery.map(|b| b.to_string()).unwrap_or_default(),
        s.sats,
        pair(s.home),
        pair(s.pilot),
    )?;
    file.sync_data()?;
    json
}

/// Writes off the render thread, at most once per second.
pub struct Beacon {
    tx: mpsc::Sender<LastSeen>,
    sent: Option<Instant>,
    pub failed: Arc<AtomicBool>,
}

impl Beacon {
    pub fn new(dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel::<LastSeen>();
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let _ = std::thread::Builder::new()
            .name("last-position".into())
            .spawn(move || {
                for s in rx {
                    let done = write(&dir, &s);
                    if let (Err(e), false) = (&done, flag.load(Relaxed)) {
                        crate::logbuf::warn("position", &format!("save_failed err=\"{e}\""));
                    }
                    flag.store(done.is_err(), Relaxed);
                }
            });
        Self {
            tx,
            sent: None,
            failed,
        }
    }
    pub fn offer(&mut self, s: &LastSeen) {
        if self
            .sent
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.sent = Some(Instant::now());
            let _ = self.tx.send(s.clone());
        }
    }
}

/// Eight-point compass direction from `a` to `b`.
pub fn bearing([la, lo]: [f64; 2], [lb, ob]: [f64; 2]) -> f64 {
    let (a, b, d) = (la.to_radians(), lb.to_radians(), (ob - lo).to_radians());
    let y = d.sin() * b.cos();
    let x = a.cos() * b.sin() - a.sin() * b.cos() * d.cos();
    (y.atan2(x).to_degrees() + 360.) % 360.
}
pub fn compass(deg: f64) -> &'static str {
    ["N", "NE", "E", "SE", "S", "SO", "O", "NO"][((deg + 22.5).rem_euclid(360.) / 45.) as usize % 8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_skips_controllers_bridges_and_unknown_ports() {
        use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};
        let usb = |name: &str, vid, pid| SerialPortInfo {
            port_name: name.into(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid,
                pid,
                serial_number: None,
                manufacturer: None,
                product: None,
            }),
        };
        let list = [
            usb("COM3", 0x0483, 0x5740), // Betaflight
            usb("COM4", 0x10c4, 0xea60), // CP210x: ELRS module
            usb("COM5", 0x1546, 0x01a8), // u-blox
            usb("COM6", 0x1546, 0x01a9), // u-blox, saved as betaflight_serial
            SerialPortInfo {
                port_name: "COM7".into(),
                port_type: SerialPortType::Unknown,
            },
        ];
        assert_eq!(probe_ports(&list, &["COM6".into()]), ["COM5"]);
    }
    fn with_sum(body: &str) -> String {
        format!("${body}*{:02X}", body.bytes().fold(0, |a, b| a ^ b))
    }

    #[test]
    fn checksum_and_classic_gga() {
        let now = Instant::now();
        let mut n = Nmea::default();
        let fix = n
            .feed(
                "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47",
                now,
            )
            .unwrap();
        assert!((fix.lat - 48.1173).abs() < 1e-4 && (fix.lon - 11.516_667).abs() < 1e-5);
        assert_eq!(
            (fix.quality, fix.sats, fix.alt_m),
            (1, Some(8), Some(545.4))
        );
        assert!(!fix.reported && (fix.accuracy_m - 2.25).abs() < 1e-9);
        // One flipped character breaks the checksum.
        assert!(n
            .feed(
                "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*48",
                now
            )
            .is_none());
    }

    #[test]
    fn rtk_south_west_and_measured_error() {
        let now = Instant::now();
        let mut n = Nmea::default();
        assert!(n
            .feed(
                &with_sum("GNGST,092750.00,0.01,0.02,0.01,0,0.012,0.009,0.03"),
                now
            )
            .is_none());
        let fix = n
            .feed(
                &with_sum(
                    "GNGGA,092750.00,3342.5000,S,05823.4000,W,4,24,0.5,12.0,M,0.0,M,1.0,0001",
                ),
                now,
            )
            .unwrap();
        assert!((fix.lat + 33.708_333).abs() < 1e-5 && (fix.lon + 58.39).abs() < 1e-5);
        assert!(fix.reported && (fix.accuracy_m - 0.015).abs() < 1e-9);
        assert!(fix.label().contains("RTK fijo") && fix.label().contains("±0.01 m"));
        // An old GST no longer applies; RTK float falls back to its estimate.
        let later = now + Duration::from_secs(5);
        let float = n
            .feed(
                &with_sum(
                    "GNGGA,092755.00,3342.5000,S,05823.4000,W,5,20,0.6,12.0,M,0.0,M,1.0,0001",
                ),
                later,
            )
            .unwrap();
        assert!(!float.reported && float.accuracy_m == 0.5);
        for bad in [
            "GPGGA,1,4807.038,N,01131.000,E,0,08,0.9,545.4,M,46.9,M,,",
            "GPGGA,1,4807.038,X,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
            "GPGGA,1,4890.000,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
            "GPGGA,1,,N,,E,1,08,0.9,545.4,M,46.9,M,,",
        ] {
            assert!(n.feed(&with_sum(bad), now).is_none(), "{bad}");
        }
    }

    #[test]
    fn last_position_survives_and_logs_every_sample() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = LastSeen {
            lat: 40.4168,
            lon: -3.7038,
            alt_m: 12.4,
            heading_deg: Some(275.),
            speed_ms: None,
            battery: Some(62),
            sats: 14,
            home: Some([40.4172, -3.704]),
            pilot: None,
            time: "2026-12-13T09:00:00+01:00".into(),
        };
        write(dir.path(), &s).unwrap();
        s.lat = 40.4170;
        write(dir.path(), &s).unwrap();
        assert_eq!(last_seen(dir.path()), Some(s));
        let csv = std::fs::read_to_string(dir.path().join("posiciones-2026-12-13.csv")).unwrap();
        let lines: Vec<_> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], HEADER);
        assert_eq!(lines[0].split(',').count(), lines[2].split(',').count());
        assert!(lines[2].starts_with(
            "2026-12-13T09:00:00+01:00,40.4170000,-3.7038000,12.4,275,,62,14,40.4172000"
        ));
    }

    #[test]
    fn internet_providers_parse_and_reject_bad_payloads() {
        let who: serde_json::Value =
            serde_json::from_str(r#"{"success":true,"latitude":40.4168,"longitude":-3.7038}"#)
                .unwrap();
        assert_eq!(parse_ipwho(&who), Some((40.4168, -3.7038)));
        let bad: serde_json::Value = serde_json::from_str(r#"{"success":false}"#).unwrap();
        assert_eq!(parse_ipwho(&bad), None);
        let api: serde_json::Value =
            serde_json::from_str(r#"{"latitude":41.3874,"longitude":2.1686,"city":"Barcelona"}"#)
                .unwrap();
        assert_eq!(parse_ipapi(&api), Some((41.3874, 2.1686)));
        let err: serde_json::Value =
            serde_json::from_str(r#"{"error":true,"latitude":0}"#).unwrap();
        assert_eq!(parse_ipapi(&err), None);
        assert!(!valid_latlon(&(95., 0.)));
        assert!(!valid_latlon(&(0., 0.)));
    }

    #[test]
    fn internet_fix_is_coarse_and_selected_as_last_resort() {
        let now = Instant::now();
        let make = |source, accuracy_m| Fix {
            lat: 40.,
            lon: -3.,
            alt_m: None,
            accuracy_m,
            reported: false,
            quality: 6,
            sats: None,
            source,
            at: now,
        };
        let ip = make(Source::Internet, 5000.);
        assert!(ip.is_fresh());
        assert!(ip.label().contains("internet") && ip.label().contains("5 km"));
        let pilot = Pilot::default();
        pilot.set_internet(ip);
        assert_eq!(pilot.latest().map(|f| f.source), Some(Source::Internet));
        // Nobody measures a distance from a position good to 5 km.
        assert!(pilot.precise().is_none());
        // A lower-accuracy-m number wins: Windows over IP.
        pilot.set_windows(make(Source::Windows, 35.));
        assert_eq!(pilot.latest().map(|f| f.source), Some(Source::Windows));
        assert_eq!(pilot.precise().map(|f| f.source), Some(Source::Windows));
        // The USB receiver always wins over both fallbacks.
        pilot.set_receiver(make(Source::Receiver, 2.));
        assert_eq!(pilot.latest().map(|f| f.source), Some(Source::Receiver));
    }

    #[test]
    #[ignore = "consulta real de IP"]
    fn internet_fix_real_returns_coarse_fix() {
        let fix = internet_fix().expect("ubicación por IP");
        assert_eq!(fix.source, Source::Internet);
        assert!(fix.accuracy_m >= 1000.);
        assert!(fix.is_fresh());
        println!("{}", fix.label());
    }

    #[test]
    fn compass_points() {
        let madrid = [40.4168, -3.7038];
        assert_eq!(compass(bearing(madrid, [40.5, -3.7038])), "N");
        assert_eq!(compass(bearing(madrid, [40.4168, -3.6])), "E");
        assert_eq!(compass(bearing(madrid, [40.35, -3.80])), "SO");
        assert_eq!(compass(359.), "N");
    }
}
