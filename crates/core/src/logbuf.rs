//! Ring buffer de log en memoria para el panel de registro + fichero en disco con
//! rotación (5 MB × 2) escrito por un hilo dedicado.
//!
//! Logs are technical and in English. Format: `ts LEVEL [target] event key=value`.
//! Redaction happens on ingest, so the ring, the file and the exported diagnostic
//! package never hold credentials, SSIDs, serials, home paths or exact coordinates.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug = 10,
    Info = 20,
    Warn = 30,
    Error = 40,
    Crit = 50,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Crit => "CRIT",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub seq: u64,
    pub level: Level,
    pub stamp: String,
    pub text: String,
}

// ---------------------------------------------------------------------------
// Redacción en origen
// ---------------------------------------------------------------------------

const SECRET_KEYS: [&str; 22] = [
    "passphrase",
    "password",
    "authorization",
    "matricula",
    "api_key",
    "api-key",
    "apikey",
    "bssid",
    "serial",
    "secret",
    "cookie",
    "token",
    "ssid",
    "pass",
    "psk",
    "pwd",
    "key",
    "sn",
    "mac",
    "ocr",
    "plate",
    "auth",
];

const COORD_KEYS: [&str; 6] = ["latitude", "longitude", "coord", "coords", "lat", "lon"];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn at_boundary(s: &str, i: usize) -> bool {
    if i == 0 {
        return true;
    }
    s[..i].chars().next_back().is_none_or(|c| !is_word(c))
}

fn key_at(s: &str, i: usize) -> Option<(&'static str, usize)> {
    let rest = &s[i..];
    let bytes = rest.as_bytes();
    for key in SECRET_KEYS.iter().chain(COORD_KEYS.iter()) {
        let kb = key.as_bytes();
        if bytes.len() >= kb.len() && bytes[..kb.len()].eq_ignore_ascii_case(kb) {
            let next = rest[kb.len()..].chars().next();
            if next.is_none_or(|c| !is_word(c)) {
                return Some((key, i + key.len()));
            }
        }
    }
    None
}

/// Returns the byte index right after the separator (`=` or `:`), if present.
fn separator_end(s: &str, mut j: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let start = j;
    while j < bytes.len() && bytes[j] == b' ' {
        j += 1;
    }
    if j < bytes.len() && matches!(bytes[j], b'=' | b':') {
        if j + 1 < bytes.len() && s[j + 1..].starts_with("//") {
            return None; // `key://host` is a URL scheme, not a secret
        }
        return Some(j + 1);
    }
    // `key "value"` style
    if j > start && j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
        return Some(start);
    }
    None
}

fn mask_value(key: &str, value: &str) -> String {
    if COORD_KEYS.contains(&key) {
        if let Ok(v) = value.trim().parse::<f64>() {
            return format!("{v:.2}");
        }
    }
    "***".to_string()
}

fn mac_len(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.len() < 17 {
        return None;
    }
    let sep = bytes[2];
    if sep != b':' && sep != b'-' {
        return None;
    }
    for g in 0..6 {
        let off = g * 3;
        if !bytes[off].is_ascii_hexdigit() || !bytes[off + 1].is_ascii_hexdigit() {
            return None;
        }
        if g < 5 && bytes[off + 2] != sep {
            return None;
        }
    }
    let next = s[17..].chars().next();
    next.is_none_or(|c| !is_word(c)).then_some(17)
}

