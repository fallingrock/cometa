//! Minimal HTTP/1.1 server for the local panel. No framework, no shell, no
//! outbound network and no writes outside the device session file.

use super::{
    data, save_devices, Device, State, APP_CSS, APP_JS, CSP, FONT_DISPLAY, FONT_INTER,
    FONT_INTER_BOLD, FONT_MONO, I18N_JS, ICON_PNG, MAX_BODY_BYTES, MAX_HEADER_BYTES,
    PAIR_MAX_ATTEMPTS, PAIR_WINDOW, SESSION_COOKIE, SESSION_DAYS,
};
use cometa_core::cred;
use cometa_core::settings::WebPanelScope;
use rand::RngExt;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_CONNECTIONS: usize = 64;
const REQUEST_DEADLINE: Duration = Duration::from_secs(8);

struct ConnGuard(Arc<AtomicUsize>);
impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) fn serve(listener: TcpListener, shared: Arc<Mutex<State>>, stop: Arc<AtomicBool>) {
    accept_loop(&listener, &stop, move |stream, peer| {
        let _ = handle(stream, peer, Arc::clone(&shared));
    });
}

/// One thread per connection, never more than `MAX_CONNECTIONS` at once.
/// With a blocking listener `stop` only counts after the next visit, and no
/// visit has to wait for the next look.
pub(crate) fn accept_loop(
    listener: &TcpListener,
    stop: &AtomicBool,
    handle: impl Fn(TcpStream, SocketAddr) + Clone + Send + 'static,
) {
    let active = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                    drop(stream);
                    continue;
                }
                active.fetch_add(1, Ordering::SeqCst);
                let guard = ConnGuard(Arc::clone(&active));
                let handle = handle.clone();
                let _ = std::thread::Builder::new()
                    .name("cometa-web-conn".into())
                    .spawn(move || {
                        let _guard = guard;
                        // accept() inherits O_NONBLOCK from the listener on macOS and
                        // Windows; the timeouts below only work on a blocking socket.
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
                        handle(stream, peer);
                    });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub(crate) fn read_request(stream: &mut TcpStream) -> Result<Request, ()> {
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .map_err(|_| ())?;
    let started = Instant::now();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() >= MAX_HEADER_BYTES || started.elapsed() > REQUEST_DEADLINE {
            return Err(());
        }
        let n = stream.read(&mut chunk).map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&buf[..head_end]).map_err(|_| ())?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or(())?.split_whitespace();
    let method = first.next().ok_or(())?.to_string();
    let target = first.next().ok_or(())?.to_string();
    if !matches!(method.as_str(), "GET" | "POST") {
        return Err(());
    }
    if target.len() > 2048 || target.chars().any(|c| c.is_control() || c == ' ') {
        return Err(());
    }
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
    }
    let length = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return Err(());
    }
    let mut body = buf[head_end..].to_vec();
    while body.len() < length {
        if started.elapsed() > REQUEST_DEADLINE {
            return Err(());
        }
        let n = stream.read(&mut chunk).map_err(|_| ())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
        if body.len() > MAX_BODY_BYTES {
            return Err(());
        }
    }
    body.truncate(length);
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let path = percent_decode(path);
    if path.is_empty() || path.contains("..") || path.contains('\\') || path.contains('\0') {
        return Err(());
    }
    Ok(Request {
        method,
        path,
        query: query.to_string(),
        headers,
        body,
    })
}

