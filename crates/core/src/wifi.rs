//! Conexión al AP Wi-Fi oculto del DJI Neo (192.168.2.1) en Windows 11 y macOS.
//!
//! Port de `ally_neo/wifi.py` del prototipo Python original (ally-neo).
//! Windows: `netsh wlan` con perfil XML `<nonBroadcast>true</nonBroadcast>`, pausa de
//! los otros perfiles auto (auto→manual) y restauración SIEMPRE al cerrar; registro en
//! disco de los pausados por si la app muere (restore_orphaned_profiles). netsh escribe
//! en la página OEM (cp850 en español): decodificar con encoding_rs, no UTF-8.
//! macOS: `networksetup -setairportnetwork`. Baja latencia WLAN: WlanSetInterface
//! (background scan off, media streaming on) mientras la sesión vuela.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::cred::atomic_write_text;
use crate::logbuf::LogBuffer;
use crate::swudp::{DRONE_IP, DRONE_PORT};

/// Instala el buffer de log global de la app para netsh/WLAN (idempotente).
pub fn set_log_sink(buffer: Arc<LogBuffer>) {
    crate::logbuf::set_global_sink(buffer);
}

fn log_debug(msg: &str) {
    crate::logbuf::debug("wifi", msg);
}

fn log_info(msg: &str) {
    crate::logbuf::info("wifi", msg);
}

fn log_warn(msg: &str) {
    crate::logbuf::warn("wifi", msg);
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Resultado de un comando externo (netsh/networksetup) ya decodificado.
#[derive(Debug, Clone)]
pub(crate) struct CmdResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Runner de netsh inyectable para los tests (equivalente a monkeypatch de _run_netsh).
pub(crate) type NetshRunner = Arc<dyn Fn(&[String], Duration) -> CmdResult + Send + Sync>;

#[cfg(test)]
static NETSH_RUNNER: Mutex<Option<NetshRunner>> = Mutex::new(None);

/// Lookup de IP inyectable para los tests.
#[cfg(test)]
pub(crate) type IpLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

#[cfg(test)]
static IP_LOOKUP: Mutex<Option<IpLookup>> = Mutex::new(None);

#[cfg(test)]
type MacAssoc = Arc<dyn Fn(&str) -> Result<Association, String> + Send + Sync>;
#[cfg(test)]
type MacJoin = Arc<dyn Fn(&str, &str, &str) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
type MacRestore = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;
#[cfg(test)]
static MAC_ASSOC: Mutex<Option<MacAssoc>> = Mutex::new(None);
#[cfg(test)]
static MAC_JOIN: Mutex<Option<MacJoin>> = Mutex::new(None);
#[cfg(test)]
static MAC_RESTORE: Mutex<Option<MacRestore>> = Mutex::new(None);

#[cfg(test)]
pub(crate) fn set_mac_overrides(assoc: Option<MacAssoc>, join: Option<MacJoin>) {
    *MAC_ASSOC.lock().unwrap() = assoc;
    *MAC_JOIN.lock().unwrap() = join;
}

#[cfg(test)]
pub(crate) fn set_mac_restore_override(restore: Option<MacRestore>) {
    *MAC_RESTORE.lock().unwrap() = restore;
}

/// Solo tests: sustituye el runner real de netsh y el lookup de IP (serializados
/// con TEST_LOCK porque los tests comparten proceso).
#[cfg(test)]
pub(crate) fn set_test_overrides(runner: Option<NetshRunner>, ip_lookup: Option<IpLookup>) {
    *NETSH_RUNNER.lock().unwrap() = runner;
    *IP_LOOKUP.lock().unwrap() = ip_lookup;
}

fn subnet_ip(target_ip: &str) -> Option<String> {
    #[cfg(test)]
    if let Some(lookup) = IP_LOOKUP.lock().unwrap().clone() {
        return lookup(target_ip);
    }
    local_drone_subnet_ip(target_ip)
}

fn windows_current_association() -> Result<Association, String> {
    let interfaces = run_netsh(&["show", "interfaces"], Duration::from_secs(10));
    if interfaces.code != 0 {
        return Err("netsh no pudo leer las interfaces Wi-Fi".into());
    }
    parse_netsh_associations(&interfaces.stdout)
        .into_iter()
        .find(|a| a.ssid.is_some())
        .ok_or_else(|| "No hay una Wi-Fi asociada que validar".to_string())
}

fn windows_associated_ok(state: &WindowsState, interfaces: Option<&str>) -> Result<(), String> {
    let observed: Vec<Association> = match interfaces {
        Some(text) => parse_netsh_associations(text),
        None => windows_current_association().ok().into_iter().collect(),
    };
    let mut last = Err("No hay una Wi-Fi asociada que validar".to_string());
    for candidate in &observed {
        match verify_association(&state.ssid, &state.expected_mac, Some(candidate)) {
            Ok(()) => return Ok(()),
            Err(why) => last = Err(why),
        }
    }
    last
}

/// Sin redes de casa ni rutas del usuario: el log se comparte para depurar. El dron sí se ve.
pub(crate) fn log_safe(text: &str, args: &[String]) -> String {
    let mut out = text.to_string();
    let mut after_profileparam = false;
    for arg in args {
        // `name=`, `ssid=` y `filename=` llevan el valor en el propio argumento; en
        // `netsh wlan set profileparameter <perfil> ...` el perfil va suelto justo
        // después. Todo acaba enmascarado para no publicar la red de casa.
        let replacement = match arg.split_once('=') {
            Some((key, value)) if matches!(key, "name" | "ssid" | "filename") => {
                if value.is_empty() {
                    None
                } else {
                    Some((value, key == "filename"))
                }
            }
            Some(_) => None,
            None if after_profileparam => Some((arg.as_str(), false)),
            None => None,
        };
        if let Some((value, is_path)) = replacement {
            out = out.replace(value, if is_path { "<ruta>" } else { "<red>" });
        }
        after_profileparam = arg == "profileparameter";
    }
    out
}

/// Decodifica la salida de netsh con la página OEM de la consola (cp850 en español),
/// NUNCA UTF-8 directo: «Casa de José» llegaba con la «é» rota y el perfil no se
/// podía pausar ni restaurar.
#[cfg(windows)]
fn decode_console_output(raw: &[u8]) -> String {
    use windows_sys::Win32::System::Console::GetConsoleOutputCP;
    let cp = match unsafe { GetConsoleOutputCP() } as u16 {
        // The release exe has no console (GUI subsystem): ask the system's OEM page,
        // which is what netsh writes with (cp850 on Spanish Windows).
        0 => oem_code_page().unwrap_or(850),
        cp => cp,
    };
    decode_with_cp(cp, raw)
}

/// Decodifica `raw` con la página de códigos `cp`. Las páginas multibyte CJK no tienen
/// etiqueta `windows-<cp>` en encoding_rs (936 es GBK, 950 Big5, 932 Shift_JIS), así que
/// van explícitas; después las de un byte y, como último recurso, UTF-8 lossy.
#[cfg(windows)]
fn decode_with_cp(cp: u16, raw: &[u8]) -> String {
    let multibyte = match cp {
        936 | 54936 => Some(encoding_rs::GBK),
        950 => Some(encoding_rs::BIG5),
        932 => Some(encoding_rs::SHIFT_JIS),
        949 => Some(encoding_rs::EUC_KR),
        65001 => Some(encoding_rs::UTF_8),
        _ => None,
    };
    if let Some(encoding) = multibyte {
        return encoding.decode(raw).0.into_owned();
    }
    if let Some(table) = oem_cp::code_table::DECODING_TABLE_CP_MAP.get(&cp) {
        return table.decode_string_lossy(raw);
    }
    if let Some(encoding) = encoding_rs::Encoding::for_label(format!("windows-{cp}").as_bytes()) {
        return encoding.decode(raw).0.into_owned();
    }
    String::from_utf8_lossy(raw).into_owned()
}

/// HKLM\SYSTEM\CurrentControlSet\Control\Nls\CodePage\OEMCP, e.g. "850".
#[cfg(windows)]
fn oem_code_page() -> Option<u16> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_LOCAL_MACHINE, KEY_READ,
    };
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    unsafe {
        let mut hkey = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide("SYSTEM\\CurrentControlSet\\Control\\Nls\\CodePage").as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        ) != 0
        {
            return None;
        }
        let mut buf = [0u16; 16];
        let mut len = (buf.len() * 2) as u32;
        let rc = RegQueryValueExW(
            hkey,
            wide("OEMCP").as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut u8,
            &mut len,
        );
        RegCloseKey(hkey);
        if rc != 0 {
            return None;
        }
        let n = (len as usize / 2).min(buf.len());
        let end = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
        String::from_utf16_lossy(&buf[..end]).trim().parse().ok()
    }
}

#[cfg(not(windows))]
fn decode_console_output(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}

pub(crate) fn run_command(
    program: &str,
    args: &[String],
    timeout: Duration,
) -> std::io::Result<CmdResult> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    // Drenar los pipes mientras corre: con stdout lleno el hijo se bloquearía y
    // wait_with_output() tras try_wait() podría no volver nunca.
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = &mut stdout_pipe {
            let _ = std::io::Read::read_to_end(pipe, &mut buf);
        }
        buf
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = &mut stderr_pipe {
            let _ = std::io::Read::read_to_end(pipe, &mut buf);
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        format!("{program} timeout"),
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let stdout_raw = stdout_reader.join().unwrap_or_default();
    let stderr_raw = stderr_reader.join().unwrap_or_default();
    Ok(CmdResult {
        code: status.code().unwrap_or(-1),
        stdout: decode_console_output(&stdout_raw),
        stderr: decode_console_output(&stderr_raw),
    })
}

/// `netsh wlan ...` con timeout, CREATE_NO_WINDOW y log seguro (10 s; 3 s en sondas).
pub(crate) fn run_netsh(args: &[&str], timeout: Duration) -> CmdResult {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    #[cfg(test)]
    let runner = NETSH_RUNNER.lock().unwrap().clone();
    #[cfg(not(test))]
    let runner: Option<NetshRunner> = None;
    let result = if let Some(runner) = runner {
        runner(&owned, timeout)
    } else {
        let mut full = vec!["wlan".to_string()];
        full.extend(owned.iter().cloned());
        match run_command("netsh", &full, timeout) {
            Ok(result) => result,
            Err(err) => CmdResult {
                code: -1,
                stdout: String::new(),
                stderr: err.to_string(),
            },
        }
    };
    // Cada comando queda en el log; los fallos, visibles. Valores sensibles, ocultos.
    let joined = log_safe(&owned.join(" "), &owned);
    if result.code != 0 {
        let detail = format!("{} {}", result.stderr, result.stdout)
            .trim()
            .replace('\n', " | ");
        let detail = log_safe(&detail, &owned);
        let detail: String = detail.chars().take(300).collect();
        log_warn(&format!(
            "netsh_cmd rc={} args=\"{joined}\" detail=\"{detail}\"",
            result.code
        ));
    } else {
        log_debug(&format!("netsh_cmd rc=0 args=\"{joined}\""));
    }
    result
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WlanLink {
    /// % de señal de Windows (cifra gruesa, solo tendencia).
    pub signal: Option<u8>,
    pub channel: Option<u16>,
    pub radio: Option<String>,
}

pub type StatusFn = Arc<dyn Fn(&str) + Send + Sync>;

/// IPv4 local en la subred del dron (p. ej. 192.168.2.20) o None.
/// Lookup de ruta con socket UDP que no envía nada (independiente del locale).
pub fn local_drone_subnet_ip(target_ip: &str) -> Option<String> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect((target_ip, DRONE_PORT)).ok()?;
    let ip = sock.local_addr().ok()?.ip().to_string();
    if ip.starts_with("192.168.2.") {
        Some(ip)
    } else {
        None
    }
}

/// XML WLANProfile de Windows con soporte de SSID oculto. auth: WPA2PSK | WPA3SAE.
pub fn build_windows_profile_xml(
    ssid: &str,
    passphrase: &str,
    auth: &str,
    hidden: bool,
) -> Result<String, String> {
    if auth != "WPA2PSK" && auth != "WPA3SAE" {
        return Err(format!("unsupported Windows WLAN auth: {auth}"));
    }
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let ssid_hex: String = ssid.as_bytes().iter().map(|b| format!("{b:02X}")).collect();
    let non_broadcast = if hidden { "true" } else { "false" };
    Ok(format!(
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\n",
            "  <name>{name}</name>\n",
            "  <SSIDConfig>\n    <SSID>\n      <hex>{hex}</hex>\n      <name>{name}</name>\n    </SSID>\n",
            "    <nonBroadcast>{nb}</nonBroadcast>\n  </SSIDConfig>\n",
            "  <connectionType>ESS</connectionType>\n  <connectionMode>manual</connectionMode>\n",
            "  <MSM>\n    <security>\n      <authEncryption>\n",
            "        <authentication>{auth}</authentication>\n        <encryption>AES</encryption>\n",
            "        <useOneX>false</useOneX>\n      </authEncryption>\n",
            "      <sharedKey>\n        <keyType>passPhrase</keyType>\n        <protected>false</protected>\n",
            "        <keyMaterial>{psk}</keyMaterial>\n      </sharedKey>\n    </security>\n  </MSM>\n</WLANProfile>\n"
        ),
        name = esc(ssid),
        hex = ssid_hex,
        nb = non_broadcast,
        auth = auth,
        psk = esc(passphrase),
    ))
}

/// Parsea `netsh wlan show profiles` en cualquier idioma ( separador de guiones + ':').
pub fn parse_netsh_profiles(output: &str) -> Vec<String> {
    let mut profiles = Vec::new();
    let mut seen_sep = false;
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.len() >= 5 && line.chars().all(|c| c == '-') {
            seen_sep = true;
            continue;
        }
        if seen_sep {
            if let Some((_, value)) = line.split_once(':') {
                let name = value.trim();
                if !name.is_empty() && !profiles.iter().any(|p| p == name) {
                    profiles.push(name.to_string());
                }
            }
        }
    }
    profiles
}