/// Redacts credentials and private data from one log line.
pub fn redact(text: &str) -> String {
    let mut owned = text.to_string();
    for (var, label) in [("HOME", "~"), ("USERPROFILE", "%USERPROFILE%")] {
        if let Ok(home) = std::env::var(var) {
            if home.len() > 3 {
                owned = owned.replace(&home, label);
            }
        }
    }
    let s = owned.as_str();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest = &s[i..];
        // URL userinfo: scheme://user:pass@host -> scheme://***@host
        if rest.starts_with("://") {
            out.push_str("://");
            i += 3;
            let after = &s[i..];
            let end = after
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']'))
                .unwrap_or(after.len());
            if let Some(at) = after[..end].find('@') {
                out.push_str("***");
                i += at;
            }
            continue;
        }
        // Bearer / Basic scheme tokens
        if at_boundary(s, i) {
            if let Some(len) = ["Bearer ", "Basic "].iter().find_map(|w| {
                let wb = w.as_bytes();
                (rest.len() >= wb.len() && rest.as_bytes()[..wb.len()].eq_ignore_ascii_case(wb))
                    .then_some(wb.len())
            }) {
                out.push_str(&rest[..len]);
                i += len;
                let token_start = i;
                while i < bytes.len() {
                    let c = s[i..].chars().next().unwrap();
                    if c.is_whitespace() || matches!(c, ',' | ';' | ')' | '"' | '\'') {
                        break;
                    }
                    i += c.len_utf8();
                }
                if i > token_start {
                    out.push_str("***");
                }
                continue;
            }
            if let Some(len) = mac_len(rest) {
                out.push_str("**:**:**:**:**:**");
                i += len;
                continue;
            }
            if let Some((key, after_key)) = key_at(s, i) {
                if let Some(sep_end) = separator_end(s, after_key) {
                    out.push_str(&s[i..sep_end]);
                    let mut j = sep_end;
                    while j < bytes.len() && bytes[j] == b' ' {
                        j += 1;
                    }
                    out.push_str(&s[sep_end..j]);
                    let quote = (j < bytes.len() && matches!(bytes[j], b'"' | b'\''))
                        .then_some(bytes[j] as char);
                    if let Some(q) = quote {
                        out.push(q);
                        j += 1;
                        let start = j;
                        while j < bytes.len() && bytes[j] as char != q {
                            j += 1;
                        }
                        out.push_str(&mask_value(key, &s[start..j]));
                        if j < bytes.len() {
                            out.push(q);
                            j += 1;
                        }
                    } else {
                        let start = j;
                        while j < bytes.len() {
                            let c = s[j..].chars().next().unwrap();
                            if c.is_whitespace() || matches!(c, ',' | ';' | ')' | ']' | '}') {
                                break;
                            }
                            j += c.len_utf8();
                        }
                        if j > start {
                            let value = &s[start..j];
                            out.push_str(&mask_value(key, value));
                            if matches!(key, "auth" | "authorization")
                                && ["bearer", "basic"]
                                    .iter()
                                    .any(|w| value.eq_ignore_ascii_case(w))
                            {
                                while j < bytes.len() && bytes[j] == b' ' {
                                    j += 1;
                                }
                                while j < bytes.len() {
                                    let c = s[j..].chars().next().unwrap();
                                    if c.is_whitespace() || matches!(c, ',' | ';' | ')' | ']' | '}')
                                    {
                                        break;
                                    }
                                    j += c.len_utf8();
                                }
                            }
                        }
                    }
                    i = j;
                    continue;
                }
            }
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

// ---------------------------------------------------------------------------
// Ring buffer + escritura en disco no bloqueante
// ---------------------------------------------------------------------------

enum DiskMsg {
    Line(String),
    Flush(mpsc::Sender<()>),
}

struct Disk {
    tx: Option<SyncSender<DiskMsg>>,
    handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drop for Disk {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(h) = crate::sync::lock(&self.handle).take() {
            let _ = h.join();
        }
    }
}

/// Ring acotado de líneas (seq, nivel, HH:MM:SS.mmm, texto).
pub struct LogBuffer {
    inner: Mutex<Inner>,
    disk: Option<Disk>,
}

struct Inner {
    lines: VecDeque<LogLine>,
    seq: u64,
    maxlen: usize,
}

impl LogBuffer {
    pub fn new(maxlen: usize) -> Self {
        assert!(maxlen >= 2, "maxlen too small");
        Self {
            inner: Mutex::new(Inner {
                lines: VecDeque::new(),
                seq: 0,
                maxlen,
            }),
            disk: None,
        }
    }

    /// Ring con fichero rotativo (5 MB × 2) escrito por un hilo aparte.
    pub fn with_disk(maxlen: usize, path: impl AsRef<Path>) -> Self {
        let mut buffer = Self::new(maxlen);
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let (tx, rx) = mpsc::sync_channel::<DiskMsg>(4096);
        let writer_path = path.clone();
        if let Ok(handle) = std::thread::Builder::new()
            .name("cometa-log".into())
            .spawn(move || disk_loop(rx, writer_path))
        {
            buffer.disk = Some(Disk {
                tx: Some(tx),
                handle: Mutex::new(Some(handle)),
            });
        }
        buffer
    }

    pub fn append(&self, level: Level, text: impl Into<String>) {
        let text = redact(&text.into());
        let now = chrono::Local::now();
        let stamp = now.format("%H:%M:%S%.3f").to_string();
        let mut inner = crate::sync::lock(&self.inner);
        inner.seq += 1;
        let seq = inner.seq;
        if inner.lines.len() >= inner.maxlen {
            inner.lines.pop_front();
        }
        inner.lines.push_back(LogLine {
            seq,
            level,
            stamp,
            text: text.clone(),
        });
        drop(inner);
        if let Some(disk) = &self.disk {
            if let Some(tx) = &disk.tx {
                let line = format!(
                    "{} {:5} {}\n",
                    now.format("%Y-%m-%d %H:%M:%S%.3f"),
                    level.name(),
                    text
                );
                // A full queue drops the line instead of blocking flight code.
                let _ = tx.try_send(DiskMsg::Line(line));
            }
        }
    }

    /// Waits (bounded) for queued lines to reach the file. Tests and exports.
    pub fn flush(&self) {
        if let Some(disk) = &self.disk {
            if let Some(tx) = &disk.tx {
                let (ack_tx, ack_rx) = mpsc::channel();
                if tx.send(DiskMsg::Flush(ack_tx)).is_ok() {
                    let _ = ack_rx.recv_timeout(Duration::from_secs(2));
                }
            }
        }
    }

    /// Líneas con seq > since_seq y el último seq (thread-safe).
    pub fn drain_since(&self, since_seq: u64) -> (Vec<LogLine>, u64) {
        let inner = crate::sync::lock(&self.inner);
        let items: Vec<LogLine> = inner
            .lines
            .iter()
            .filter(|l| l.seq > since_seq)
            .cloned()
            .collect();
        (items, inner.seq)
    }

    pub fn recent(&self, limit: usize) -> Vec<LogLine> {
        let inner = crate::sync::lock(&self.inner);
        inner
            .lines
            .iter()
            .rev()
            .take(limit)
            .rev()
            .cloned()
            .collect()
    }

    pub fn clear(&self) {
        crate::sync::lock(&self.inner).lines.clear();
    }
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self::new(1200)
    }
}