fn handle(
    mut stream: TcpStream,
    peer: SocketAddr,
    shared: Arc<Mutex<State>>,
) -> std::io::Result<()> {
    let req = match read_request(&mut stream) {
        Ok(req) => req,
        Err(()) => {
            let _ = send_text(&mut stream, 400, "Bad request");
            return Ok(());
        }
    };
    let scope = shared
        .lock()
        .ok()
        .map(|s| s.scope)
        .unwrap_or(WebPanelScope::Local);
    // Local loopback trust must not be reachable through DNS rebinding: the
    // browser would keep the loopback peer but send the attacker's Host.
    if scope == WebPanelScope::Local && !host_is_local(&req.headers) {
        let _ = send_text(&mut stream, 403, "Forbidden host");
        return Ok(());
    }
    if req.method == "POST" && cross_origin(&req) {
        let _ = send_text(&mut stream, 403, "Cross-origin request refused");
        return Ok(());
    }
    if req.path.starts_with("/api/") {
        return api(&mut stream, &req, peer, &shared, scope);
    }
    if req.method != "GET" {
        let _ = send_text(&mut stream, 405, "Method not allowed");
        return Ok(());
    }
    match req.path.as_str() {
        "/" | "/index.html" => send_bytes(
            &mut stream,
            200,
            "text/html; charset=utf-8",
            super::index_html().as_bytes(),
            "no-store",
        ),
        "/app.css" => send_bytes(
            &mut stream,
            200,
            "text/css; charset=utf-8",
            APP_CSS.as_bytes(),
            "no-store",
        ),
        "/i18n.js" => send_bytes(
            &mut stream,
            200,
            "text/javascript; charset=utf-8",
            I18N_JS.as_bytes(),
            "no-store",
        ),
        "/app.js" => send_bytes(
            &mut stream,
            200,
            "text/javascript; charset=utf-8",
            APP_JS.as_bytes(),
            "no-store",
        ),
        "/fonts/Inter-Regular.ttf" => send_bytes(
            &mut stream,
            200,
            "font/ttf",
            FONT_INTER,
            "public, max-age=3600",
        ),
        "/fonts/Inter-SemiBold.ttf" => send_bytes(
            &mut stream,
            200,
            "font/ttf",
            FONT_INTER_BOLD,
            "public, max-age=3600",
        ),
        "/fonts/GeistMono-Regular.ttf" => send_bytes(
            &mut stream,
            200,
            "font/ttf",
            FONT_MONO,
            "public, max-age=3600",
        ),
        "/fonts/BigShouldersDisplay.woff2" => send_bytes(
            &mut stream,
            200,
            "font/woff2",
            FONT_DISPLAY,
            "public, max-age=3600",
        ),
        "/icon.png" => send_bytes(
            &mut stream,
            200,
            "image/png",
            ICON_PNG,
            "public, max-age=3600",
        ),
        "/favicon.ico" => send_bytes(&mut stream, 204, "image/x-icon", &[], "no-store"),
        _ => send_text(&mut stream, 404, "Not found"),
    }
}

fn api(
    stream: &mut TcpStream,
    req: &Request,
    peer: SocketAddr,
    shared: &Arc<Mutex<State>>,
    scope: WebPanelScope,
) -> std::io::Result<()> {
    if req.path == "/api/session" && req.method == "GET" {
        let auth = is_authorized(shared, peer, &req.headers, false);
        let device = if auth && scope != WebPanelScope::Local {
            device_name(shared, &req.headers)
        } else {
            None
        };
        return send_json(
            stream,
            200,
            &json!({
                "authenticated": auth,
                "local": scope == WebPanelScope::Local,
                "scope": scope.code(),
                "device": device,
            }),
        );
    }
    if req.path == "/api/pair" && req.method == "POST" {
        return pair(stream, req, peer, shared);
    }
    if !is_authorized(shared, peer, &req.headers, true) {
        return send_json(stream, 401, &json!({"error": "unauthorized"}));
    }
    if req.path == "/api/logout" && req.method == "POST" {
        return logout(stream, req, shared);
    }
    if req.path == "/api/live" && req.method == "GET" {
        let view = shared.lock().map(|s| s.live.clone()).unwrap_or_default();
        let body = serde_json::to_value(view).unwrap_or_else(|_| json!({}));
        return send_json(stream, 200, &body);
    }
    if req.path == "/api/missions" && req.method == "GET" {
        return missions(stream, req);
    }
    if req.path == "/api/media" && req.method == "GET" {
        let root = cred::flights_dir();
        return send_json(stream, 200, &data::media(&root));
    }
    if let Some(rest) = req.path.strip_prefix("/api/media/") {
        if req.method != "GET" {
            return send_text(stream, 405, "Method not allowed");
        }
        let Some((kind, inner)) = rest.split_once('/') else {
            return send_text(stream, 404, "Not found");
        };
        if !matches!(kind, "photo" | "sighting") || inner.is_empty() {
            return send_text(stream, 404, "Not found");
        }
        let root = cred::flights_dir();
        let Some(link) = data::resolve_media(&root, kind, inner) else {
            return send_text(stream, 404, "Not found");
        };
        return send_file(stream, req, &link);
    }
    if let Some(rest) = req.path.strip_prefix("/api/missions/") {
        if rest.contains('/') || req.method != "GET" {
            return send_text(stream, 404, "Not found");
        }
        let id = rest;
        let root = cred::flights_dir();
        let Some(mission) = data::find(&root, id) else {
            return send_json(stream, 404, &json!({"error": "mission_not_found"}));
        };
        return send_json(stream, 200, &data::detail(mission, &root));
    }
    if let Some(rest) = req.path.strip_prefix("/api/file/") {
        if req.method != "GET" {
            return send_text(stream, 405, "Method not allowed");
        }
        let mut parts = rest.splitn(2, '/');
        let (Some(id), Some(kind)) = (parts.next(), parts.next()) else {
            return send_text(stream, 404, "Not found");
        };
        if !data::safe_id(id) || kind.is_empty() || kind.contains('/') {
            return send_text(stream, 404, "Not found");
        }
        let root = cred::flights_dir();
        let Some(mut mission) = data::find(&root, id) else {
            return send_text(stream, 404, "Not found");
        };
        let Some(link) = data::resolve_file(&root, &mut mission, kind) else {
            return send_text(stream, 404, "Not found");
        };
        return send_file(stream, req, &link);
    }
    send_json(stream, 404, &json!({"error": "not_found"}))
}