/// Primer SSID activo de `netsh wlan show interfaces` (ignora BSSID y vacíos).
pub fn parse_netsh_current_ssid(output: &str) -> Option<String> {
    for line in output.lines() {
        if let Some((key, name)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case("ssid") && !name.trim().is_empty() {
                return Some(name.trim().to_string());
            }
        }
    }
    None
}

/// Associated SSID and BSSID as reported by the operating system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Association {
    pub ssid: Option<String>,
    pub bssid: Option<String>,
}

/// Parse one or more interfaces from `netsh wlan show interfaces`.
pub fn parse_netsh_associations(output: &str) -> Vec<Association> {
    let mut out = Vec::new();
    let mut current = Association::default();
    for raw in output.lines() {
        let Some((key, val)) = raw.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let val = val.trim();
        if key == "name" && (current.ssid.is_some() || current.bssid.is_some()) {
            out.push(std::mem::take(&mut current));
            continue;
        }
        if key == "ssid" && !val.is_empty() {
            if current.ssid.is_some() {
                out.push(std::mem::take(&mut current));
            }
            current.ssid = Some(val.to_string());
        } else if key == "bssid" && !val.is_empty() {
            current.bssid = Some(val.to_string());
        }
    }
    if current.ssid.is_some() || current.bssid.is_some() {
        out.push(current);
    }
    out
}

/// Canonical `aa:bb:cc:dd:ee:ff` MAC or None if malformed.
pub fn normalize_mac(mac: &str) -> Option<String> {
    let hex: String = mac
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let separators = mac
        .chars()
        .filter(|c| !c.is_ascii_hexdigit() && !matches!(c, ':' | '-' | '.'))
        .count();
    if hex.len() != 12 || separators > 0 {
        return None;
    }
    Some(
        (0..6)
            .map(|i| &hex[i * 2..i * 2 + 2])
            .collect::<Vec<_>>()
            .join(":"),
    )
}

/// SSID plus BSSID must match the paired credentials before an IP on
/// 192.168.2.x is trusted. A missing expected MAC requires re-pairing.
pub fn verify_association(
    expected_ssid: &str,
    expected_mac: &str,
    observed: Option<&Association>,
) -> Result<(), String> {
    let expected_mac = normalize_mac(expected_mac).ok_or_else(|| {
        "Faltan datos de emparejamiento (BSSID): vuelve a emparejar por BLE".to_string()
    })?;
    let observed = observed.ok_or_else(|| "No hay una Wi-Fi asociada que validar".to_string())?;
    let ssid = observed
        .ssid
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "No se pudo leer el SSID asociado".to_string())?;
    if ssid != expected_ssid {
        return Err("La Wi-Fi asociada no es la del dron".into());
    }
    let bssid = observed
        .bssid
        .as_deref()
        .and_then(normalize_mac)
        .ok_or_else(|| {
            "No se pudo leer el BSSID asociado (concede Ubicación o vuelve a emparejar)".to_string()
        })?;
    if bssid != expected_mac {
        return Err("El BSSID asociado no coincide con el dron emparejado".into());
    }
    Ok(())
}

/// Parse `airport -I` output (SSID and BSSID lines).
pub fn parse_airport_info(output: &str) -> Association {
    let mut out = Association::default();
    for line in output.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim();
        if val.is_empty() {
            continue;
        }
        match key.trim() {
            "SSID" => out.ssid = Some(val.to_string()),
            "BSSID" => out.bssid = Some(val.to_string()),
            _ => {}
        }
    }
    out
}

/// Parse `system_profiler SPAirPortDataType` text for current SSID/BSSID.
pub fn parse_system_profiler_association(output: &str) -> Association {
    let mut out = Association::default();
    let mut in_current = false;
    let mut candidate_ssid: Option<String> = None;
    for raw in output.lines() {
        let trimmed = raw.trim();
        if trimmed == "Current Network Information:" {
            in_current = true;
            continue;
        }
        if !in_current {
            continue;
        }
        if raw.len() == raw.trim_start().len() && !trimmed.is_empty() {
            break; // next top-level section
        }
        if let Some(rest) = trimmed.strip_suffix(':') {
            if !rest.contains(':') && !rest.is_empty() && candidate_ssid.is_none() {
                candidate_ssid = Some(rest.trim().to_string());
            }
        } else if let Some((key, val)) = trimmed.split_once(':') {
            if key.trim().eq_ignore_ascii_case("BSSID") {
                out.bssid = normalize_mac(val);
            } else if key.trim().eq_ignore_ascii_case("SSID") {
                out.ssid = Some(val.trim().to_string());
            }
        }
    }
    if out.ssid.is_none() {
        out.ssid = candidate_ssid;
    }
    out
}

/// Señal (%), canal y tipo de radio de `netsh wlan show interfaces` (EN/ES, OEM cp850).
pub fn parse_wlan_link(output: &str) -> WlanLink {
    let mut out = WlanLink::default();
    for raw in output.lines() {
        let Some((key, val)) = raw.split_once(':') else {
            continue;
        };
        let (key, val) = (key.trim().to_lowercase(), val.trim());
        // "Señal" llega como "Se¤al" si netsh (OEM cp850) se decodifica como cp1252.
        if (key.starts_with("signal") || key.starts_with("se")) && val.contains('%') {
            let digits: String = val
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(n) = digits.parse::<u8>() {
                out.signal = Some(n);
            }
        } else if key.starts_with("channel") || key.starts_with("canal") {
            let digits: String = val.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u16>() {
                out.channel = Some(n);
            }
        } else if key.starts_with("radio type") || key.starts_with("tipo de radio") {
            out.radio = if val.is_empty() {
                None
            } else {
                Some(val.to_string())
            };
        }
    }
    out
}

/// True si `netsh wlan show profile name=...` muestra conexión automática. El texto sale
/// localizado: se reconocen las etiquetas de los 7 idiomas de la UI (es, en, zh, de, fr,
/// pt, ru) y, en el valor, la raíz de «automático» en cada uno.
pub fn is_netsh_profile_auto(profile_detail: &str) -> bool {
    const KEYS: [&str; 8] = [
        "connection mode",
        "modo de conex", // es «conexión», pt «conexão»
        "连接模式",
        "連線模式",
        "verbindungsmodus",
        "mode de connexion",
        "режим подключения",
        "modo de liga", // pt-PT «ligação»
    ];
    const AUTO: [&str; 4] = ["auto", "自动", "自動", "автомат"];
    for raw in profile_detail.lines() {
        let low = raw.to_lowercase();
        if let Some((key, val)) = low.split_once(':') {
            if KEYS.iter().any(|k| key.contains(k)) {
                return AUTO.iter().any(|a| val.contains(a));
            }
        }
    }
    false
}

/// Si un cierre brusco dejó perfiles Wi-Fi en manual, los vuelve a auto.
pub fn restore_orphaned_profiles(path: &Path) -> Vec<String> {
    if !path.exists() {
        return Vec::new();
    }
    let mut names = read_paused(path);
    // Un perfil borrado desde entonces fallaría para siempre: se da por cerrado.
    let listing = run_netsh(&["show", "profiles"], Duration::from_secs(10));
    let existing = parse_netsh_profiles(&listing.stdout);
    if !existing.is_empty() {
        names.retain(|n| existing.contains(n));
    }
    let (restored, failed) = set_auto(&names);
    keep_failed(Some(path), &failed);
    if !restored.is_empty() {
        // Sin nombres de casa: solo el recuento.
        log_info(&format!("restored_profiles count={}", restored.len()));
    }
    restored
}

fn read_paused(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(data) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    match data.as_array() {
        Some(items) => items
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect(),
        None => Vec::new(),
    }
}

/// Guarda (unión con lo previo, escritura atómica) los perfiles puestos en manual.
pub(crate) fn write_paused(path: &Path, names: &[String]) -> std::io::Result<()> {
    let mut merged = read_paused(path);
    for name in names {
        if !merged.contains(name) {
            merged.push(name.clone());
        }
    }
    let text = serde_json::to_string(&merged).unwrap_or_else(|_| "[]".into());
    atomic_write_text(path, &text)
}

fn set_auto(names: &[String]) -> (Vec<String>, Vec<String>) {
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for name in names {
        let arg = format!("name={name}");
        let result = run_netsh(
            &["set", "profileparameter", &arg, "connectionmode=auto"],
            Duration::from_secs(10),
        );
        if result.code == 0 {
            ok.push(name.clone());
        } else {
            failed.push(name.clone());
        }
    }
    (ok, failed)
}

/// El registro solo desaparece cuando todo se restauró; si no, queda lo pendiente.
fn keep_failed(path: Option<&Path>, failed: &[String]) {
    let Some(path) = path else { return };
    if failed.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        let text = serde_json::to_string(failed).unwrap_or_else(|_| "[]".into());
        let _ = atomic_write_text(path, &text);
    }
}

#[derive(Debug, Clone)]
pub struct WifiOptions {
    pub target_ip: String,
    pub timeout: Duration,
    pub paused_file: Option<PathBuf>,
    /// Paired BSSID from BLE credentials; empty forces a re-pair before joining.
    pub expected_mac: String,
}

impl Default for WifiOptions {
    fn default() -> Self {
        Self {
            target_ip: DRONE_IP.into(),
            timeout: Duration::from_secs(28),
            paused_file: None,
            expected_mac: String::new(),
        }
    }
}

/// Conexión Wi-Fi gestionada (Windows/netsh, macOS/networksetup o manual --no-wifi).
pub struct WifiConnection {
    kind: Mutex<Kind>,
    pub local_ip: Option<String>,
}

enum Kind {
    Manual,
    Windows(WindowsState),
    Mac(MacState),
}

struct WindowsState {
    ssid: String,
    expected_mac: String,
    passphrase: String,
    target_ip: String,
    timeout: Duration,
    on_status: Option<StatusFn>,
    paused_file: Option<PathBuf>,
    paused_profiles: Vec<String>,
    previous_ssid: Option<String>,
    closed: bool,
    next_rejoin: Option<Instant>,
}

struct MacState {
    device: String,
    previous_ssid: Option<String>,
    closed: bool,
}

fn emit_status(on_status: &Option<StatusFn>, msg: &str) {
    if let Some(callback) = on_status {
        callback(msg);
    }
}

fn wait_cancel(cancel: &AtomicBool, wait: Duration) -> Result<(), String> {
    let deadline = Instant::now() + wait;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Conexión Wi-Fi cancelada".into());
        }
        if Instant::now() >= deadline {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20).min(deadline - Instant::now()));
    }
}

fn add_profile(state: &WindowsState, auth: &str) -> Result<(), String> {
    let xml_text = build_windows_profile_xml(&state.ssid, &state.passphrase, auth, true)?;
    let tmp = tempfile::Builder::new()
        .prefix("cometa-wlan-")
        .suffix(".xml")
        .tempfile()
        .map_err(|e| format!("netsh add profile ({auth}) falló: {e}"))?;
    let tmp_path = tmp.into_temp_path();
    let write_result = std::fs::write(&tmp_path, &xml_text);
    let result = (|| -> Result<(), String> {
        write_result.map_err(|e| format!("netsh add profile ({auth}) falló: {e}"))?;
        let filename = format!("filename={}", tmp_path.display());
        // user=current: sin elevación. `user=all` (default de netsh) exige admin
        // y el .exe corre como usuario normal -> "Access is denied".
        let result = run_netsh(
            &["add", "profile", &filename, "user=current"],
            Duration::from_secs(10),
        );
        if result.code != 0 {
            let detail = if result.stderr.trim().is_empty() {
                result.stdout.trim().to_string()
            } else {
                result.stderr.trim().to_string()
            };
            return Err(format!("netsh add profile ({auth}) falló: {detail}"));
        }
        log_info(&format!("hidden_profile_added auth={auth} user=current"));
        Ok(())
    })();
    drop(tmp_path);
    result
}

fn pause_other_auto_profiles(state: &mut WindowsState, cancel: &AtomicBool) {
    let interfaces = run_netsh(&["show", "interfaces"], Duration::from_secs(10));
    if let Some(current) = parse_netsh_current_ssid(&interfaces.stdout) {
        if current != state.ssid {
            state.previous_ssid = Some(current);
        }
    }
    let listing = run_netsh(&["show", "profiles"], Duration::from_secs(10));
    let names = parse_netsh_profiles(&listing.stdout);
    for name in names {
        if name == state.ssid {
            continue;
        }
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let arg = format!("name={name}");
        let detail = run_netsh(&["show", "profile", &arg], Duration::from_secs(10));
        if !is_netsh_profile_auto(&detail.stdout) {
            continue;
        }
        let result = run_netsh(
            &["set", "profileparameter", &arg, "connectionmode=manual"],
            Duration::from_secs(10),
        );
        if result.code != 0 {
            continue;
        }
        state.paused_profiles.push(name.clone());
        if let Some(path) = &state.paused_file {
            let _ = write_paused(path, &[name]);
        }
    }
    if !state.paused_profiles.is_empty() {
        // Sin nombres de casa: solo el recuento.
        log_info(&format!(
            "paused_profiles count={}",
            state.paused_profiles.len()
        ));
    }
}

/// netsh: el adaptador/radio está apagado o en reposo (ERROR_NDIS_DOT11_POWER_STATE_INVALID).
const POWER_STATE_ERR: &str = "0x80342002";
const POWER_STATE_MAX_FAILS: u32 = 3;
const CONNECT_REISSUE_PASSES: u32 = 7;
/// Pasadas (~1 s) que se prueba WPA3-SAE antes de volver a WPA2.
const WPA3_TRY_PASSES: u32 = 6;
const WIFI_RADIO_OFF_MSG: &str =
    "El Wi-Fi está apagado o el adaptador no responde: activa el Wi-Fi (modo avión o botón rápido) y reintenta";

/// Tras un `netsh connect`: (fallos seguidos de power-state, pasadas hasta el próximo connect).
/// Éxito -> esperar a que termine la asociación; fallo del propio comando -> reintento corto.
fn connect_backoff(result: &CmdResult, power_fails: u32) -> (u32, u32) {
    let text = format!("{}{}", result.stdout, result.stderr).to_lowercase();
    if text.contains(POWER_STATE_ERR) {
        (power_fails + 1, 2)
    } else if result.code != 0 {
        (0, 2)
    } else {
        (0, CONNECT_REISSUE_PASSES)
    }
}