/// The log file, or `cometa-<pid>.log` beside it when the usual name is locked
/// or unwritable: a session never runs without a record because of one open.
fn open_log(path: &Path) -> Option<LogFile> {
    LogFile::new(path).ok().or_else(|| {
        LogFile::new(path.with_file_name(format!("cometa-{}.log", std::process::id()))).ok()
    })
}

fn disk_loop(rx: Receiver<DiskMsg>, path: PathBuf) {
    const RETRY: Duration = Duration::from_secs(5);
    let mut file = open_log(&path);
    let mut next_try = std::time::Instant::now() + RETRY;
    let mut batch = String::new();
    loop {
        let msg = rx.recv();
        if file.is_none() && std::time::Instant::now() >= next_try {
            file = open_log(&path);
            next_try = std::time::Instant::now() + RETRY;
        }
        match msg {
            Ok(DiskMsg::Line(line)) => {
                batch.push_str(&line);
                while batch.len() < 64 * 1024 {
                    match rx.try_recv() {
                        Ok(DiskMsg::Line(line)) => batch.push_str(&line),
                        Ok(DiskMsg::Flush(ack)) => {
                            flush_batch(&mut file, &mut batch);
                            let _ = ack.send(());
                        }
                        Err(_) => break,
                    }
                }
                flush_batch(&mut file, &mut batch);
            }
            Ok(DiskMsg::Flush(ack)) => {
                flush_batch(&mut file, &mut batch);
                let _ = ack.send(());
            }
            Err(_) => {
                flush_batch(&mut file, &mut batch);
                break;
            }
        }
    }
}