fn missions(stream: &mut TcpStream, req: &Request) -> std::io::Result<()> {
    let root = cred::flights_dir();
    let all = data::list(&root);
    let q = query_param(&req.query, "q")
        .unwrap_or_default()
        .to_lowercase();
    let source = query_param(&req.query, "source").unwrap_or_default();
    let days = query_param(&req.query, "days").and_then(|v| v.parse::<f64>().ok());
    let limit = query_param(&req.query, "limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(50)
        .min(200);
    let offset = query_param(&req.query, "offset")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.);
    let since = days.filter(|d| *d > 0.).map(|d| now - d * 86400.);

    let mut total_duration = 0.0;
    let mut total_distance = 0.0;
    let mut total_incidents = 0usize;
    let mut earliest: Option<f64> = None;
    let mut filtered_duration = 0.0;
    let mut filtered_distance = 0.0;
    let mut filtered_incidents = 0usize;
    let mut filtered_earliest: Option<f64> = None;
    let mut sources: HashMap<String, usize> = HashMap::new();
    let mut recent = Vec::new();
    let mut matched = Vec::new();
    for m in all.iter() {
        let first = m.first();
        let review = crate::player::Review::new(m);
        let events = review.events();
        total_duration += m.playback_duration();
        total_distance += m.distance().unwrap_or(0.);
        *sources.entry(m.source.clone()).or_default() += 1;
        earliest = Some(earliest.map_or(first, |v| v.min(first)));
        total_incidents += events.len();
        for e in events.iter().take(2) {
            if recent.len() < 6 {
                recent.push(json!({
                    "mission_id": m.id,
                    "mission": m.title(),
                    "date": crate::mission::display(first),
                    "label": e.kind.label(),
                    "start_s": e.start_s,
                }));
            }
        }
        if let Some(since) = since {
            if first < since {
                continue;
            }
        }
        if !source.is_empty() && m.source != source {
            continue;
        }
        if !q.is_empty() {
            // The date too: a flight that comes from a CSV is titled after its file.
            let date = crate::mission::display(first);
            let hay = format!("{} {} {date} {}", m.id, m.title(), m.source).to_lowercase();
            if !hay.contains(&q) {
                continue;
            }
        }
        filtered_duration += m.playback_duration();
        filtered_distance += m.distance().unwrap_or(0.);
        filtered_incidents += events.len();
        filtered_earliest = Some(filtered_earliest.map_or(first, |v| v.min(first)));
        matched.push(m);
    }
    let filtered = matched.len();
    let missions: Vec<Value> = matched
        .iter()
        .skip(offset)
        .take(limit)
        .map(|m| {
            let mut attached = (*m).clone();
            attached.attach(&root);
            data::summary(&attached, &root)
        })
        .collect();
    let mut src: Vec<(String, usize)> = sources.into_iter().collect();
    src.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    send_json(
        stream,
        200,
        &json!({
            "missions": missions,
            "total": filtered,
            "stored": all.len(),
            "offset": offset,
            "limit": limit,
            "totals": {
                "missions": all.len(),
                "duration_s": total_duration,
                "distance_m": total_distance,
                "incidents": total_incidents,
                "earliest": earliest,
            },
            "filtered": {
                "missions": filtered,
                "duration_s": filtered_duration,
                "distance_m": filtered_distance,
                "incidents": filtered_incidents,
                "earliest": filtered_earliest,
            },
            "sources": src.into_iter().map(|(name, count)| json!({"name": name, "count": count})).collect::<Vec<_>>(),
            "recent_incidents": recent,
        }),
    )
}