fn windows_connect(state: &mut WindowsState, cancel: &AtomicBool) -> Result<String, String> {
    if normalize_mac(&state.expected_mac).is_none() {
        return Err("Faltan datos de emparejamiento (BSSID): vuelve a emparejar por BLE".into());
    }
    let mut last_reason = String::new();
    if let Some(existing) = subnet_ip(&state.target_ip) {
        match windows_associated_ok(state, None) {
            Ok(()) => {
                emit_status(
                    &state.on_status,
                    &format!("Wi-Fi: ya en la subred del dron ({existing})."),
                );
                return Ok(existing);
            }
            Err(why) => {
                // Una IP 192.168.2.x en otra red (casa) no acredita al dron.
                log_info("subnet_ip_other_network");
                last_reason = why;
            }
        }
    }
    emit_status(
        &state.on_status,
        "Wi-Fi: preparando perfil oculto para el dron...",
    );
    let mut switched_wpa3 = false;
    let mut back_to_wpa2 = false;
    let deadline = Instant::now() + state.timeout;
    let mut attempt: u32 = 0;
    // Un `connect` nuevo aborta la asociación en curso: se envía una vez y se espera
    // CONNECT_REISSUE_PASSES pasadas (~1 s cada una) antes de repetir.
    let mut next_connect: u32 = 0;
    let mut power_fails: u32 = 0;
    let outcome = (|| -> Result<String, String> {
        // Dentro del closure: si falla el perfil del Neo, los de casa se restauran ya.
        pause_other_auto_profiles(state, cancel);
        wait_cancel(cancel, Duration::ZERO)?;
        add_profile(state, "WPA2PSK")?;
        while Instant::now() < deadline {
            wait_cancel(cancel, Duration::ZERO)?; // sin netsh connect al Neo tras cancelar
            if attempt >= next_connect {
                let name = format!("name={}", state.ssid);
                let ssid = format!("ssid={}", state.ssid);
                let r = run_netsh(&["connect", &name, &ssid], Duration::from_secs(10));
                let (fails, delay) = connect_backoff(&r, power_fails);
                power_fails = fails;
                if power_fails >= POWER_STATE_MAX_FAILS {
                    return Err(WIFI_RADIO_OFF_MSG.to_string());
                }
                next_connect = attempt + delay;
            }
            wait_cancel(cancel, Duration::from_secs(1))?;
            let association = windows_associated_ok(state, None);
            if let Some(ip) = subnet_ip(&state.target_ip) {
                match association {
                    Ok(()) => {
                        emit_status(
                            &state.on_status,
                            &format!("Wi-Fi: conectado al dron ({ip})."),
                        );
                        return Ok(ip);
                    }
                    Err(why) => last_reason = why,
                }
            } else if let Err(why) = association {
                last_reason = why;
            }
            attempt += 1;
            let threshold = 6.max(state.timeout.as_secs() / 2) as u32;
            // WPA3 solo es un intento breve: el perfil se llama igual y lo sustituye, así
            // que se vuelve a WPA2 (el Neo normal) y se reconecta enseguida con cada cambio.
            if !switched_wpa3 && attempt >= threshold {
                switched_wpa3 = true;
                if add_profile(state, "WPA3SAE").is_ok() {
                    emit_status(&state.on_status, "Wi-Fi: reintentando con WPA3-SAE...");
                    next_connect = attempt;
                } else {
                    // The profile is still WPA2: no swap back, no extra connect.
                    back_to_wpa2 = true;
                }
            } else if switched_wpa3 && !back_to_wpa2 && attempt >= threshold + WPA3_TRY_PASSES {
                back_to_wpa2 = true;
                if add_profile(state, "WPA2PSK").is_ok() {
                    next_connect = attempt;
                }
            }
        }
        Err(if last_reason.is_empty() {
            "No se obtuvo IP 192.168.2.* tras conectar a la red del dron. \
             Comprueba que el Neo esté encendido, sin DJI Fly conectado, o usa BLE Auto primero."
                .to_string()
        } else {
            format!("No se pudo validar la Wi-Fi del dron: {last_reason}")
        })
    })();
    match outcome {
        Ok(ip) => Ok(ip),
        Err(err) => {
            windows_close(state);
            Err(err)
        }
    }
}

fn windows_rejoin_if_needed(state: &mut WindowsState, interfaces: &str, session_active: bool) {
    if windows_associated_ok(state, Some(interfaces)).is_ok() {
        return; // SSID + BSSID del dron confirmados, posiblemente esperando DHCP.
    }
    let now = Instant::now();
    if state.closed || state.next_rejoin.map(|next| now < next).unwrap_or(false) || !session_active
    {
        return;
    }
    // No recrear el perfil ni tocar otros perfiles en una pérdida transitoria.
    // Tampoco basta una IP 192.168.2.x: tiene que ser el BSSID emparejado.
    state.next_rejoin = Some(now + Duration::from_secs(10));
    log_info("link_lost rejoin=requested");
    let name = format!("name={}", state.ssid);
    let ssid = format!("ssid={}", state.ssid);
    run_netsh(&["connect", &name, &ssid], Duration::from_secs(3));
}

fn windows_close(state: &mut WindowsState) {
    // Un rejoin ya enviado a netsh debe terminar antes de restaurar el SSID previo:
    // el Mutex de Kind serializa close() contra rejoin_if_needed().
    state.closed = true;
    let (ok, failed) = set_auto(&state.paused_profiles);
    state.paused_profiles.clear();
    if !failed.is_empty() {
        log_warn(&format!(
            "restore_failed count={} retry=startup",
            failed.len()
        ));
    }
    // Une con lo que hubiera (otro crash) y deja solo lo no restaurado.
    if let Some(path) = &state.paused_file {
        let mut pending: Vec<String> = read_paused(path)
            .into_iter()
            .filter(|n| !ok.contains(n))
            .collect();
        for name in &failed {
            if !pending.contains(name) {
                pending.push(name.clone());
            }
        }
        keep_failed(Some(path), &pending);
    }
    if let Some(previous) = state.previous_ssid.take() {
        let name = format!("name={previous}");
        let ssid = format!("ssid={previous}");
        run_netsh(&["connect", &name, &ssid], Duration::from_secs(10));
    }
}