fn flush_batch(file: &mut Option<LogFile>, batch: &mut String) {
    if batch.is_empty() {
        return;
    }
    match file.as_mut() {
        Some(f) => f.write_batch(batch),
        // No file yet: keep what was logged (bounded) for the next retry.
        None if batch.len() <= 256 * 1024 => return,
        None => {}
    }
    batch.clear();
}

// ---------------------------------------------------------------------------
// Sumidero global (módulos sin acceso al LogSink de la sesión: wifi, ble, etc.)
// ---------------------------------------------------------------------------

static GLOBAL: Mutex<Option<Arc<LogBuffer>>> = Mutex::new(None);

/// Installs the process-wide log buffer (the app's session buffer).
pub fn set_global_sink(buffer: Arc<LogBuffer>) {
    *crate::sync::lock(&GLOBAL) = Some(buffer);
}

/// Emits one structured line to the global buffer, if installed.
pub fn emit(level: Level, target: &str, msg: &str) {
    let sink = crate::sync::lock(&GLOBAL).clone();
    if let Some(buffer) = sink {
        buffer.append(level, format!("[{target}] {msg}"));
    }
}

pub fn debug(target: &str, msg: &str) {
    emit(Level::Debug, target, msg);
}

pub fn info(target: &str, msg: &str) {
    emit(Level::Info, target, msg);
}

pub fn warn(target: &str, msg: &str) {
    emit(Level::Warn, target, msg);
}

pub fn error(target: &str, msg: &str) {
    emit(Level::Error, target, msg);
}

/// Fichero de log con rotación simple (5 MB × 2) y sello fecha + ms.
pub struct LogFile {
    path: PathBuf,
    fh: Option<std::fs::File>,
}

fn open_private_log(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

impl LogFile {
    pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

    pub fn new(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let fh = open_private_log(&path)?;
        Ok(Self { path, fh: Some(fh) })
    }

    pub fn write(&mut self, level: Level, text: &str) {
        let now = chrono::Local::now();
        let line = format!(
            "{} {:5} {}\n",
            now.format("%Y-%m-%d %H:%M:%S%.3f"),
            level.name(),
            text
        );
        self.write_batch(&line);
    }

    fn write_batch(&mut self, batch: &str) {
        let Some(fh) = self.fh.as_mut() else { return };
        // A full disk or a busy file loses this batch, not the rest of the run.
        if fh.write_all(batch.as_bytes()).is_err() {
            return;
        }
        let _ = fh.flush();
        let too_big = std::fs::metadata(&self.path).is_ok_and(|m| m.len() > Self::MAX_BYTES);
        if too_big {
            self.rotate();
        }
    }

    fn rotate(&mut self) {
        self.fh = None;
        let old = self.path.with_extension("log.1");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&self.path, &old);
        self.fh = open_private_log(&self.path).ok();
    }
}