fn pair(
    stream: &mut TcpStream,
    req: &Request,
    peer: SocketAddr,
    shared: &Arc<Mutex<State>>,
) -> std::io::Result<()> {
    let body: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(_) => return send_json(stream, 400, &json!({"error": "bad_request"})),
    };
    let supplied = body
        .get("code")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let agent = req.headers.get("user-agent").cloned().unwrap_or_default();
    let name = sanitize_device_name(body.get("name").and_then(|v| v.as_str()).unwrap_or(&agent));
    let now = Instant::now();
    let key = peer.ip().to_string();
    let (token, id) = {
        let Ok(mut state) = shared.lock() else {
            return send_json(stream, 500, &json!({"error": "busy"}));
        };
        let expected_code = state.code.clone();
        let attempts = state.attempts.entry(key.clone()).or_default();
        attempts.retain(|t| now.duration_since(*t) < PAIR_WINDOW);
        if attempts.len() >= PAIR_MAX_ATTEMPTS {
            return send_json(stream, 429, &json!({"error": "rate_limited"}));
        }
        if !constant_eq(&supplied, &expected_code) {
            attempts.push(now);
            cometa_core::logbuf::warn("web", "pair_failed");
            return send_json(stream, 403, &json!({"error": "invalid_code"}));
        }
        state.attempts.remove(&key);
        let token = random_hex(32);
        let hash = sha256_hex(&token);
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let id = random_hex(8);
        state.devices.push(Device {
            id: id.clone(),
            name: name.clone(),
            hash,
            created: now_s,
            last_seen: now_s,
            expires: now_s + SESSION_DAYS * 86400,
        });
        save_devices(&state.devices_path, &state.devices);
        (token, id)
    };
    cometa_core::logbuf::info("web", "pair_ok");
    let cookie = format!(
        "Set-Cookie: {SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}\r\n",
        SESSION_DAYS * 86400
    );
    send_json_extra(
        stream,
        200,
        &json!({"ok": true, "device": {"id": id, "name": name}}),
        &cookie,
    )
}

fn logout(
    stream: &mut TcpStream,
    req: &Request,
    shared: &Arc<Mutex<State>>,
) -> std::io::Result<()> {
    let token = cookie_token(&req.headers);
    if let Some(token) = token {
        let hash = sha256_hex(&token);
        if let Ok(mut state) = shared.lock() {
            let before = state.devices.len();
            state.devices.retain(|d| !constant_eq(&d.hash, &hash));
            if state.devices.len() != before {
                save_devices(&state.devices_path, &state.devices);
            }
        }
    }
    let clear =
        format!("Set-Cookie: {SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0\r\n");
    send_json_extra(stream, 200, &json!({"ok": true}), &clear)
}

pub(crate) fn host_is_local(headers: &HashMap<String, String>) -> bool {
    let Some(host) = headers.get("host") else {
        return false;
    };
    let host = host.trim().to_ascii_lowercase();
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']')
            .next()
            .map(|h| format!("[{h}]"))
            .unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or("").to_string()
    };
    matches!(name.as_str(), "localhost" | "127.0.0.1" | "[::1]")
}

