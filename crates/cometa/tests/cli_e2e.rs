use std::net::{SocketAddr, UdpSocket};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cometa_core::duml::DumlPacket;
use cometa_core::swudp::{udp_header, T_CMD, T_STAT, T_SYN};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_cometa")
}

fn isolated_command(home: &Path) -> Command {
    let mut command = Command::new(bin());
    command
        .env("COMETA_HOME", home)
        .env("COMETA_FLIGHTS", home.join("flights"))
        .env("COMETA_MODELS_DIR", home.join("models"))
        .env("COMETA_LANG", "es")
        .env_remove("COMETA_MANIFEST")
        .env_remove("COMETA_AFTER_UPDATE");
    command
}

/// Solo serializa las pruebas de este proceso. Nunca cierra una app ajena.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn cli_version_help_and_error_exit_codes() {
    let _serial = serial();
    let ver = Command::new(bin()).arg("--version").output().unwrap();
    assert!(ver.status.success());
    let ver_txt = String::from_utf8_lossy(&ver.stdout);
    assert!(
        ver_txt.contains(concat!("Cometa ", env!("CARGO_PKG_VERSION"))),
        "stdout={ver_txt}"
    );

    let help = Command::new(bin()).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--selftest"));

    let bad = Command::new(bin())
        .arg("--bandera-inexistente")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));

    let home = tempfile::tempdir().unwrap();
    let no_route = isolated_command(home.path())
        .arg("--headless")
        .output()
        .unwrap();
    // Puede fallar por falta de ruta (2) o por otra instancia (3): ambas son
    // rechazos correctos antes de tocar el dron.
    let code = no_route.status.code();
    assert!(
        code == Some(2) || code == Some(3),
        "código inesperado: {code:?}, stderr={}",
        String::from_utf8_lossy(&no_route.stderr)
    );
}

#[test]
fn cli_selftest_succeeds() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let out = isolated_command(home.path())
        .arg("--selftest")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "selftest falló: {stdout}");
    assert!(stdout.contains("UDP: udp ok"), "stdout={stdout}");
    assert!(stdout.contains("VÍDEO:"), "stdout={stdout}");
    assert!(
        stdout.contains("[selftest] SIN PROBAR: Bluetooth"),
        "stdout={stdout}"
    );
    assert!(stdout.contains("[selftest] OK LOCAL"), "stdout={stdout}");
}

#[test]
fn an_engine_that_does_not_load_fails_its_trial_and_says_why() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let mut child = isolated_command(home.path())
        .arg(cometa_core::detect::gpu::FLAG)
        .arg(home.path().join("missing.dll"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Whoever asks holds its input open until it ends.
    let input = child.stdin.take();
    let out = child.wait_with_output().unwrap();
    drop(input);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("onnxruntime"), "stdout={stdout}");
}

/// The engine the user downloaded can stop loading: an antivirus that spoils it, or a newer
/// Cometa that asks for more. It goes away and the vision stays with the one of the package.
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn a_downloaded_engine_that_stops_loading_goes_away() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("directml");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["ready", "onnxruntime.dll"] {
        std::fs::write(dir.join(name), b"broken").unwrap();
    }
    let out = isolated_command(home.path())
        .env_remove("ORT_DYLIB_PATH")
        .arg("--selftest")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!dir.exists());
}

// En Windows el mutex real es de toda la sesión. La prueba unitaria de
// single_instance usa un nombre aislado para evitar bloquear al usuario.
#[cfg(not(windows))]
#[test]
fn single_instance_lock_rejects_second_process_with_exit_code_3() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let first = std::fs::File::create(home.path().join("cometa-rs.lock")).unwrap();
    first.try_lock().unwrap();
    let second = isolated_command(home.path())
        .arg("--headless")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert_eq!(second.status.code(), Some(3), "stderr={stderr}");
    assert!(stderr.contains("Cometa ya está abierta"), "stderr={stderr}");
    assert!(!home.path().join("flights").exists());
}

#[test]
fn single_instance_invalid_profile_reports_access_error_before_initializing_devices() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let profile = home.path().join("profile");
    std::fs::write(&profile, b"sentinel").unwrap();
    let out = isolated_command(&profile)
        .arg("--headless")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr={stderr}");
    assert!(
        stderr.contains("carpeta de configuración"),
        "stderr={stderr}"
    );
    assert!(
        !stderr.contains("Cometa ya está abierta"),
        "stderr={stderr}"
    );
    assert_eq!(std::fs::read(profile).unwrap(), b"sentinel");
}

/// Cierra solo el hijo de la prueba y recoge el servidor local incluso si
/// falla una aserción. El resto de los tests usa Command::output, que espera.
struct UdpProbe<'a> {
    child: &'a mut Child,
    stop: Arc<AtomicBool>,
    server: Option<std::thread::JoinHandle<()>>,
}

impl<'a> UdpProbe<'a> {
    fn new(child: &'a mut Child) -> Self {
        Self {
            child,
            stop: Arc::new(AtomicBool::new(false)),
            server: None,
        }
    }
}

impl Drop for UdpProbe<'_> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