/// Set when the main (UI) thread panics: the process is about to die, and the Neo
/// engine sends neutral sticks for its last frames instead of the stick held now.
pub static MAIN_PANICKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// gilrs' reader thread (or ours) panicked: the pad's last sample is frozen and
/// `read_full` must report no pad, so ELRS drops to SEGURO instead of flying it.
pub static GAMEPAD_DEAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hook de pánico: deja rastro en crash.log antes de morir (como faulthandler del original).
pub fn install_crash_hook(config_dir: &Path) {
    let path = config_dir.join("crash.log");
    std::panic::set_hook(Box::new(move |info| {
        let now = chrono::Local::now();
        let thread = std::thread::current();
        let msg = format!(
            "{} CRIT [crash] Cometa {} thread={:?} msg={}\n{}\n",
            now.format("%Y-%m-%d %H:%M:%S%.3f"),
            crate::VERSION,
            thread.name().unwrap_or("unnamed"),
            info,
            std::backtrace::Backtrace::force_capture()
        );
        // Un bucle de pánicos no debe llenar el disco: a partir de 1 MB se aparta.
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024) {
            let _ = std::fs::rename(&path, path.with_extension("log.1"));
        }
        if let Ok(mut f) = open_private_log(&path) {
            let _ = f.write_all(msg.as_bytes());
        }
        eprintln!("{msg}");
        if matches!(thread.name(), Some("gilrs" | "cometa-gamepad")) {
            GAMEPAD_DEAD.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // Worker threads may panic and be recovered; the main thread takes the app down.
        if thread.name() == Some("main") {
            MAIN_PANICKED.store(true, std::sync::atomic::Ordering::Relaxed);
            // A few 20 Hz engine ticks of neutral sticks before the process ends.
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_drain_and_bounds() {
        let buf = LogBuffer::new(4);
        for i in 0..6 {
            buf.append(Level::Info, format!("line {i}"));
        }
        let (lines, seq) = buf.drain_since(0);
        assert_eq!(lines.len(), 4);
        assert_eq!(seq, 6);
        assert_eq!(lines[0].text, "line 2");
        let (lines2, _) = buf.drain_since(5);
        assert_eq!(lines2.len(), 1);
        assert_eq!(lines2[0].text, "line 5");
        assert_eq!(buf.recent(2).len(), 2);
        buf.clear();
        assert!(buf.drain_since(0).0.is_empty());
    }

    #[test]
    fn redaction_golden() {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default();
        let input = format!(
            "[wifi] psk=SuperSecret123 ssid=\"Home Net\" bssid=AA:BB:CC:DD:EE:FF \
             url=rtms://user:pass@example.test/live token: abc123 \
             serial=ABC123456 lat=40.123456 lon=-3.987654 path={home}/file \
             key=my-secret-123 ocr=\"matricula 1234ABC\" Authorization=Bearer SecretTokenXYZ"
        );
        let out = redact(&input);
        for secret in [
            "SuperSecret123",
            "Home Net",
            "AA:BB:CC:DD:EE:FF",
            "user:pass",
            "abc123",
            "ABC123456",
            "40.123456",
            "-3.987654",
            "my-secret-123",
            "1234ABC",
            "SecretTokenXYZ",
        ] {
            assert!(!out.contains(secret), "leaked {secret:?} in {out:?}");
        }
        assert!(out.contains("psk=***"), "{out}");
        assert!(out.contains("ssid=\"***\""), "{out}");
        assert!(out.contains("rtms://***@example.test/live"), "{out}");
        assert!(out.contains("lat=40.12"), "{out}");
        assert!(out.contains("lon=-3.99"), "{out}");
        if home.len() > 3 {
            assert!(!out.contains(&home), "{out}");
        }
    }

    #[test]
    fn redaction_keeps_technical_values() {
        let out = redact("[hb] tx=10 rx=20 session=0x1234 alt_m=12.5 link=120 ms");
        assert_eq!(
            out,
            "[hb] tx=10 rx=20 session=0x1234 alt_m=12.5 link=120 ms"
        );
    }

    #[test]
    fn log_falls_back_to_another_name_when_cometa_log_cannot_be_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cometa.log");
        std::fs::create_dir(&path).unwrap(); // a directory cannot be opened as a log
        let buf = LogBuffer::with_disk(100, &path);
        buf.append(Level::Info, "[test] still recorded");
        buf.flush();
        let alt = dir
            .path()
            .join(format!("cometa-{}.log", std::process::id()));
        let content = std::fs::read_to_string(&alt).expect("alternate log");
        assert!(content.contains("still recorded"), "{content}");
    }

    #[test]
    fn disk_writer_rotates_and_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cometa.log");
        let buf = LogBuffer::with_disk(100, &path);
        buf.append(Level::Info, "[test] hello tx=1 rx=2");
        buf.flush();
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(
            content.contains("INFO  [test] hello tx=1 rx=2"),
            "{content}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // Fill past 5 MB once: rotation keeps the previous file as .log.1.
        let big = "x".repeat(1024 * 1024);
        for _ in 0..6 {
            buf.append(Level::Debug, &big);
        }
        buf.flush();
        assert!(path.with_extension("log.1").exists());
        assert!(std::fs::metadata(&path).unwrap().len() <= LogFile::MAX_BYTES + 1024 * 1024);
    }
}