fn cross_origin(req: &Request) -> bool {
    let Some(origin) = req.headers.get("origin") else {
        return false;
    };
    let Some((_, authority)) = origin.split_once("://") else {
        return true;
    };
    let authority = authority.trim_end_matches('/').to_ascii_lowercase();
    req.headers
        .get("host")
        .map(|h| h.trim().to_ascii_lowercase())
        != Some(authority)
}

fn is_authorized(
    shared: &Arc<Mutex<State>>,
    peer: SocketAddr,
    headers: &HashMap<String, String>,
    update: bool,
) -> bool {
    let Ok(mut state) = shared.lock() else {
        return false;
    };
    if state.scope == WebPanelScope::Local && peer.ip().is_loopback() && host_is_local(headers) {
        return true;
    }
    let Some(token) = cookie_token(headers) else {
        return false;
    };
    let hash = sha256_hex(&token);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let found = state
        .devices
        .iter_mut()
        .find(|d| constant_eq(&d.hash, &hash) && d.expires > now);
    if let Some(device) = found {
        if update {
            device.last_seen = now;
        }
        true
    } else {
        false
    }
}

fn device_name(shared: &Arc<Mutex<State>>, headers: &HashMap<String, String>) -> Option<String> {
    let token = cookie_token(headers)?;
    let hash = sha256_hex(&token);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let state = shared.lock().ok()?;
    state
        .devices
        .iter()
        .find(|d| constant_eq(&d.hash, &hash) && d.expires > now)
        .map(|d| d.name.clone())
}

fn cookie_token(headers: &HashMap<String, String>) -> Option<String> {
    for part in headers.get("cookie")?.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{SESSION_COOKIE}=")) {
            let value = value.trim();
            if !value.is_empty()
                && value.len() <= 128
                && value.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub(crate) fn constant_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

pub(crate) fn random_hex(bytes: usize) -> String {
    let mut rng = rand::rng();
    let mut out = String::with_capacity(bytes * 2);
    for _ in 0..bytes {
        let b: u8 = rng.random_range(0..=255u8);
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn sanitize_device_name(raw: &str) -> String {
    let name: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect::<String>()
        .trim()
        .to_string();
    if name.is_empty() {
        "Dispositivo".into()
    } else {
        name
    }
}

pub(crate) fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(k) == key {
            return Some(percent_decode(v));
        }
    }
    None
}

pub(crate) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push(hi * 16 + lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        _ => "Error",
    }
}

fn common_headers(csp: &str, content_type: &str, cache: &str) -> String {
    format!(
        "Content-Type: {content_type}\r\nContent-Security-Policy: {csp}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCache-Control: {cache}\r\nConnection: close\r\n"
    )
}

fn send_bytes(
    stream: &mut TcpStream,
    status: u16,
    mime: &str,
    body: &[u8],
    cache: &str,
) -> std::io::Result<()> {
    send_bytes_under(CSP, stream, status, mime, body, cache)
}