#[test]
fn udp_probe_reaps_its_own_child_on_unwind() {
    const WAIT: &str = "COMETA_E2E_WAIT_CHILD";
    if std::env::var_os(WAIT).is_some() {
        // El proceso hijo solo espera. El límite también protege ante regresiones.
        std::thread::sleep(Duration::from_secs(10));
        return;
    }
    let _serial = serial();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "cli_e2e::udp_probe_reaps_its_own_child_on_unwind",
        ])
        .env(WAIT, "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _probe = UdpProbe::new(&mut child);
        panic!("fallo simulado en la prueba UDP");
    }));
    let status = child.try_wait().unwrap();
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(result.is_err());
    assert!(status.is_some_and(|s| !s.success()));
}

#[test]
fn headless_udp_completes_live_handshake_and_never_leaks_psk_in_log() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let drone = UdpSocket::bind("127.0.0.1:0").unwrap();
    drone.set_nonblocking(true).unwrap();
    let port = drone.local_addr().unwrap().port();

    // Pasamos también --psk con un secreto centinela para verificar que argv NUNCA se vuelca a cometa.log.
    let secret_psk = "SUPER_SECRET_PSK_DO_NOT_LOG_98765";
    let mut child = isolated_command(home.path())
        .args([
            "--headless",
            "--no-wifi",
            "--dry",
            "--psk",
            secret_psk,
            "--ip",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let mut probe = UdpProbe::new(&mut child);
    let stop2 = Arc::clone(&probe.stop);
    probe.server = Some(std::thread::spawn(move || {
        let mut buf = [0u8; 65535];
        let mut session = 0u16;
        let mut client: Option<SocketAddr> = None;
        let mut win_start = 0u16;
        let mut win_end = 0u16;
        let mut last_beacon = Instant::now() - Duration::from_secs(1);
        while !stop2.load(Ordering::Relaxed) {
            let mut got = false;
            while let Ok((n, from)) = drone.recv_from(&mut buf) {
                got = true;
                client = Some(from);
                let d = &buf[..n];
                if d.len() < 8 {
                    continue;
                }
                session = u16::from_le_bytes([d[2], d[3]]);
                match d[6] {
                    T_SYN => {
                        if n >= 10 {
                            win_start = u16::from_le_bytes([d[8], d[9]]);
                            win_end = win_start.wrapping_add(8);
                        }
                        let mut syn_ack = udp_header(9, session, 0, T_SYN).to_vec();
                        syn_ack.push(0x01);
                        let _ = drone.send_to(&syn_ack, from);
                    }
                    T_CMD => {
                        let seq = u16::from_le_bytes([d[4], d[5]]);
                        win_start = seq;
                        win_end = win_start.wrapping_add(8);
                        let mut stat = udp_header(34, session, 0x40, T_STAT).to_vec();
                        let mut payload = [0u8; 26];
                        payload[16..18].copy_from_slice(&win_start.to_le_bytes());
                        payload[18..20].copy_from_slice(&win_end.to_le_bytes());
                        stat.extend_from_slice(&payload);
                        let _ = drone.send_to(&stat, from);
                    }
                    _ => {}
                }
            }
            if let Some(peer) = client {
                if session != 0 && last_beacon.elapsed() >= Duration::from_millis(80) {
                    last_beacon = Instant::now();
                    let mut bp = [0u8; 55];
                    bp[1] = 0x04;
                    bp[2] = 0x02;
                    bp[4..24].copy_from_slice(&[0x31; 20]);
                    bp[24..27].copy_from_slice(&[4, 4, 4]);
                    bp[51] = 0x04;
                    let beacon = DumlPacket::new(0xE9, 0xEE, 0x0074, 0x00, 0x51, 0x13, bp.to_vec())
                        .encode()
                        .unwrap();
                    let mut op = [0u8; 39];
                    op[32..36].copy_from_slice(&0x02u32.to_le_bytes());
                    op[36] = 10;
                    let osd = DumlPacket::new(0x03, 0x02, 0x0100, 0x00, 0x03, 0x43, op.to_vec())
                        .encode()
                        .unwrap();
                    let mut payload = [0u8; 26];
                    payload[16..18].copy_from_slice(&win_start.to_le_bytes());
                    payload[18..20].copy_from_slice(&win_end.to_le_bytes());
                    let mut body = payload.to_vec();
                    body.extend_from_slice(&beacon);
                    body.extend_from_slice(&osd);
                    let mut stat =
                        udp_header((8 + body.len()) as u16, session, 0x40, T_STAT).to_vec();
                    stat.extend_from_slice(&body);
                    let _ = drone.send_to(&stat, peer);
                }
            }
            if !got {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }));

    let log_file = home.path().join("cometa.log");
    let t0 = Instant::now();
    let mut reached_live = false;
    while t0.elapsed() < Duration::from_secs(6) {
        if let Some(status) = probe.child.try_wait().unwrap() {
            panic!("Cometa terminó antes de completar la prueba UDP ({status}). Comprueba que no haya otra copia abierta.");
        }
        if let Ok(text) = std::fs::read_to_string(&log_file) {
            if text.contains("[udp] syn_ack")
                && text.contains("[wlm] link state=granted")
                && text.contains("[telemetry] first_osd")
            {
                reached_live = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    drop(probe);

    let log_text = std::fs::read_to_string(&log_file).unwrap_or_default();
    assert!(
        reached_live,
        "cometa --headless no alcanzó sesión viva: log=\n{log_text}"
    );
    assert!(
        !log_text.contains(secret_psk),
        "FUGA DE SECRETO: la PSK apareció en cometa.log"
    );
}