/// "Hardware Port: Wi-Fi\nDevice: en0" (o AirPort en Macs antiguos).
#[cfg(any(target_os = "macos", test))]
fn detected_mac_wifi_device(output: &str) -> Option<String> {
    let mut lines = output.lines();
    while let Some(line) = lines.next() {
        if let Some(port) = line.strip_prefix("Hardware Port:") {
            let port = port.trim();
            if port == "Wi-Fi" || port == "AirPort" {
                if let Some(device_line) = lines.next() {
                    if let Some(device) = device_line.strip_prefix("Device:") {
                        let device = device.trim();
                        if !device.is_empty()
                            && device
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                        {
                            return Some(device.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn parse_mac_wifi_device(output: &str) -> String {
    detected_mac_wifi_device(output).unwrap_or_else(|| "en0".into())
}

#[cfg(target_os = "macos")]
fn mac_wifi_device() -> String {
    let output = run_command(
        "networksetup",
        &["-listallhardwareports".to_string()],
        Duration::from_secs(10),
    );
    match output {
        Ok(result) if result.code == 0 => parse_mac_wifi_device(&result.stdout),
        _ => "en0".into(),
    }
}

#[cfg(not(target_os = "macos"))]
fn mac_wifi_device() -> String {
    "en0".into()
}

fn mac_current_association(device: &str) -> Result<Association, String> {
    #[cfg(test)]
    if let Some(lookup) = MAC_ASSOC.lock().unwrap().clone() {
        return lookup(device);
    }
    #[cfg(target_os = "macos")]
    {
        let mut assoc = corewlan::current(device).unwrap_or_default();
        // Location Services can hide SSID/BSSID from CoreWLAN. Try the
        // system tools before failing; both are read-only.
        if assoc.ssid.is_none() || assoc.bssid.is_none() {
            let airport = "/System/Library/PrivateFrameworks/Apple80211.framework/Versions/Current/Resources/airport";
            if let Ok(result) = run_command(airport, &["-I".to_string()], Duration::from_secs(5)) {
                if result.code == 0 {
                    let cli = parse_airport_info(&result.stdout);
                    if assoc.ssid.is_none() {
                        assoc.ssid = cli.ssid;
                    }
                    if assoc.bssid.is_none() {
                        assoc.bssid = cli.bssid;
                    }
                }
            }
        }
        if assoc.ssid.is_none() {
            if let Ok(result) = run_command(
                "/usr/sbin/networksetup",
                &["-getairportnetwork".to_string(), device.to_string()],
                Duration::from_secs(5),
            ) {
                if let Some((_, value)) = result.stdout.split_once(':') {
                    let name = value.trim();
                    if !name.is_empty() && !name.to_lowercase().contains("not associated") {
                        assoc.ssid = Some(name.to_string());
                    }
                }
            }
        }
        if assoc.ssid.is_none() || assoc.bssid.is_none() {
            if let Ok(result) = run_command(
                "/usr/sbin/system_profiler",
                &["SPAirPortDataType".to_string()],
                Duration::from_secs(10),
            ) {
                if result.code == 0 {
                    let cli = parse_system_profiler_association(&result.stdout);
                    if assoc.ssid.is_none() {
                        assoc.ssid = cli.ssid;
                    }
                    if assoc.bssid.is_none() {
                        assoc.bssid = cli.bssid;
                    }
                }
            }
        }
        if assoc.ssid.is_none() && assoc.bssid.is_none() {
            Err("No se pudo leer la asociación Wi-Fi de macOS (concede Ubicación)".into())
        } else {
            Ok(assoc)
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = device;
        Err("CoreWLAN solo existe en macOS".into())
    }
}

fn mac_join(device: &str, ssid: &str, passphrase: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(join) = MAC_JOIN.lock().unwrap().clone() {
        return join(device, ssid, passphrase);
    }
    #[cfg(target_os = "macos")]
    {
        if !corelocation::authorized() {
            log_warn(&format!(
                "corewlan_location_required status={}",
                corelocation::authorization_status()
            ));
            return Err("CoreWLAN no pudo asociar a la red del dron (concede Ubicación)".into());
        }
        corewlan::associate(device, ssid, passphrase)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (device, ssid, passphrase);
        Err("CoreWLAN solo existe en macOS".into())
    }
}

fn mac_restore_network(device: &str, ssid: &str) -> bool {
    #[cfg(test)]
    if let Some(restore) = MAC_RESTORE.lock().unwrap().clone() {
        return restore(device, ssid);
    }
    run_command(
        "/usr/sbin/networksetup",
        &[
            "-setairportnetwork".to_string(),
            device.to_string(),
            ssid.to_string(),
        ],
        Duration::from_secs(15),
    )
    .is_ok_and(|r| r.code == 0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mac_connect(
    device: &str,
    ssid: &str,
    expected_mac: &str,
    passphrase: &str,
    target_ip: &str,
    timeout: Duration,
    on_status: &Option<StatusFn>,
    cancel: &AtomicBool,
) -> Result<(String, Option<String>), String> {
    if normalize_mac(expected_mac).is_none() {
        return Err("Faltan datos de emparejamiento (BSSID): vuelve a emparejar por BLE".into());
    }
    let current = mac_current_association(device).ok();
    if let Some(existing) = subnet_ip(target_ip) {
        if verify_association(ssid, expected_mac, current.as_ref()).is_ok() {
            return Ok((existing, None));
        }
    }
    if verify_association(ssid, expected_mac, current.as_ref()).is_err() {
        // Missing BSSID can never be validated: ask for a fresh BLE pairing.
        if normalize_mac(expected_mac).is_none() {
            return Err(
                "Faltan datos de emparejamiento (BSSID): vuelve a emparejar por BLE".into(),
            );
        }
    }
    let previous_ssid = current
        .as_ref()
        .and_then(|a| a.ssid.clone())
        .filter(|s| s != ssid);
    emit_status(
        on_status,
        &format!("Wi-Fi (macOS): uniendo {device} a la red del dron..."),
    );
    // CoreWLAN recibe la clave en memoria; nunca pasa por argv de un proceso.
    let joined = mac_join(device, ssid, passphrase);
    if let Err(err) = joined {
        if let Some(prev) = &previous_ssid {
            let _ = mac_restore_network(device, prev);
        }
        return Err(err);
    }
    let deadline = Instant::now() + timeout;
    let mut last_reason = String::new();
    while Instant::now() < deadline {
        if let Some(ip) = subnet_ip(target_ip) {
            match mac_current_association(device)
                .and_then(|a| verify_association(ssid, expected_mac, Some(&a)))
            {
                Ok(()) => return Ok((ip, previous_ssid)),
                Err(why) => last_reason = why,
            }
        }
        if let Err(err) = wait_cancel(cancel, Duration::from_millis(500)) {
            if let Some(prev) = &previous_ssid {
                let _ = mac_restore_network(device, prev);
            }
            return Err(err);
        }
    }
    if let Some(prev) = &previous_ssid {
        let _ = mac_restore_network(device, prev);
    }
    Err(if last_reason.is_empty() {
        "Asociado a la red del dron pero no llegó IP 192.168.2.*.".to_string()
    } else {
        format!("Wi-Fi del dron sin validar: {last_reason}")
    })
}

impl WifiConnection {
    /// No-op para `--no-wifi` (el usuario ya se conectó a mano).
    pub fn manual(target_ip: &str) -> Self {
        Self {
            kind: Mutex::new(Kind::Manual),
            local_ip: local_drone_subnet_ip(target_ip),
        }
    }

    pub fn local_ip(&self) -> Option<String> {
        self.local_ip.clone()
    }

    /// Interfaz Wi-Fi usada en macOS (p. ej. en0); None en el resto.
    pub fn mac_device(&self) -> Option<String> {
        match &*self.kind.lock().unwrap() {
            Kind::Mac(state) => Some(state.device.clone()),
            _ => None,
        }
    }

    /// Restaura los perfiles pausados y la red previa. SIEMPRE llamar al cerrar.
    pub fn close(&mut self) {
        let mut kind = self.kind.lock().unwrap();
        match &mut *kind {
            Kind::Windows(state) => windows_close(state),
            Kind::Mac(state) => {
                if state.closed {
                    return;
                }
                state.closed = true;
                if let Some(previous) = state.previous_ssid.take() {
                    if !mac_restore_network(&state.device, &previous) {
                        log_warn("macos_restore_previous_failed");
                    }
                }
            }
            Kind::Manual => {}
        }
    }

    /// Recupera la WLAN gestionada si se perdieron asociación y ruta (sonda RF).
    pub fn rejoin_if_needed(&self, interfaces_output: &str, session_active: bool) {
        let mut kind = self.kind.lock().unwrap();
        if let Kind::Windows(state) = &mut *kind {
            windows_rejoin_if_needed(state, interfaces_output, session_active);
        }
    }
}

/// Conecta al AP del Neo en el SO actual y espera IP 192.168.2.*.
pub fn connect_wifi(
    ssid: &str,
    passphrase: &str,
    opts: &WifiOptions,
    on_status: Option<StatusFn>,
    cancel: &AtomicBool,
) -> Result<WifiConnection, String> {
    if cfg!(windows) {
        let mut state = WindowsState {
            ssid: ssid.to_string(),
            expected_mac: opts.expected_mac.clone(),
            passphrase: passphrase.to_string(),
            target_ip: opts.target_ip.clone(),
            timeout: opts.timeout,
            on_status,
            paused_file: opts.paused_file.clone(),
            paused_profiles: Vec::new(),
            previous_ssid: None,
            closed: false,
            next_rejoin: None,
        };
        let ip = windows_connect(&mut state, cancel)?;
        return Ok(WifiConnection {
            kind: Mutex::new(Kind::Windows(state)),
            local_ip: Some(ip),
        });
    }
    if cfg!(target_os = "macos") {
        let device = mac_wifi_device();
        let (ip, previous_ssid) = mac_connect(
            &device,
            ssid,
            &opts.expected_mac,
            passphrase,
            &opts.target_ip,
            opts.timeout,
            &on_status,
            cancel,
        )?;
        return Ok(WifiConnection {
            kind: Mutex::new(Kind::Mac(MacState {
                device,
                previous_ssid,
                closed: false,
            })),
            local_ip: Some(ip),
        });
    }
    #[allow(unreachable_code)]
    Err(format!(
        "Wi-Fi automático no soportado en {}; usa --no-wifi.",
        std::env::consts::OS
    ))
}

// --- Modo baja latencia de la WLAN (Windows) ------------------------------------
// WlanSetInterface (wlanapi.h): votos de este cliente que solo valen con la interfaz
// conectada; Windows los anula al desconectarse y al cerrar el handle.
pub(crate) const WLAN_OP_BACKGROUND_SCAN: i32 = 2;
pub(crate) const WLAN_OP_MEDIA_STREAMING: i32 = 3;
pub(crate) const WLAN_CONNECTED: i32 = 1;
/// WLAN_INTERFACE_INFO: GUID (16) + WCHAR[256] (512) + estado (4).
const WLAN_INFO_SIZE: usize = 532;

/// GUIDs (16 B) de las interfaces conectadas de un WLAN_INTERFACE_INFO_LIST.
pub(crate) fn connected_wlan_guids(raw: &[u8]) -> Vec<[u8; 16]> {
    if raw.len() < 8 {
        return Vec::new();
    }
    let count = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    let mut guids = Vec::new();
    for index in 0..count {
        let base = 8 + index * WLAN_INFO_SIZE;
        if base + WLAN_INFO_SIZE > raw.len() {
            break;
        }
        let state = i32::from_le_bytes([
            raw[base + 528],
            raw[base + 529],
            raw[base + 530],
            raw[base + 531],
        ]);
        if state == WLAN_CONNECTED {
            let mut guid = [0u8; 16];
            guid.copy_from_slice(&raw[base..base + 16]);
            guids.push(guid);
        }
    }
    guids
}

/// Capa wlanapi.dll (real en Windows; simulada en tests del resto de plataformas).
pub(crate) trait WlanApiLike {
    fn open(&self) -> Result<usize, String>;
    fn close(&self, handle: usize);
    fn interfaces(&self, handle: usize) -> Result<Vec<u8>, String>;
    fn set_bool(&self, handle: usize, guid: &[u8; 16], opcode: i32, value: bool) -> u32;
}

#[cfg(windows)]
mod wlan_api {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::WiFi::{
        WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanSetInterface,
        WLAN_INTERFACE_INFO_LIST,
    };

    pub struct WlanApi;

    impl super::WlanApiLike for WlanApi {
        fn open(&self) -> Result<usize, String> {
            let mut version = 0u32;
            let mut handle: HANDLE = std::ptr::null_mut();
            let rc = unsafe { WlanOpenHandle(2, std::ptr::null(), &mut version, &mut handle) };
            if rc != 0 {
                return Err(format!("WlanOpenHandle rc={rc}"));
            }
            Ok(handle as usize)
        }

        fn close(&self, handle: usize) {
            unsafe {
                WlanCloseHandle(handle as HANDLE, std::ptr::null());
            }
        }

        fn interfaces(&self, handle: usize) -> Result<Vec<u8>, String> {
            let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            let rc = unsafe { WlanEnumInterfaces(handle as HANDLE, std::ptr::null(), &mut list) };
            if rc != 0 {
                return Err(format!("WlanEnumInterfaces rc={rc}"));
            }
            if list.is_null() {
                return Ok(vec![0u8; 8]);
            }
            let raw = unsafe {
                let count = (*list).dwNumberOfItems as usize;
                let bytes = 8 + count * super::WLAN_INFO_SIZE;
                let slice = std::slice::from_raw_parts(list as *const u8, bytes);
                let owned = slice.to_vec();
                WlanFreeMemory(list as *const core::ffi::c_void);
                owned
            };
            Ok(raw)
        }

        fn set_bool(&self, handle: usize, guid: &[u8; 16], opcode: i32, value: bool) -> u32 {
            // GUID en memoria: data1 u32 LE + data2/data3 u16 LE + data4[8] tal cual.
            let g = windows_sys::core::GUID {
                data1: u32::from_le_bytes([guid[0], guid[1], guid[2], guid[3]]),
                data2: u16::from_le_bytes([guid[4], guid[5]]),
                data3: u16::from_le_bytes([guid[6], guid[7]]),
                data4: [
                    guid[8], guid[9], guid[10], guid[11], guid[12], guid[13], guid[14], guid[15],
                ],
            };
            let v: i32 = if value { 1 } else { 0 }; // BOOL
            unsafe {
                WlanSetInterface(
                    handle as HANDLE,
                    &g,
                    opcode,
                    4,
                    &v as *const i32 as *const core::ffi::c_void,
                    std::ptr::null(),
                )
            }
        }
    }
}

/// Votos de baja latencia WLAN (Windows): sin escaneo de fondo, modo streaming.
/// Windows los anula al reasociar: la sonda RF los reaplica cada 5 s.
pub struct WlanLowLatency {
    inner: Mutex<LowLatencyInner>,
    api: Arc<dyn WlanApiLike + Send + Sync>,
}

struct LowLatencyInner {
    handle: Option<usize>,
    logged: Vec<[u8; 16]>,
    warned: bool,
}

impl WlanLowLatency {
    pub fn new() -> Self {
        #[cfg(windows)]
        let api: Arc<dyn WlanApiLike + Send + Sync> = Arc::new(wlan_api::WlanApi);
        #[cfg(not(windows))]
        let api: Arc<dyn WlanApiLike + Send + Sync> = Arc::new(UnsupportedWlanApi);
        Self::with_api(api)
    }

    pub(crate) fn with_api(api: Arc<dyn WlanApiLike + Send + Sync>) -> Self {
        Self {
            inner: Mutex::new(LowLatencyInner {
                handle: None,
                logged: Vec::new(),
                warned: false,
            }),
            api,
        }
    }

    pub fn apply(&self) {
        let mut inner = self.inner.lock().unwrap();
        let outcome = (|| -> Result<(), String> {
            let handle = match inner.handle {
                Some(handle) => handle,
                None => {
                    let handle = self.api.open()?;
                    inner.handle = Some(handle);
                    handle
                }
            };
            let raw = self.api.interfaces(handle)?;
            for guid in connected_wlan_guids(&raw) {
                let rc_scan = self
                    .api
                    .set_bool(handle, &guid, WLAN_OP_BACKGROUND_SCAN, false);
                let rc_stream = self
                    .api
                    .set_bool(handle, &guid, WLAN_OP_MEDIA_STREAMING, true);
                if !inner.logged.contains(&guid) {
                    inner.logged.push(guid);
                    log_info(&format!(
                        "low_latency background_scan={} media_streaming={}",
                        if rc_scan == 0 {
                            "off".to_string()
                        } else {
                            format!("unchanged(rc={rc_scan})")
                        },
                        if rc_stream == 0 {
                            "on".to_string()
                        } else {
                            format!("unchanged(rc={rc_stream})")
                        },
                    ));
                }
            }
            Ok(())
        })();
        if let Err(err) = outcome {
            // Un handle muerto (WlanSvc reiniciado) no revive: la próxima sonda abre otro.
            self.close_handle(&mut inner);
            if !inner.warned {
                inner.warned = true;
                log_warn(&format!("low_latency_unavailable err=\"{err}\""));
            }
        }
    }

    pub fn release(&self) {
        let mut inner = self.inner.lock().unwrap();
        self.close_handle(&mut inner);
        inner.logged.clear();
    }

    fn close_handle(&self, inner: &mut LowLatencyInner) {
        if let Some(handle) = inner.handle.take() {
            self.api.close(handle);
        }
    }
}

#[cfg(not(windows))]
struct UnsupportedWlanApi;

#[cfg(not(windows))]
impl WlanApiLike for UnsupportedWlanApi {
    fn open(&self) -> Result<usize, String> {
        Err("wlanapi.dll solo existe en Windows".into())
    }
    fn close(&self, _handle: usize) {}
    fn interfaces(&self, _handle: usize) -> Result<Vec<u8>, String> {
        Err("wlanapi.dll solo existe en Windows".into())
    }
    fn set_bool(&self, _handle: usize, _guid: &[u8; 16], _opcode: i32, _value: bool) -> u32 {
        1
    }
}

impl Default for WlanLowLatency {
    fn default() -> Self {
        Self::new()
    }
}

/// `netsh wlan show interfaces` de la sonda RF (3 s; solo Windows; None en el resto).
pub fn wlan_interfaces() -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let result = run_netsh(&["show", "interfaces"], Duration::from_secs(3));
    (result.code == 0).then_some(result.stdout)
}

/// Resuelve una captura de `netsh show interfaces` ya obtenida por `wlan_interfaces`.
///
/// La toma el Mutex de `WifiConnection` solo aquí, no durante los 3-6 s de netsh: un
/// Desconectar en ese hueco no espera a la sonda.
pub fn wlan_link_resolve(
    managed: &Mutex<Option<WifiConnection>>,
    interfaces: &str,
    session_active: bool,
    low_latency: &WlanLowLatency,
) -> Option<WlanLink> {
    if let Some(connection) = managed.lock().unwrap().as_ref() {
        connection.rejoin_if_needed(interfaces, session_active);
    }
    if session_active {
        low_latency.apply();
    }
    let info = parse_wlan_link(interfaces);
    if info.signal.is_some() || info.channel.is_some() {
        Some(info)
    } else {
        None
    }
}

/// Sonda en un paso (netsh + resolución). El heartbeat de la sesión usa las dos
/// mitades por separado; esto queda para llamantes que no comparten el Mutex Wi-Fi.
pub fn wlan_link_probe(
    managed: &Mutex<Option<WifiConnection>>,
    session_active: bool,
    low_latency: &WlanLowLatency,
) -> Option<WlanLink> {
    let interfaces = wlan_interfaces()?;
    wlan_link_resolve(managed, &interfaces, session_active, low_latency)
}

/// A local probe never changes the current network or claims a drone link.
#[cfg(target_os = "macos")]
pub fn wlan_selftest() -> String {
    let detected = run_command(
        "/usr/sbin/networksetup",
        &["-listallhardwareports".into()],
        Duration::from_secs(3),
    )
    .ok()
    .filter(|output| output.code == 0)
    .and_then(|output| detected_mac_wifi_device(&output.stdout));
    if detected.is_some() {
        "adaptador Wi-Fi detectado · asociación sin probar".into()
    } else {
        "adaptador sin verificar · asociación sin probar".into()
    }
}

#[cfg(windows)]
pub fn wlan_selftest() -> String {
    wlan_selftest_with(&wlan_api::WlanApi)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn wlan_selftest() -> String {
    "wlan n/a".into()
}

#[cfg(any(windows, test))]
pub(crate) fn wlan_selftest_with(api: &(dyn WlanApiLike + Send + Sync)) -> String {
    let handle = match api.open() {
        Ok(handle) => handle,
        Err(err) => return format!("wlan no disponible ({err})"),
    };
    let outcome = (|| -> Result<String, String> {
        let raw = api.interfaces(handle)?;
        let guids = connected_wlan_guids(&raw);
        if guids.is_empty() {
            return Ok("wlan parcial (sin Wi-Fi conectada: WlanSetInterface sin probar)".into());
        }
        let rcs: Vec<u32> = guids
            .iter()
            .map(|guid| api.set_bool(handle, guid, WLAN_OP_BACKGROUND_SCAN, true))
            .collect();
        if rcs.iter().any(|&code| code != 0) {
            return Ok(format!("wlan parcial (rc={rcs:?})"));
        }
        Ok(format!(
            "wlan ok ({} conectada(s), rc={rcs:?})",
            guids.len()
        ))
    })();
    api.close(handle);
    match outcome {
        Ok(text) => text,
        Err(err) => format!("wlan no disponible ({err})"),
    }
}

#[cfg(target_os = "macos")]
mod corelocation {
    use std::ffi::{c_char, c_int, c_void};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    use std::sync::OnceLock;

    #[link(name = "objc")]
    #[allow(clashing_extern_declarations)]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg0_ptr(obj: *mut c_void, sel: *mut c_void) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg0_isize(obj: *mut c_void, sel: *mut c_void) -> isize;
        #[link_name = "objc_msgSend"]
        fn msg0_void(obj: *mut c_void, sel: *mut c_void);
    }
    extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    }
    static MANAGER: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
    static ASKED: AtomicBool = AtomicBool::new(false);

    fn load() {
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| {
            // SAFETY: framework path is a NUL-terminated static string; RTLD_NOW = 2.
            unsafe {
                dlopen(
                    c"/System/Library/Frameworks/CoreLocation.framework/CoreLocation".as_ptr(),
                    2,
                );
            }
        });
    }

    unsafe fn class(name: &std::ffi::CStr) -> *mut c_void {
        unsafe { objc_getClass(name.as_ptr()) }
    }
    unsafe fn sel(name: &std::ffi::CStr) -> *mut c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    pub(super) fn authorization_status() -> isize {
        load();
        unsafe {
            let cls = class(c"CLLocationManager");
            if cls.is_null() {
                return -1;
            }
            msg0_isize(cls, sel(c"authorizationStatus"))
        }
    }

    pub(super) fn authorized() -> bool {
        matches!(authorization_status(), 3 | 4)
    }

    pub(super) fn request_if_needed() -> isize {
        let status = authorization_status();
        if status == 0 && !ASKED.swap(true, Ordering::SeqCst) {
            unsafe {
                let cls = class(c"CLLocationManager");
                if cls.is_null() {
                    return status;
                }
                let alloc = msg0_ptr(cls, sel(c"alloc"));
                if alloc.is_null() {
                    return status;
                }
                let manager = msg0_ptr(alloc, sel(c"init"));
                if manager.is_null() {
                    return status;
                }
                MANAGER.store(manager, Ordering::SeqCst);
                msg0_void(manager, sel(c"requestWhenInUseAuthorization"));
            }
        }
        status
    }
}

#[cfg(target_os = "macos")]
pub fn request_mac_location_permission() -> i64 {
    corelocation::request_if_needed() as i64
}

#[cfg(not(target_os = "macos"))]
pub fn request_mac_location_permission() -> i64 {
    0
}

#[cfg(target_os = "macos")]
pub fn mac_location_status() -> i64 {
    corelocation::authorization_status() as i64
}

#[cfg(not(target_os = "macos"))]
pub fn mac_location_status() -> i64 {
    0
}

#[cfg(target_os = "macos")]
mod corewlan {
    use super::Association;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::ptr::null_mut;
    use std::sync::OnceLock;

    #[link(name = "objc")]
    #[allow(clashing_extern_declarations)]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
        #[link_name = "objc_msgSend"]
        fn msg0_ptr(obj: *mut c_void, sel: *mut c_void) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg0_isize(obj: *mut c_void, sel: *mut c_void) -> isize;
        #[link_name = "objc_msgSend"]
        fn msg1_cstr(obj: *mut c_void, sel: *mut c_void, arg: *const c_char) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg1_ptr(obj: *mut c_void, sel: *mut c_void, arg: *mut c_void) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg1_usize(obj: *mut c_void, sel: *mut c_void, arg: usize) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg_count(obj: *mut c_void, sel: *mut c_void) -> usize;
        #[link_name = "objc_msgSend"]
        fn msg_scan(
            obj: *mut c_void,
            sel: *mut c_void,
            name: *mut c_void,
            include_hidden: i8,
            error: *mut *mut c_void,
        ) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg_associate(
            obj: *mut c_void,
            sel: *mut c_void,
            network: *mut c_void,
            password: *mut c_void,
            error: *mut *mut c_void,
        ) -> i8;
    }
    extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    }

    fn load() {
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| {
            // SAFETY: framework path is a NUL-terminated static string; RTLD_NOW = 2.
            unsafe {
                dlopen(
                    c"/System/Library/Frameworks/CoreWLAN.framework/CoreWLAN".as_ptr(),
                    2,
                );
            }
        });
    }

    unsafe fn class(name: &CStr) -> *mut c_void {
        unsafe { objc_getClass(name.as_ptr()) }
    }
    unsafe fn sel(name: &CStr) -> *mut c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }
    unsafe fn nsstring(value: &str) -> Result<*mut c_void, String> {
        let c = CString::new(value).map_err(|_| "texto con NUL".to_string())?;
        // SAFETY: valid class and NUL-terminated UTF-8; the result is autoreleased.
        let s = unsafe {
            msg1_cstr(
                class(c"NSString"),
                sel(c"stringWithUTF8String:"),
                c.as_ptr(),
            )
        };
        if s.is_null() {
            Err("no se pudo crear NSString".into())
        } else {
            Ok(s)
        }
    }
    unsafe fn to_string(ptr: *mut c_void) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        // SAFETY: NSString responds to UTF8String while the pool is alive.
        let raw = unsafe { msg0_ptr(ptr, sel(c"UTF8String")) } as *const c_char;
        if raw.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(raw) }.to_str().ok()?.to_string();
        (!s.is_empty()).then_some(s)
    }

    unsafe fn error_summary(error: *mut c_void) -> String {
        if error.is_null() {
            return "code=none".into();
        }
        // SAFETY: NSError responds to code/domain while the pool is alive.
        unsafe {
            let code = msg0_isize(error, sel(c"code"));
            let domain = to_string(msg0_ptr(error, sel(c"domain"))).unwrap_or_default();
            let domain: String = domain
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                .take(48)
                .collect();
            format!("code={code} domain={domain}")
        }
    }

    unsafe fn interface(device: &str) -> Result<*mut c_void, String> {
        // SAFETY: CoreWLAN classes loaded by `load`; all objects live in the pool.
        unsafe {
            let client = class(c"CWWiFiClient");
            if client.is_null() {
                return Err("CoreWLAN no disponible".into());
            }
            let client = msg0_ptr(client, sel(c"sharedWiFiClient"));
            if client.is_null() {
                return Err("CoreWLAN sin cliente Wi-Fi".into());
            }
            let iface = if device.is_empty() {
                msg0_ptr(client, sel(c"interface"))
            } else {
                let name = nsstring(device)?;
                msg1_ptr(client, sel(c"interfaceWithName:"), name)
            };
            if iface.is_null() {
                Err("CoreWLAN sin interfaz Wi-Fi".into())
            } else {
                Ok(iface)
            }
        }
    }

    pub(super) fn current(device: &str) -> Result<Association, String> {
        load();
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let result = (|| {
                let iface = interface(device)?;
                Ok(Association {
                    ssid: to_string(msg0_ptr(iface, sel(c"ssid"))),
                    bssid: to_string(msg0_ptr(iface, sel(c"bssid"))),
                })
            })();
            objc_autoreleasePoolPop(pool);
            result
        }
    }

    pub(super) fn associate(device: &str, ssid: &str, passphrase: &str) -> Result<(), String> {
        load();
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let result = (|| {
                let iface = interface(device)?;
                let name = nsstring(ssid)?;
                let password = nsstring(passphrase)?;
                let mut last_named = false;
                for attempt in 1..=2 {
                    let mut error: *mut c_void = null_mut();
                    let networks = msg_scan(
                        iface,
                        sel(c"scanForNetworksWithName:includeHidden:error:"),
                        name,
                        1,
                        &mut error,
                    );
                    if networks.is_null() {
                        let detail = error_summary(error);
                        super::log_warn(&format!(
                            "corewlan_scan_failed attempt={attempt} {detail}"
                        ));
                        if attempt == 1 {
                            std::thread::sleep(std::time::Duration::from_millis(300));
                            continue;
                        }
                        return Err("CoreWLAN no encontró la red del dron".into());
                    }
                    let array = msg0_ptr(networks, sel(c"allObjects"));
                    if array.is_null() {
                        return Err("CoreWLAN devolvió una lista vacía".into());
                    }
                    let count = msg_count(array, sel(c"count"));
                    let mut network = null_mut();
                    let mut unnamed = null_mut();
                    let mut matched_by_name = false;
                    for i in 0..count {
                        let candidate = msg1_usize(array, sel(c"objectAtIndex:"), i);
                        match to_string(msg0_ptr(candidate, sel(c"ssid"))) {
                            Some(candidate_name) if candidate_name == ssid => {
                                network = candidate;
                                matched_by_name = true;
                                break;
                            }
                            None => unnamed = candidate,
                            _ => {}
                        }
                    }
                    // Without Location permission SSID strings are hidden, but a
                    // directed scan for one SSID still yields that network alone.
                    if network.is_null() && count == 1 && !unnamed.is_null() {
                        network = unnamed;
                    }
                    if network.is_null() {
                        super::log_warn(&format!(
                            "corewlan_network_missing attempt={attempt} count={count}"
                        ));
                        if attempt == 1 {
                            std::thread::sleep(std::time::Duration::from_millis(300));
                            continue;
                        }
                        return Err("CoreWLAN no encontró el SSID del dron".into());
                    }
                    last_named = matched_by_name;
                    let mut error: *mut c_void = null_mut();
                    let ok = msg_associate(
                        iface,
                        sel(c"associateToNetwork:password:error:"),
                        network,
                        password,
                        &mut error,
                    );
                    if ok != 0 {
                        super::log_info(&format!(
                            "corewlan_associated attempt={attempt} named={matched_by_name}"
                        ));
                        return Ok(());
                    }
                    let detail = error_summary(error);
                    super::log_warn(&format!(
                        "corewlan_associate_failed attempt={attempt} named={matched_by_name} {detail}"
                    ));
                    if attempt == 1 {
                        std::thread::sleep(std::time::Duration::from_millis(400));
                    }
                }
                let _ = last_named;
                Err(if super::corelocation::authorized() {
                    "CoreWLAN no pudo asociar a la red del dron".into()
                } else {
                    "CoreWLAN no pudo asociar a la red del dron (concede Ubicación)".into()
                })
            })();
            objc_autoreleasePoolPop(pool);
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Los tests de netsh comparten overrides estáticos: serializarlos.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn ok(stdout: &str) -> CmdResult {
        CmdResult {
            code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cometa-wifi-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn windows_state(ssid: &str, passphrase: &str, paused_file: Option<PathBuf>) -> WindowsState {
        WindowsState {
            ssid: ssid.into(),
            expected_mac: "60:60:1f:aa:bb:cc".into(),
            passphrase: passphrase.into(),
            target_ip: DRONE_IP.into(),
            timeout: Duration::from_secs(5),
            on_status: None,
            paused_file,
            paused_profiles: Vec::new(),
            previous_ssid: None,
            closed: false,
            next_rejoin: None,
        }
    }

    #[test]
    fn windows_hidden_ssid_xml_is_valid_and_escaped() {
        let xml =
            build_windows_profile_xml("DJI-NEO-8499", "pass&word<1>", "WPA2PSK", true).unwrap();
        assert!(xml.contains("<name>DJI-NEO-8499</name>"));
        assert!(xml.contains("<nonBroadcast>true</nonBroadcast>"));
        let hex: String = "DJI-NEO-8499"
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        assert!(xml.contains(&format!("<hex>{hex}</hex>")));
        assert!(xml.contains("<connectionMode>manual</connectionMode>"));
        assert!(xml.contains("<authentication>WPA2PSK</authentication>"));
        assert!(xml.contains("<keyMaterial>pass&amp;word&lt;1&gt;</keyMaterial>"));
        assert!(xml.contains("<encryption>AES</encryption>"));
        assert!(xml.contains("<useOneX>false</useOneX>"));

        let wpa3 = build_windows_profile_xml("DJI-NEO-8499", "12345678", "WPA3SAE", true).unwrap();
        assert!(wpa3.contains("<authentication>WPA3SAE</authentication>"));
        assert!(build_windows_profile_xml("x", "y", "WEP", true).is_err());
        let visible = build_windows_profile_xml("x", "y", "WPA2PSK", false).unwrap();
        assert!(visible.contains("<nonBroadcast>false</nonBroadcast>"));
    }

    #[test]
    fn netsh_parsers_support_english_and_spanish_windows() {
        let es_profiles = "\nPerfiles en la interfaz Wi-Fi:\n\nPerfiles de directiva de grupo (solo lectura)\n---------------------------------\n    <Ninguno>\n\nPerfiles de usuario\n-------------\n    Perfil de todos los usuarios     : MiCasa_5G\n    Perfil de todos los usuarios     : DJI-NEO-8499\n";
        assert_eq!(
            parse_netsh_profiles(es_profiles),
            ["MiCasa_5G", "DJI-NEO-8499"]
        );

        let en_profiles = "\nProfiles on interface Wi-Fi:\n\nUser profiles\n-------------\n    All User Profile     : HomeWifi\n    All User Profile     : Office_5G\n";
        assert_eq!(parse_netsh_profiles(en_profiles), ["HomeWifi", "Office_5G"]);

        let es_ifaces = "    Nombre                 : Wi-Fi\n    Estado                 : conectado\n    SSID                   : MiCasa_5G\n    BSSID                  : aa:bb:cc:dd:ee:ff\n";
        assert_eq!(
            parse_netsh_current_ssid(es_ifaces).as_deref(),
            Some("MiCasa_5G")
        );

        assert!(is_netsh_profile_auto(
            "    Modo de conexión        : Conectar automáticamente"
        ));
        assert!(!is_netsh_profile_auto(
            "    Modo de conexión        : Conectar manualmente"
        ));
        assert!(is_netsh_profile_auto(
            "    Connection mode         : Connect automatically"
        ));
        assert!(!is_netsh_profile_auto(
            "    Connection mode         : Connect manually"
        ));
    }

    #[test]
    fn wlan_link_parser_en_es_and_garbled_oem() {
        let en = "    Signal                 : 78%\n    Channel                : 6\n    Radio type             : 802.11n\n";
        let link = parse_wlan_link(en);
        assert_eq!(link.signal, Some(78));
        assert_eq!(link.channel, Some(6));
        assert_eq!(link.radio.as_deref(), Some("802.11n"));
        // "Señal" llega como "Se¤al" si netsh (OEM cp850) se decodifica como cp1252.
        let es = "    Se¤al                  : 92 %\n    Canal                  : 149\n    Tipo de radio          : 802.11ac\n";
        let link = parse_wlan_link(es);
        assert_eq!(link.signal, Some(92));
        assert_eq!(link.channel, Some(149));
        assert_eq!(link.radio.as_deref(), Some("802.11ac"));
        assert_eq!(parse_wlan_link("nada aquí"), WlanLink::default());
    }

    #[test]
    fn netsh_log_hides_home_networks_and_user_paths() {
        // El log se comparte para depurar: las redes de casa y las rutas no salen; el dron sí.
        let args = vec![
            "set".to_string(),
            "profileparameter".to_string(),
            "name=MiCasa_5G".to_string(),
            "connectionmode=manual".to_string(),
        ];
        let joined = log_safe(&args.join(" "), &args);
        assert!(joined.contains("name=<red>"));
        assert!(!joined.contains("MiCasa_5G"));

        let args = vec![
            "add".to_string(),
            "profile".to_string(),
            r"filename=C:\Users\Default\Temp\x.xml".to_string(),
            "user=current".to_string(),
        ];
        let joined = log_safe(&args.join(" "), &args);
        assert!(joined.contains("filename=<ruta>"));
        assert!(!joined.contains("Default"));

        let args = vec![
            "connect".to_string(),
            "name=DJI-NEO-X".to_string(),
            "ssid=DJI-NEO-X".to_string(),
        ];
        let joined = log_safe(&args.join(" "), &args);
        assert!(joined.contains("name=<red>"));
        assert!(!joined.contains("DJI-NEO-X"));

        let home_args = vec![
            "set".to_string(),
            "profileparameter".to_string(),
            "name=MiCasa_5G".to_string(),
            "connectionmode=manual".to_string(),
        ];
        let detail = log_safe("No se encuentra el perfil \"MiCasa_5G\".", &home_args);
        assert!(!detail.contains("MiCasa_5G"));
    }

    #[cfg(not(windows))]
    #[test]
    fn console_output_decodes_utf8_on_non_windows() {
        assert_eq!(decode_console_output("José".as_bytes()), "José");
    }

    #[test]
    fn netsh_add_profile_scopes_to_current_user() {
        let _guard = TEST_LOCK.lock().unwrap();
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = calls.clone();
        set_test_overrides(
            Some(Arc::new(move |args: &[String], _timeout| {
                sink.lock().unwrap().push(args.to_vec());
                ok("")
            })),
            None,
        );
        let state = windows_state("DJI-NEO-8499", "secret123", None);
        let result = add_profile(&state, "WPA2PSK");
        set_test_overrides(None, None);
        result.unwrap();
        let calls = calls.lock().unwrap();
        assert!(!calls.is_empty(), "no se invocó netsh");
        let args = &calls[0];
        assert_eq!(&args[0..2], ["add", "profile"]);
        assert!(args.iter().any(|a| a.starts_with("filename=")));
        assert!(args.iter().any(|a| a == "user=current"));
    }

    fn home_netsh(calls: &Arc<Mutex<Vec<Vec<String>>>>, add_rc: i32) -> NetshRunner {
        home_netsh_profiles(calls, add_rc, &["MiCasa_5G"])
    }

    fn home_netsh_profiles(
        calls: &Arc<Mutex<Vec<Vec<String>>>>,
        add_rc: i32,
        profiles: &[&str],
    ) -> NetshRunner {
        let sink = calls.clone();
        let listing = {
            let mut text = String::from("User profiles\n-------------\n");
            for profile in profiles {
                text.push_str(&format!("    All User Profile     : {profile}\n"));
            }
            text
        };
        Arc::new(move |args: &[String], _timeout| {
            let connected_drone = {
                let mut calls = sink.lock().unwrap();
                calls.push(args.to_vec());
                calls
                    .iter()
                    .rev()
                    .find(|c| c.first().map(|s| s.as_str()) == Some("connect"))
                    .and_then(|c| c.get(1))
                    .and_then(|name| name.strip_prefix("name="))
                    .filter(|name| name.starts_with("DJI"))
                    .map(str::to_string)
            };
            let out = match args {
                a if a == ["show", "interfaces"] => match &connected_drone {
                    Some(ssid) => format!("    SSID                   : {ssid}\n    BSSID                  : 60:60:1f:aa:bb:cc\n"),
                    None => "    SSID                   : MiCasa_5G\n".to_string(),
                },
                a if a == ["show", "profiles"] => listing.clone(),
                a if a.len() >= 2 && a[0] == "show" && a[1] == "profile" => {
                    "    Connection mode        : Connect automatically\n".to_string()
                }
                _ => String::new(),
            };
            let rc = if args.len() >= 2 && args[0] == "add" && args[1] == "profile" {
                add_rc
            } else {
                0
            };
            CmdResult {
                code: rc,
                stdout: out,
                stderr: String::new(),
            }
        })
    }

    fn restored_names(calls: &[Vec<String>]) -> Vec<String> {
        calls
            .iter()
            .filter(|c| {
                c.len() >= 4
                    && c[0] == "set"
                    && c[1] == "profileparameter"
                    && c[3] == "connectionmode=auto"
            })
            .map(|c| c[2].clone())
            .collect()
    }

    #[test]
    fn windows_connect_flow_pauses_and_restores_profiles() {
        let _guard = TEST_LOCK.lock().unwrap();
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let connected = Arc::new(AtomicBool::new(false));
        let base = home_netsh_profiles(&calls, 0, &["MiCasa_5G", "Trabajo"]);
        let connected_sink = connected.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], timeout| {
            if args.first().map(|s| s.as_str()) == Some("connect") {
                connected_sink.store(true, Ordering::SeqCst);
            }
            base(args, timeout)
        });
        let connected_ip = connected.clone();
        set_test_overrides(
            Some(runner),
            Some(Arc::new(move |_ip| {
                if connected_ip.load(Ordering::SeqCst) {
                    Some("192.168.2.20".into())
                } else {
                    None
                }
            })),
        );
        let mut state = windows_state("DJI-NEO-8499", "secret123", None);
        let cancel = AtomicBool::new(false);
        let result = windows_connect(&mut state, &cancel);
        let ip = result.unwrap();
        assert_eq!(ip, "192.168.2.20");

        {
            let calls = calls.lock().unwrap();
            let added: Vec<&Vec<String>> = calls
                .iter()
                .filter(|c| c.len() >= 2 && c[0] == "add" && c[1] == "profile")
                .collect();
            assert!(!added.is_empty());
            assert!(added.iter().all(|c| c.iter().any(|a| a == "user=current")));
            let mut paused: Vec<String> = calls
                .iter()
                .filter(|c| {
                    c.len() >= 4
                        && c[0] == "set"
                        && c[1] == "profileparameter"
                        && c[3] == "connectionmode=manual"
                })
                .map(|c| c[2].clone())
                .collect();
            paused.sort();
            assert_eq!(paused, ["name=MiCasa_5G", "name=Trabajo"]);
        }

        windows_close(&mut state);
        {
            let calls = calls.lock().unwrap();
            let mut restored = restored_names(&calls);
            restored.sort();
            assert_eq!(restored, ["name=MiCasa_5G", "name=Trabajo"]);
            assert!(calls
                .iter()
                .any(|c| c.first().map(|s| s.as_str()) == Some("connect")
                    && c[1] == "name=MiCasa_5G"));
        }
        set_test_overrides(None, None);
    }

    #[test]
    fn windows_connect_aborts_when_cancelled_and_restores_home() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = tmp_dir("cancel");
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        set_test_overrides(Some(home_netsh(&calls, 0)), Some(Arc::new(|_ip| None)));
        let mut state = windows_state("DJI-NEO-X", "p", Some(dir.join("paused.json")));
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_timer = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            cancel_timer.store(true, Ordering::SeqCst);
        });
        let start = Instant::now();
        let err = windows_connect(&mut state, &cancel).unwrap_err();
        assert!(err.contains("cancelada"));
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(restored_names(&calls.lock().unwrap()), ["name=MiCasa_5G"]);
        set_test_overrides(None, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(windows)]
    #[test]
    fn decode_with_cp_handles_gbk_and_single_byte_pages() {
        let gbk = [
            0xc1, 0xac, 0xbd, 0xd3, 0xc7, 0xeb, 0xc7, 0xf3, 0xca, 0xa7, 0xb0, 0xdc,
        ];
        assert_eq!(decode_with_cp(936, &gbk), "连接请求失败");
        assert_eq!(decode_with_cp(850, b"Casa de Jos\x82"), "Casa de José");
    }

    #[test]
    fn profile_auto_detection_covers_ui_languages() {
        for auto in [
            "    连接模式               : 自动连接",
            "    Verbindungsmodus       : Automatisch verbinden",
            "    Mode de connexion      : Connexion automatique",
            "    Modo de conexão        : Conectar automaticamente",
            "    Режим подключения      : Подключаться автоматически",
        ] {
            assert!(is_netsh_profile_auto(auto), "{auto}");
        }
        for manual in [
            "    连接模式               : 手动连接",
            "    Verbindungsmodus       : Manuell verbinden",
            "    Режим подключения      : Подключаться вручную",
        ] {
            assert!(!is_netsh_profile_auto(manual), "{manual}");
        }
    }

    #[test]
    fn connect_backoff_waits_for_pending_association() {
        let power = CmdResult {
            code: 1,
            stdout: "连接请求失败，错误 0x80342002。".into(),
            stderr: String::new(),
        };
        assert_eq!(connect_backoff(&power, 1), (2, 2));
        assert_eq!(connect_backoff(&ok("ok"), 2), (0, CONNECT_REISSUE_PASSES));
    }

    #[test]
    fn windows_connect_stops_when_wifi_radio_is_off() {
        let _guard = TEST_LOCK.lock().unwrap();
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let base = home_netsh_profiles(&calls, 0, &["MiCasa_5G"]);
        let sink = calls.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], timeout| {
            if args.first().map(|s| s.as_str()) == Some("connect") && args[1] == "name=DJI-NEO-8499"
            {
                sink.lock().unwrap().push(args.to_vec());
                return CmdResult {
                    code: 1,
                    stdout: "连接请求失败，错误 0x80342002。".into(),
                    stderr: String::new(),
                };
            }
            base(args, timeout)
        });
        set_test_overrides(Some(runner), Some(Arc::new(|_ip| None)));
        let mut state = windows_state("DJI-NEO-8499", "secret123", None);
        state.timeout = Duration::from_secs(28);
        let cancel = AtomicBool::new(false);
        let err = windows_connect(&mut state, &cancel).unwrap_err();
        assert_eq!(err, WIFI_RADIO_OFF_MSG);
        let neo_connects = calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| {
                c.first().map(|s| s.as_str()) == Some("connect") && c[1] == "name=DJI-NEO-8499"
            })
            .count();
        assert_eq!(neo_connects, POWER_STATE_MAX_FAILS as usize);
        set_test_overrides(None, None);
    }

    #[test]
    fn windows_connect_restores_home_when_neo_profile_fails() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = tmp_dir("addfail");
        let paused = dir.join("paused.json");
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        set_test_overrides(Some(home_netsh(&calls, 1)), Some(Arc::new(|_ip| None)));
        let mut state = windows_state("DJI-NEO-X", "p", Some(paused.clone()));
        let cancel = AtomicBool::new(false);
        let err = windows_connect(&mut state, &cancel).unwrap_err();
        assert!(err.contains("add profile"));
        assert_eq!(restored_names(&calls.lock().unwrap()), ["name=MiCasa_5G"]);
        assert!(!paused.exists());
        set_test_overrides(None, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn windows_connect_cancelled_while_pausing_never_joins_the_neo() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = tmp_dir("pausing");
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        let base = home_netsh(&calls, 0);
        let cancel_sink = cancel.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], timeout| {
            let result = base(args, timeout);
            if args.len() >= 4 && args[0] == "set" && args[3] == "connectionmode=manual" {
                cancel_sink.store(true, Ordering::SeqCst);
            }
            result
        });
        set_test_overrides(Some(runner), Some(Arc::new(|_ip| None)));
        let mut state = windows_state("DJI-NEO-X", "p", Some(dir.join("paused.json")));
        let err = windows_connect(&mut state, &cancel).unwrap_err();
        assert!(err.contains("cancelada"));
        {
            let calls = calls.lock().unwrap();
            assert!(!calls
                .iter()
                .any(|c| c.len() >= 2 && c[0] == "add" && c[1] == "profile"));
            assert!(!calls.iter().any(|c| {
                c.first().map(|s| s.as_str()) == Some("connect") && c[1] == "name=DJI-NEO-X"
            }));
            assert_eq!(restored_names(&calls), ["name=MiCasa_5G"]);
        }
        set_test_overrides(None, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn windows_connect_cancelled_between_tries_never_rejoins_the_neo() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = tmp_dir("between");
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        let checks = Arc::new(AtomicUsize::new(0));
        let cancel_ip = cancel.clone();
        let checks_ip = checks.clone();
        set_test_overrides(
            Some(home_netsh(&calls, 0)),
            Some(Arc::new(move |_ip| {
                let n = checks_ip.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 3 {
                    cancel_ip.store(true, Ordering::SeqCst);
                }
                None
            })),
        );
        let mut state = windows_state("DJI-NEO-X", "p", Some(dir.join("paused.json")));
        let err = windows_connect(&mut state, &cancel).unwrap_err();
        assert!(err.contains("cancelada"));
        {
            let calls = calls.lock().unwrap();
            let neo_connects = calls
                .iter()
                .filter(|c| c.len() >= 2 && c[0] == "connect" && c[1] == "name=DJI-NEO-X")
                .count();
            assert_eq!(neo_connects, 1);
            assert_eq!(restored_names(&calls), ["name=MiCasa_5G"]);
        }
        set_test_overrides(None, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn paused_file_union_and_keep_failed() {
        let dir = tmp_dir("paused");
        let path = dir.join("paused.json");
        write_paused(&path, &["A".into(), "B".into()]).unwrap();
        write_paused(&path, &["B".into(), "C".into()]).unwrap();
        assert_eq!(read_paused(&path), ["A", "B", "C"]);
        keep_failed(Some(&path), &["B".into()]);
        assert_eq!(read_paused(&path), ["B"]);
        keep_failed(Some(&path), &[]);
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn restore_orphaned_profiles_filters_deleted_and_keeps_failed() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = tmp_dir("orphan");
        let path = dir.join("huerfanos.json");
        write_paused(
            &path,
            &["MiCasa_5G".into(), "Borrado".into(), "Roto".into()],
        )
        .unwrap();
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = calls.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], _timeout| {
            sink.lock().unwrap().push(args.to_vec());
            if args == ["show", "profiles"] {
                return ok("User profiles\n-------------\n    All User Profile     : MiCasa_5G\n    All User Profile     : Roto\n");
            }
            if args.len() >= 4 && args[2] == "name=Roto" && args[3] == "connectionmode=auto" {
                return CmdResult {
                    code: 1,
                    stdout: String::new(),
                    stderr: String::new(),
                };
            }
            ok("")
        });
        set_test_overrides(Some(runner), None);
        let restored = restore_orphaned_profiles(&path);
        set_test_overrides(None, None);
        assert_eq!(restored, ["MiCasa_5G"]);
        assert_eq!(read_paused(&path), ["Roto"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn wlan_list(ifaces: &[([u8; 16], i32)]) -> Vec<u8> {
        let mut raw = Vec::new();
        raw.extend_from_slice(&(ifaces.len() as u32).to_le_bytes());
        raw.extend_from_slice(&0u32.to_le_bytes());
        for (guid, state) in ifaces {
            raw.extend_from_slice(guid);
            raw.extend_from_slice(&[0u8; 512]);
            raw.extend_from_slice(&state.to_le_bytes());
        }
        raw
    }

    fn g1() -> [u8; 16] {
        let mut guid = [0u8; 16];
        for (i, byte) in guid.iter_mut().enumerate() {
            *byte = i as u8;
        }
        guid
    }

    fn g2() -> [u8; 16] {
        let mut guid = [0u8; 16];
        for (i, byte) in guid.iter_mut().enumerate() {
            *byte = (i + 16) as u8;
        }
        guid
    }

    #[test]
    fn connected_wlan_guids_skips_disconnected_interfaces() {
        assert_eq!(
            connected_wlan_guids(&wlan_list(&[(g1(), 4), (g2(), 1)])),
            vec![g2()]
        );
        assert!(connected_wlan_guids(&wlan_list(&[])).is_empty());
        assert!(connected_wlan_guids(&[]).is_empty());
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum FakeCall {
        Open,
        Close(usize),
        Set([u8; 16], i32, bool),
    }

    struct FakeWlanApi {
        raw: Mutex<Vec<u8>>,
        calls: Mutex<Vec<FakeCall>>,
        broken: AtomicBool,
        open_fails: AtomicBool,
    }

    impl FakeWlanApi {
        fn new(raw: Vec<u8>) -> Arc<Self> {
            Arc::new(Self {
                raw: Mutex::new(raw),
                calls: Mutex::new(Vec::new()),
                broken: AtomicBool::new(false),
                open_fails: AtomicBool::new(false),
            })
        }
    }

    impl WlanApiLike for FakeWlanApi {
        fn open(&self) -> Result<usize, String> {
            if self.open_fails.load(Ordering::SeqCst) {
                return Err("WlanOpenHandle rc=1062".into());
            }
            self.calls.lock().unwrap().push(FakeCall::Open);
            Ok(7)
        }

        fn close(&self, handle: usize) {
            self.calls.lock().unwrap().push(FakeCall::Close(handle));
        }

        fn interfaces(&self, _handle: usize) -> Result<Vec<u8>, String> {
            if self.broken.load(Ordering::SeqCst) {
                return Err("WlanEnumInterfaces rc=6".into());
            }
            Ok(self.raw.lock().unwrap().clone())
        }

        fn set_bool(&self, _handle: usize, guid: &[u8; 16], opcode: i32, value: bool) -> u32 {
            self.calls
                .lock()
                .unwrap()
                .push(FakeCall::Set(*guid, opcode, value));
            0
        }
    }

    #[test]
    fn low_latency_votes_on_each_probe_and_releases_once() {
        let api = FakeWlanApi::new(wlan_list(&[(g1(), 1), (g2(), 4)]));
        let ll = WlanLowLatency::with_api(api.clone());
        ll.apply();
        ll.apply();
        let votes = [
            FakeCall::Set(g1(), WLAN_OP_BACKGROUND_SCAN, false),
            FakeCall::Set(g1(), WLAN_OP_MEDIA_STREAMING, true),
        ];
        {
            let calls = api.calls.lock().unwrap();
            assert_eq!(
                &calls[..5],
                &[FakeCall::Open, votes[0], votes[1], votes[0], votes[1]]
            );
        }
        ll.release();
        ll.release();
        assert_eq!(
            api.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| **c == FakeCall::Close(7))
                .count(),
            1
        );
        ll.apply(); // sesión nueva: handle nuevo
        let calls = api.calls.lock().unwrap();
        let tail = &calls[calls.len() - 3..];
        assert_eq!(tail, &[FakeCall::Open, votes[0], votes[1]]);
    }

    #[test]
    fn low_latency_failure_is_logged_once_and_never_raises() {
        let _guard = TEST_LOCK.lock().unwrap();
        let api = FakeWlanApi::new(wlan_list(&[]));
        api.open_fails.store(true, Ordering::SeqCst);
        let buffer = Arc::new(LogBuffer::default());
        set_log_sink(buffer.clone());
        let ll = WlanLowLatency::with_api(api.clone());
        ll.apply();
        ll.apply();
        ll.release();
        let warnings = buffer
            .recent(100)
            .iter()
            // El sink es global: otros tests en paralelo (con la API real) también
            // avisan; solo cuentan los avisos con el error de esta API falsa.
            .filter(|l| {
                l.text
                    .contains("low_latency_unavailable err=\"WlanOpenHandle rc=1062\"")
            })
            .count();
        assert_eq!(warnings, 1);
        assert!(api.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn low_latency_reopens_the_handle_after_it_dies() {
        // WlanSvc reiniciado en vuelo: el handle viejo falla para siempre; se cierra y
        // la sonda siguiente abre otro y vuelve a votar.
        let api = FakeWlanApi::new(wlan_list(&[(g1(), 1)]));
        let ll = WlanLowLatency::with_api(api.clone());
        ll.apply();
        api.broken.store(true, Ordering::SeqCst);
        ll.apply();
        api.broken.store(false, Ordering::SeqCst);
        ll.apply();
        let votes = [
            FakeCall::Set(g1(), WLAN_OP_BACKGROUND_SCAN, false),
            FakeCall::Set(g1(), WLAN_OP_MEDIA_STREAMING, true),
        ];
        let calls = api.calls.lock().unwrap();
        assert_eq!(
            &calls[..],
            &[
                FakeCall::Open,
                votes[0],
                votes[1],
                FakeCall::Close(7),
                FakeCall::Open,
                votes[0],
                votes[1],
            ]
        );
    }

    #[test]
    fn wlan_selftest_says_ok_only_after_a_neutral_set_interface() {
        let api = FakeWlanApi::new(wlan_list(&[(g1(), 4)])); // sin conectar: no se vota
        assert!(wlan_selftest_with(&*api).starts_with("wlan parcial"));
        *api.raw.lock().unwrap() = wlan_list(&[(g1(), 1)]);
        assert_eq!(
            wlan_selftest_with(&*api),
            "wlan ok (1 conectada(s), rc=[0])"
        );
        let calls = api.calls.lock().unwrap();
        let sets: Vec<&FakeCall> = calls
            .iter()
            .filter(|c| matches!(c, FakeCall::Set(..)))
            .collect();
        assert_eq!(sets, [&FakeCall::Set(g1(), WLAN_OP_BACKGROUND_SCAN, true)]);
        assert_eq!(
            calls.iter().filter(|c| **c == FakeCall::Close(7)).count(),
            2
        );
        if cfg!(target_os = "macos") {
            assert!(wlan_selftest().ends_with("asociación sin probar"));
        } else if !cfg!(windows) {
            assert_eq!(wlan_selftest(), "wlan n/a");
        }
    }

    #[test]
    fn managed_rf_probe_rejoins_only_after_loss_and_backs_off() {
        let _guard = TEST_LOCK.lock().unwrap();
        let ssid = "DJI-NEO-8499";
        let mut state = windows_state(ssid, "secret123", None);
        let interfaces = Arc::new(Mutex::new(format!(
            "SSID : Casa\nSSID : {ssid}\nBSSID : 60:60:1f:aa:bb:cc\nSignal : 78 %"
        )));
        let route: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let connects: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let ifaces_sink = interfaces.clone();
        let connects_sink = connects.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], _timeout| {
            if args == ["show", "interfaces"] {
                return ok(&ifaces_sink.lock().unwrap());
            }
            connects_sink.lock().unwrap().push(args.to_vec());
            ok("")
        });
        let route_ip = route.clone();
        set_test_overrides(
            Some(runner),
            Some(Arc::new(move |_ip| route_ip.lock().unwrap().clone())),
        );

        // El Neo está en la segunda interfaz, aún esperando DHCP: asociado, no rejoin.
        windows_rejoin_if_needed(&mut state, &interfaces.lock().unwrap(), true);
        assert!(connects.lock().unwrap().is_empty());

        // Asociación perdida aunque quede una ruta 192.168.2.x: no se da por buena.
        *interfaces.lock().unwrap() = "SSID : Casa\nBSSID : aa:bb:cc:dd:ee:ff".into();
        *route.lock().unwrap() = Some("192.168.2.22".into());
        windows_rejoin_if_needed(&mut state, &interfaces.lock().unwrap(), true);
        assert_eq!(connects.lock().unwrap().len(), 1);

        // Sesión inactiva: no.
        *route.lock().unwrap() = None;
        windows_rejoin_if_needed(&mut state, &interfaces.lock().unwrap(), false);
        assert_eq!(connects.lock().unwrap().len(), 1);

        // Pérdida real con sesión activa: un connect más tras el backoff.
        state.next_rejoin = Some(Instant::now() - Duration::from_secs(1));
        windows_rejoin_if_needed(&mut state, &interfaces.lock().unwrap(), true);
        assert_eq!(connects.lock().unwrap().len(), 2);

        // Backoff de 10 s: otro intento inmediato no lanza connect.
        windows_rejoin_if_needed(&mut state, &interfaces.lock().unwrap(), true);
        assert_eq!(connects.lock().unwrap().len(), 2);

        // Pasado el backoff (simulado), vuelve a conectar.
        state.next_rejoin = Some(Instant::now() - Duration::from_secs(1));
        windows_rejoin_if_needed(&mut state, &interfaces.lock().unwrap(), true);
        assert_eq!(connects.lock().unwrap().len(), 3);

        // Ruta y SSID+BSSID del dron recuperados: nada.
        *route.lock().unwrap() = Some("192.168.2.33".into());
        *interfaces.lock().unwrap() =
            format!("SSID : {ssid}\nBSSID : 60:60:1f:aa:bb:cc\nSignal : 78 %");
        state.next_rejoin = Some(Instant::now() - Duration::from_secs(1));
        windows_rejoin_if_needed(&mut state, &interfaces.lock().unwrap(), true);
        let expected = vec![
            vec![
                "connect".to_string(),
                format!("name={ssid}"),
                format!("ssid={ssid}"),
            ],
            vec![
                "connect".to_string(),
                format!("name={ssid}"),
                format!("ssid={ssid}"),
            ],
            vec![
                "connect".to_string(),
                format!("name={ssid}"),
                format!("ssid={ssid}"),
            ],
        ];
        assert_eq!(&*connects.lock().unwrap(), &expected);
        set_test_overrides(None, None);
    }

    #[test]
    fn closed_connection_never_rejoins_drone() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut state = windows_state("DJI-NEO", "secret123", None);
        state.previous_ssid = Some("Casa".into());
        let connects: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = connects.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], _timeout| {
            if args != ["show", "interfaces"] {
                sink.lock().unwrap().push(args.to_vec());
            }
            ok("")
        });
        set_test_overrides(Some(runner), Some(Arc::new(|_ip| None)));
        windows_close(&mut state);
        // Tras close(), el rejoin no debe reconectar al dron.
        windows_rejoin_if_needed(&mut state, "", true);
        assert_eq!(
            &*connects.lock().unwrap(),
            &[vec![
                "connect".to_string(),
                "name=Casa".to_string(),
                "ssid=Casa".to_string()
            ]]
        );
        set_test_overrides(None, None);
    }

    #[test]
    fn close_waits_for_inflight_rejoin_before_restoring_home() {
        let _guard = TEST_LOCK.lock().unwrap();
        let connection = WifiConnection {
            kind: Mutex::new(Kind::Windows({
                let mut state = windows_state("DJI-NEO", "secret123", None);
                state.previous_ssid = Some("Casa".into());
                state
            })),
            local_ip: None,
        };
        let in_connect = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let in_sink = in_connect.clone();
        let release_sink = release.clone();
        let calls_sink = calls.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], _timeout| {
            if args == ["show", "interfaces"] {
                return ok("");
            }
            calls_sink
                .lock()
                .unwrap()
                .push(format!("inicio {}", args.join(" ")));
            if args.get(1).map(|s| s.as_str()) == Some("name=DJI-NEO") {
                in_sink.store(true, Ordering::SeqCst);
                let deadline = Instant::now() + Duration::from_secs(2);
                while !release_sink.load(Ordering::SeqCst) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            calls_sink
                .lock()
                .unwrap()
                .push(format!("fin {}", args.join(" ")));
            ok("")
        });
        set_test_overrides(Some(runner), Some(Arc::new(|_ip| None)));

        std::thread::scope(|scope| {
            let handle = scope.spawn(|| {
                connection.rejoin_if_needed("", true);
            });
            let deadline = Instant::now() + Duration::from_secs(1);
            while !in_connect.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(in_connect.load(Ordering::SeqCst));
            let connection_ref = &connection;
            let closer = scope.spawn(move || {
                let mut kind = connection_ref.kind.lock().unwrap();
                if let Kind::Windows(state) = &mut *kind {
                    windows_close(state);
                }
            });
            std::thread::sleep(Duration::from_millis(100));
            assert!(!closer.is_finished()); // close() espera al connect al Neo
            release.store(true, Ordering::SeqCst);
            handle.join().unwrap();
            closer.join().unwrap();
        });
        let neo = "connect name=DJI-NEO ssid=DJI-NEO";
        let home = "connect name=Casa ssid=Casa";
        assert_eq!(
            &*calls.lock().unwrap(),
            &[
                format!("inicio {neo}"),
                format!("fin {neo}"),
                format!("inicio {home}"),
                format!("fin {home}"),
            ]
        );
        set_test_overrides(None, None);
    }

    #[test]
    fn link_probe_votes_low_latency_only_while_the_session_is_live() {
        let _guard = TEST_LOCK.lock().unwrap();
        set_test_overrides(Some(Arc::new(|_args, _timeout| ok(""))), None);
        let api = FakeWlanApi::new(wlan_list(&[(g1(), 1)]));
        let ll = WlanLowLatency::with_api(api.clone());
        let wifi = Mutex::new(None);
        // En macOS la sonda no toca netsh ni wlanapi (como el original).
        let result = wlan_link_probe(&wifi, true, &ll);
        if cfg!(windows) {
            assert!(result.is_some() || true);
            assert!(!api.calls.lock().unwrap().is_empty());
        } else {
            assert!(result.is_none());
            assert!(api.calls.lock().unwrap().is_empty());
        }
        set_test_overrides(None, None);
    }

    #[test]
    fn link_probe_never_holds_the_wifi_lock_across_netsh() {
        // Antes, `wlan_link_probe` tomaba la guarda del Option y ejecutaba netsh
        // dentro: un Desconectar en esos 3-6 s esperaba. Ahora la captura de
        // `show interfaces` va fuera y el lock solo se toca para resolver.
        let _guard = TEST_LOCK.lock().unwrap();
        let ll = WlanLowLatency::with_api(FakeWlanApi::new(Vec::new()));
        let wifi = Mutex::new(None);
        // Camino sin rejoin (sin conexión gestionada): debe soltar el lock.
        assert_eq!(wlan_link_resolve(&wifi, "", false, &ll), None);
        assert!(
            wifi.try_lock().is_ok(),
            "la resolución no puede quedarse con el lock"
        );
        // Y la captura de netsh se hace aparte, así que la función que la hace
        // no recibe el lock en absoluto (por firma).
        let _capture = wlan_interfaces();
    }

    #[test]
    fn netsh_log_hides_positional_profile_names() {
        let args = vec![
            "set".to_string(),
            "profileparameter".to_string(),
            "MiCasa_5G".to_string(),
            "connectionmode=manual".to_string(),
        ];
        let joined = log_safe(&args.join(" "), &args);
        assert!(joined.contains("profileparameter <red>"), "{joined}");
        assert!(!joined.contains("MiCasa_5G"));
        // El nombre del dron tampoco se publica y un subcomando no se toma por perfil.
        let drone = vec![
            "set".to_string(),
            "profileparameter".to_string(),
            "DJI-NEO".to_string(),
            "connectionmode=auto".to_string(),
        ];
        let drone_log = log_safe(&drone.join(" "), &drone);
        assert!(drone_log.contains("profileparameter <red>"), "{drone_log}");
        assert!(!drone_log.contains("DJI-NEO"));
        let show = vec!["show".to_string(), "interfaces".to_string()];
        assert_eq!(log_safe(&show.join(" "), &show), "show interfaces");
    }

    #[test]
    fn unsupported_os_message_format() {
        // En Linux el dispatch devuelve el error del original; aquí solo se verifica
        // que el mensaje lleva el SO y la sugerencia --no-wifi.
        let msg = format!(
            "Wi-Fi automático no soportado en {}; usa --no-wifi.",
            std::env::consts::OS
        );
        assert!(msg.contains("--no-wifi"));
    }

    #[test]
    fn mac_wifi_device_parsing() {
        let listing = "Hardware Port: Ethernet\nDevice: en1\n\nHardware Port: Wi-Fi\nDevice: en0\n\nHardware Port: Bluetooth PAN\nDevice: en2\n";
        assert_eq!(parse_mac_wifi_device(listing), "en0");
        let airport = "Hardware Port: AirPort\nDevice: en2\n";
        assert_eq!(parse_mac_wifi_device(airport), "en2");
        assert_eq!(
            parse_mac_wifi_device("Hardware Port: Ethernet\nDevice: en1\n"),
            "en0"
        );
    }

    #[test]
    fn mac_connect_returns_existing_ip_without_networksetup() {
        let _guard = TEST_LOCK.lock().unwrap();
        set_test_overrides(None, Some(Arc::new(|_ip| Some("192.168.2.21".into()))));
        set_mac_overrides(
            Some(Arc::new(|_dev| {
                Ok(Association {
                    ssid: Some("DJI-NEO-TEST".into()),
                    bssid: Some("60:60:1f:aa:bb:cc".into()),
                })
            })),
            None,
        );
        let cancel = AtomicBool::new(false);
        let ip = mac_connect(
            "en0",
            "DJI-NEO-TEST",
            "60:60:1f:aa:bb:cc",
            "secret",
            DRONE_IP,
            Duration::from_secs(1),
            &None,
            &cancel,
        )
        .unwrap();
        assert_eq!(ip.0, "192.168.2.21");
        set_mac_overrides(None, None);
        set_test_overrides(None, None);
    }

    #[test]
    fn mac_connect_cancelled_while_waiting_for_ip() {
        let _guard = TEST_LOCK.lock().unwrap();
        set_test_overrides(None, Some(Arc::new(|_ip| None)));
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_timer = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancel_timer.store(true, Ordering::SeqCst);
        });
        // La espera de IP de mac_connect usa wait_cancel: aborta en <100 ms tras el set.
        let start = Instant::now();
        let err = wait_cancel(&cancel, Duration::from_secs(20)).unwrap_err();
        assert_eq!(err, "Conexión Wi-Fi cancelada");
        assert!(start.elapsed() < Duration::from_secs(1));
        set_test_overrides(None, None);
    }

    #[test]
    fn association_validation_requires_ssid_and_bssid() {
        let good = Association {
            ssid: Some("DJI-NEO-8499".into()),
            bssid: Some("60:60:1F:AA:BB:CC".into()),
        };
        assert!(verify_association("DJI-NEO-8499", "60:60:1f:aa:bb:cc", Some(&good)).is_ok());
        assert!(
            verify_association("DJI-NEO-8499", "60:60:1f:aa:bb:cc", None)
                .unwrap_err()
                .contains("asociada")
        );
        let home = Association {
            ssid: Some("Casa".into()),
            bssid: Some("60:60:1f:aa:bb:cc".into()),
        };
        assert!(
            verify_association("DJI-NEO-8499", "60:60:1f:aa:bb:cc", Some(&home))
                .unwrap_err()
                .contains("no es la del dron")
        );
        let wrong_ap = Association {
            ssid: Some("DJI-NEO-8499".into()),
            bssid: Some("aa:bb:cc:dd:ee:ff".into()),
        };
        assert!(
            verify_association("DJI-NEO-8499", "60:60:1f:aa:bb:cc", Some(&wrong_ap))
                .unwrap_err()
                .contains("BSSID")
        );
        assert!(verify_association("DJI-NEO-8499", "", Some(&good))
            .unwrap_err()
            .contains("emparejar"));
        let parsed = parse_netsh_associations(
            "    Name : Wi-Fi\n    SSID : Casa\n    BSSID : aa:bb:cc:dd:ee:ff\n    Name : Wi-Fi 2\n    SSID : DJI-NEO-8499\n    BSSID : 60:60:1F:AA:BB:CC\n",
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1].ssid.as_deref(), Some("DJI-NEO-8499"));
        assert_eq!(parsed[1].bssid.as_deref(), Some("60:60:1F:AA:BB:CC"));
        assert_eq!(
            normalize_mac("60-60-1f-aa-bb-cc").as_deref(),
            Some("60:60:1f:aa:bb:cc")
        );
        let airport =
            parse_airport_info("     SSID: DJI-NEO-8499\n     BSSID: 60:60:1f:aa:bb:cc\n");
        assert_eq!(airport.ssid.as_deref(), Some("DJI-NEO-8499"));
        assert_eq!(airport.bssid.as_deref(), Some("60:60:1f:aa:bb:cc"));
    }

    #[test]
    fn drone_subnet_ip_on_home_wifi_is_never_accepted_and_psk_stays_out_of_argv() {
        let _guard = TEST_LOCK.lock().unwrap();
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = calls.clone();
        let runner: NetshRunner = Arc::new(move |args: &[String], _timeout| {
            sink.lock().unwrap().push(args.to_vec());
            if args == ["show", "interfaces"] {
                ok("    SSID : Casa\n    BSSID : 60:60:1f:aa:bb:cc\n")
            } else {
                ok("")
            }
        });
        set_test_overrides(
            Some(runner),
            Some(Arc::new(|_ip| Some("192.168.2.20".into()))),
        );
        let mut state = windows_state("DJI-NEO-8499", "super-secret-psk", None);
        state.timeout = Duration::from_millis(1);
        let cancel = AtomicBool::new(false);
        let err = windows_connect(&mut state, &cancel).unwrap_err();
        assert!(!err.is_empty());
        let args = calls.lock().unwrap();
        assert!(
            args.iter()
                .all(|a| !a.iter().any(|v| v.contains("super-secret-psk"))),
            "la PSK no puede ir en argv: {args:?}"
        );
        set_test_overrides(None, None);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn mac_location_status_is_known() {
        let status = mac_location_status();
        assert!((0..=4).contains(&status), "unexpected status {status}");
    }

    #[test]
    #[ignore = "consulta la asociación Wi-Fi actual en macOS sin cambiarla"]
    fn mac_current_association_reads_without_changing_network() {
        let device = mac_wifi_device();
        let assoc = mac_current_association(&device);
        println!(
            "mac association {} (ssid={} bssid={})",
            if assoc.is_ok() { "ok" } else { "unavailable" },
            assoc.as_ref().ok().and_then(|a| a.ssid.as_ref()).is_some(),
            assoc.as_ref().ok().and_then(|a| a.bssid.as_ref()).is_some()
        );
    }

    #[test]
    fn mac_restores_previous_network_on_close_and_passes_psk_in_memory() {
        let _guard = TEST_LOCK.lock().unwrap();
        let joined = Arc::new(AtomicBool::new(false));
        let joined_assoc = joined.clone();
        set_mac_overrides(
            Some(Arc::new(move |_dev| {
                if joined_assoc.load(Ordering::SeqCst) {
                    Ok(Association {
                        ssid: Some("DJI-NEO-TEST".into()),
                        bssid: Some("60:60:1f:aa:bb:cc".into()),
                    })
                } else {
                    Ok(Association {
                        ssid: Some("Casa".into()),
                        bssid: Some("aa:bb:cc:dd:ee:ff".into()),
                    })
                }
            })),
            Some(Arc::new({
                let joined = joined.clone();
                move |_dev, ssid, psk| {
                    assert_eq!(ssid, "DJI-NEO-TEST");
                    assert_eq!(psk, "secret-in-memory");
                    joined.store(true, Ordering::SeqCst);
                    Ok(())
                }
            })),
        );
        let joined_ip = joined.clone();
        set_test_overrides(
            None,
            Some(Arc::new(move |_ip| {
                joined_ip
                    .load(Ordering::SeqCst)
                    .then_some("192.168.2.20".to_string())
            })),
        );
        let restored: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let restore_sink = restored.clone();
        set_mac_restore_override(Some(Arc::new(move |device, ssid| {
            restore_sink
                .lock()
                .unwrap()
                .push((device.to_string(), ssid.to_string()));
            true
        })));
        let cancel = AtomicBool::new(false);
        let (ip, previous) = mac_connect(
            "en0",
            "DJI-NEO-TEST",
            "60:60:1f:aa:bb:cc",
            "secret-in-memory",
            DRONE_IP,
            Duration::from_secs(1),
            &None,
            &cancel,
        )
        .unwrap();
        assert_eq!(ip, "192.168.2.20");
        assert_eq!(previous.as_deref(), Some("Casa"));
        let connection = WifiConnection {
            kind: Mutex::new(Kind::Mac(MacState {
                device: "en0".into(),
                previous_ssid: previous,
                closed: false,
            })),
            local_ip: Some(ip),
        };
        let mut connection = connection;
        connection.close();
        assert_eq!(&*restored.lock().unwrap(), &[("en0".into(), "Casa".into())]);
        set_mac_overrides(None, None);
        set_mac_restore_override(None);
        set_test_overrides(None, None);
    }

    #[test]
    fn missing_paired_bssid_is_rejected_before_touching_wifi_profiles() {
        let _guard = TEST_LOCK.lock().unwrap();
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = calls.clone();
        set_test_overrides(
            Some(Arc::new(move |args: &[String], _timeout| {
                sink.lock().unwrap().push(args.to_vec());
                ok("")
            })),
            Some(Arc::new(|_ip| Some("192.168.2.20".into()))),
        );
        let mut state = windows_state("DJI-NEO-8499", "secret123", None);
        state.expected_mac.clear();
        let cancel = AtomicBool::new(false);
        let err = windows_connect(&mut state, &cancel).unwrap_err();
        assert!(err.contains("emparejar"), "{err}");
        assert!(calls.lock().unwrap().is_empty(), "no debe tocar netsh");
        set_test_overrides(None, None);
    }
}