pub(crate) fn send_bytes_under(
    csp: &str,
    stream: &mut TcpStream,
    status: u16,
    mime: &str,
    body: &[u8],
    cache: &str,
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: {}\r\n{}\r\n",
        reason(status),
        body.len(),
        common_headers(csp, mime, cache)
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn send_text(stream: &mut TcpStream, status: u16, text: &str) -> std::io::Result<()> {
    send_bytes(
        stream,
        status,
        "text/plain; charset=utf-8",
        text.as_bytes(),
        "no-store",
    )
}

fn send_json(stream: &mut TcpStream, status: u16, value: &Value) -> std::io::Result<()> {
    send_json_extra(stream, status, value, "")
}

fn send_json_extra(
    stream: &mut TcpStream,
    status: u16,
    value: &Value,
    extra: &str,
) -> std::io::Result<()> {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: {}\r\n{}{extra}\r\n",
        reason(status),
        body.len(),
        common_headers(CSP, "application/json; charset=utf-8", "no-store")
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}

fn send_file(stream: &mut TcpStream, req: &Request, link: &data::FileLink) -> std::io::Result<()> {
    send_file_under(CSP, stream, req, link)
}

/// A file from disk, with byte ranges when the link allows them.
pub(crate) fn send_file_under(
    csp: &str,
    stream: &mut TcpStream,
    req: &Request,
    link: &data::FileLink,
) -> std::io::Result<()> {
    let mut file = File::open(&link.path)?;
    let len = file.metadata()?.len();
    let mut status = 200u16;
    let mut start = 0u64;
    let mut end = len.saturating_sub(1);
    let mut range_header = String::new();
    if link.range {
        if let Some(value) = req.headers.get("range") {
            if let Some(spec) = value.strip_prefix("bytes=") {
                if let Some((a, b)) = spec.split_once('-') {
                    let parsed = match (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
                        (Ok(s), Ok(e)) if s <= e => Some((s, e.min(len.saturating_sub(1)))),
                        (Ok(s), Err(_)) if s < len => Some((s, len - 1)),
                        (Err(_), Ok(n)) if n > 0 => Some((len.saturating_sub(n), len - 1)),
                        _ => None,
                    };
                    match parsed {
                        Some((s, e)) if s < len => {
                            start = s;
                            end = e;
                            status = 206;
                            range_header = format!("Content-Range: bytes {start}-{end}/{len}\r\n");
                        }
                        _ => {
                            let head = format!(
                                "HTTP/1.1 416 {}\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\n{}\r\n",
                                reason(416),
                                common_headers(csp, "text/plain", "no-store")
                            );
                            return stream.write_all(head.as_bytes());
                        }
                    }
                }
            }
        }
    }
    let count = if len == 0 { 0 } else { end - start + 1 };
    let disposition = if link.range || link.mime.starts_with("image/") {
        "inline"
    } else {
        "attachment"
    };
    let filename: String = link
        .name
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
        .collect();
    let filename = if filename.is_empty() {
        "file".to_string()
    } else {
        filename
    };
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: {count}\r\nContent-Disposition: {disposition}; filename=\"{filename}\"\r\nAccept-Ranges: {}\r\n{}{range_header}\r\n",
        reason(status),
        if link.range { "bytes" } else { "none" },
        common_headers(csp, link.mime, "no-store")
    );
    stream.write_all(head.as_bytes())?;
    file.seek(SeekFrom::Start(start))?;
    let mut remaining = count;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        stream.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_comparison_is_exact_and_constant_shape() {
        assert!(constant_eq("482913", "482913"));
        assert!(!constant_eq("482913", "482914"));
        assert!(!constant_eq("482913", "4829130"));
    }

    #[test]
    fn remote_scope_requires_pairing_and_revoke_closes_the_session() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let devices_path = scratch.path().join("panel_devices.json");
        let shared = Arc::new(Mutex::new(State {
            scope: WebPanelScope::Lan,
            code: "482913".into(),
            devices: Vec::new(),
            attempts: HashMap::new(),
            devices_path: devices_path.clone(),
            live: Default::default(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let thread = std::thread::spawn(move || serve(listener, shared, stop_thread));
        let raw = |text: &str| {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream.write_all(text.as_bytes()).unwrap();
            let mut out = String::new();
            stream.read_to_string(&mut out).unwrap();
            out
        };
        let post = |path: &str, cookie: &str, body: &str| {
            let head = if cookie.is_empty() {
                format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
            } else {
                format!("POST {path} HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
            };
            raw(&(head + body))
        };
        let session = raw("GET /api/session HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        assert!(session.contains("\"authenticated\":false"), "{session}");
        assert!(session.contains("Content-Security-Policy:"));
        assert!(session.contains("X-Content-Type-Options: nosniff"));
        let denied = raw("GET /api/missions HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        assert!(denied.starts_with("HTTP/1.1 401"), "{denied}");
        let bad = post("/api/pair", "", "{\"code\":\"000000\"}");
        assert!(bad.starts_with("HTTP/1.1 403"), "{bad}");
        let good = post(
            "/api/pair",
            "",
            "{\"code\":\"482913\",\"name\":\"iPhone de José\"}",
        );
        assert!(good.starts_with("HTTP/1.1 200"), "{good}");
        let cookie = good
            .lines()
            .find_map(|l| l.strip_prefix("Set-Cookie: "))
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        assert!(good.contains("HttpOnly") && good.contains("SameSite=Strict"));
        let token = cookie.strip_prefix("cometa_panel=").unwrap();
        let saved = std::fs::read_to_string(&devices_path).unwrap();
        assert!(saved.contains("iPhone de José"), "{saved}");
        assert!(!saved.contains(token), "raw token stored: {saved}");
        assert!(saved.contains(&sha256_hex(token)), "{saved}");
        let authed_session = raw(&format!(
            "GET /api/session HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        ));
        assert!(
            authed_session.contains("\"authenticated\":true")
                && authed_session.contains("\"device\":\"iPhone de José\""),
            "{authed_session}"
        );
        let authed = raw(&format!(
            "GET /api/nope HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        ));
        assert!(authed.starts_with("HTTP/1.1 404"), "{authed}");
        let missions = raw(&format!(
            "GET /api/missions?limit=1 HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        ));
        assert!(missions.starts_with("HTTP/1.1 200"), "{missions}");
        assert!(missions.contains("\"stored\":") && missions.contains("\"filtered\":"));
        let media = raw(&format!(
            "GET /api/media HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        ));
        assert!(media.starts_with("HTTP/1.1 200"), "{media}");
        assert!(
            media.contains("\"items\":") && media.contains("\"counts\":"),
            "{media}"
        );
        let media_denied = raw("GET /api/media HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        assert!(media_denied.starts_with("HTTP/1.1 401"), "{media_denied}");
        let traversal = raw(&format!(
            "GET /api/file/..%2f..%2fetc%2fpasswd/csv HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        ));
        assert!(traversal.starts_with("HTTP/1.1 400"), "{traversal}");
        let out = post("/api/logout", &cookie, "{}");
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        let after = raw(&format!(
            "GET /api/nope HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        ));
        assert!(after.starts_with("HTTP/1.1 401"), "{after}");
        stop.store(true, Ordering::SeqCst);
        thread.join().unwrap();
    }

    #[test]
    fn local_scope_rejects_foreign_host_and_cross_origin_posts() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let shared = Arc::new(Mutex::new(State {
            scope: WebPanelScope::Local,
            code: "482913".into(),
            devices: Vec::new(),
            attempts: HashMap::new(),
            devices_path: scratch.path().join("panel_devices.json"),
            live: Default::default(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let thread = std::thread::spawn(move || serve(listener, shared, stop_thread));
        let raw = |text: &str| {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream.write_all(text.as_bytes()).unwrap();
            let mut out = String::new();
            stream.read_to_string(&mut out).unwrap();
            out
        };
        let ok =
            raw("GET /api/session HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nConnection: close\r\n\r\n");
        assert!(
            ok.starts_with("HTTP/1.1 200") && ok.contains("\"authenticated\":true"),
            "{ok}"
        );
        let rebound =
            raw("GET /api/session HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n");
        assert!(rebound.starts_with("HTTP/1.1 403"), "{rebound}");
        let evil_post = raw(
            "POST /api/pair HTTP/1.1\r\nHost: localhost\r\nOrigin: http://evil.example\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        );
        assert!(evil_post.starts_with("HTTP/1.1 403"), "{evil_post}");
        let same_origin = raw(
            "POST /api/pair HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nContent-Length: 17\r\nConnection: close\r\n\r\n{\"code\":\"000000\"}",
        );
        assert!(same_origin.starts_with("HTTP/1.1 403"), "{same_origin}");
        stop.store(true, Ordering::SeqCst);
        thread.join().unwrap();
    }

    #[test]
    fn pairing_is_rate_limited_after_five_failures() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let shared = Arc::new(Mutex::new(State {
            scope: WebPanelScope::Lan,
            code: "482913".into(),
            devices: Vec::new(),
            attempts: HashMap::new(),
            devices_path: scratch.path().join("panel_devices.json"),
            live: Default::default(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let thread = std::thread::spawn(move || serve(listener, shared, stop_thread));
        for _ in 0..5 {
            let mut stream = TcpStream::connect(addr).unwrap();
            let body = "{\"code\":\"000000\"}";
            write!(
                stream,
                "POST /api/pair HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut out = String::new();
            stream.read_to_string(&mut out).unwrap();
            assert!(out.starts_with("HTTP/1.1 403"), "{out}");
        }
        let mut stream = TcpStream::connect(addr).unwrap();
        let body = "{\"code\":\"482913\"}";
        write!(
            stream,
            "POST /api/pair HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 429"), "{out}");
        stop.store(true, Ordering::SeqCst);
        thread.join().unwrap();
    }

    #[test]
    fn a_request_sent_after_accept_is_served_not_rejected() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let shared = Arc::new(Mutex::new(State {
            scope: WebPanelScope::Lan,
            code: "482913".into(),
            devices: Vec::new(),
            attempts: HashMap::new(),
            devices_path: scratch.path().join("panel_devices.json"),
            live: Default::default(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let thread = std::thread::spawn(move || serve(listener, shared, stop_thread));
        let mut stream = TcpStream::connect(addr).unwrap();
        // The server accepts and starts reading before the request exists,
        // like a phone on a slow LAN.
        std::thread::sleep(Duration::from_millis(200));
        stream
            .write_all(b"GET /app.css HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        stop.store(true, Ordering::SeqCst);
        thread.join().unwrap();
    }

    #[test]
    fn video_range_returns_partial_content_and_sanitizes_filename() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        let body: Vec<u8> = (0..16u8).collect();
        std::fs::write(&path, &body).unwrap();
        let link = data::FileLink {
            path,
            name: "clip\r\nX-Evil: 1\"\\x.mp4".into(),
            mime: "video/mp4",
            range: true,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = [0u8; 1024];
            let n = stream.read(&mut req).unwrap();
            assert!(n > 0);
            send_file(
                &mut stream,
                &Request {
                    method: "GET".into(),
                    path: "/api/file/x/video-clean".into(),
                    query: String::new(),
                    headers: HashMap::from([("range".into(), "bytes=4-9".into())]),
                    body: Vec::new(),
                },
                &link,
            )
            .unwrap();
        });
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(b"GET /api/file/x/video-clean HTTP/1.1\r\nRange: bytes=4-9\r\n\r\n")
            .unwrap();
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        server.join().unwrap();
        let text = String::from_utf8_lossy(&out);
        let head = text.split("\r\n\r\n").next().unwrap();
        assert!(text.starts_with("HTTP/1.1 206 Partial Content"), "{text}");
        assert!(head.contains("Content-Range: bytes 4-9/16"), "{head}");
        assert!(head.contains("Content-Length: 6"), "{head}");
        assert!(head.contains("Accept-Ranges: bytes"), "{head}");
        assert!(
            head.contains("Content-Disposition: inline; filename=\"clipX-Evil: 1x.mp4\""),
            "{head}"
        );
        assert!(!head.contains("\r\nX-Evil:"), "header injection: {head}");
        let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert_eq!(&out[split..], &body[4..=9]);
    }

    #[test]
    fn query_and_cookie_parsing_rejects_unsafe_tokens() {
        assert_eq!(
            query_param("days=30&q=mi%20vuelo&source=Wi-Fi", "q").as_deref(),
            Some("mi vuelo")
        );
        assert_eq!(percent_decode("%2Fvuelo%3Fx"), "/vuelo?x");
        let mut h = HashMap::new();
        h.insert(
            "cookie".into(),
            "a=1; cometa_panel=deadbeef; other=2".into(),
        );
        assert_eq!(cookie_token(&h).as_deref(), Some("deadbeef"));
        h.insert("cookie".into(), "cometa_panel=not a token".into());
        assert!(cookie_token(&h).is_none());
        assert_eq!(
            sanitize_device_name("iPhone\n\u{0} de José")
                .chars()
                .filter(|c| c.is_control())
                .count(),
            0
        );
    }
}
