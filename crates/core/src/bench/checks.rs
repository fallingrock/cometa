//! Reglas del banco (anexo C §3.5, con los umbrales de la IMU en LSB como
//! corrige su verificación adversarial) y perfil esperado del dron.
//!
//! Funciones puras sobre [`Reading`]: no hablan con el puerto. Los textos van
//! en castellano llano; la UI los traduce con `ui.tsv`.

use super::proto::{
    self, feature, sensor, serial_fn, Analog, ArmingConfig, Attitude, BatteryConfig, BatteryState,
    BoardInfo, FailsafeConfig, FlashSummary, ModeRange, MotorTelemetry, RawImu, RxConfig,
    SerialPortConfig, Status,
};
use serde::Serialize;
use std::collections::VecDeque;

/// Valores esperados (no sensibles) del dron, sacados de su copia de seguridad.
#[derive(Debug, Clone, Copy)]
pub struct Profile {
    pub name: &'static str,
    pub firmware: (u8, u8, u8),
    pub board_id: &'static str,
    pub board_name: &'static str,
    pub modes: &'static [ModeRange],
    pub features: u32,
    /// Puerto del receptor (2 = UART3).
    pub rx_port: u8,
    pub serialrx_provider: u8,
    pub failsafe_procedure: u8,
    pub failsafe_delay_ds: u8,
    pub cells: u8,
}

const fn mode(permanent_id: u8, aux: u8, start_us: u16, end_us: u16) -> ModeRange {
    ModeRange {
        permanent_id,
        aux,
        start_us,
        end_us,
    }
}

/// BetaFPV Meteor75 Pro P1 / HD (`cli-diff-all.txt`, `cli-serial.txt`,
/// `cli-dump-all.txt` del 13-dic-2026; anexo C §2).
pub const METEOR75_PRO: Profile = Profile {
    name: "Meteor75 Pro P1 / HD",
    firmware: (4, 5, 3),
    board_id: "SG47",
    board_name: "BETAFPVG473",
    modes: &[
        mode(0, 0, 1700, 2100),  // ARM, AUX1
        mode(1, 1, 900, 1300),   // ANGLE, AUX2
        mode(2, 1, 1300, 1700),  // HORIZON, AUX2
        mode(13, 3, 1700, 2100), // BEEPER, AUX4
        mode(35, 2, 1700, 2100), // FLIP OVER AFTER CRASH (tortuga), AUX3
    ],
    features: feature::RX_SERIAL | feature::OSD | feature::AIRMODE | feature::ANTI_GRAVITY,
    rx_port: 2,
    serialrx_provider: proto::SERIALRX_CRSF,
    failsafe_procedure: proto::FAILSAFE_DROP,
    failsafe_delay_ds: 15,
    cells: 1,
};

/// Últimas versiones conocidas al escribir el banco.
/// shortcut: tabla fija a 13-dic-2026; consultar las releases en E2b.
const LATEST_45: (u8, u8, u8) = (4, 5, 5);
const LATEST: (u8, u8, u8) = (26, 12, 2);

/// Todo lo leído del FC. Solo guarda resúmenes de los identificadores.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Reading {
    pub variant: Option<String>,
    pub api: Option<(u8, u8)>,
    pub version: Option<(u8, u8, u8)>,
    pub board: Option<BoardInfo>,
    pub uid_hash: Option<String>,
    pub usb_serial_hash: Option<String>,
    pub status: Option<Status>,
    pub imu: Option<RawImu>,
    pub attitude: Option<Attitude>,
    pub analog: Option<Analog>,
    pub battery: Option<BatteryState>,
    pub battery_config: Option<BatteryConfig>,
    pub flash: Option<FlashSummary>,
    pub features: Option<u32>,
    pub rx: Option<RxConfig>,
    pub failsafe: Option<FailsafeConfig>,
    pub modes: Option<Vec<ModeRange>>,
    pub serial: Option<Vec<SerialPortConfig>>,
    pub arming: Option<ArmingConfig>,
    pub motors: Option<Vec<MotorTelemetry>>,
    /// Últimas muestras de la IMU (ventana de reposo para B10 y B11).
    #[serde(skip)]
    pub imu_window: VecDeque<RawImu>,
    /// Segundos que lleva activa cada bandera de armado (0 = apagada).
    #[serde(skip)]
    pub flag_age_s: [f32; 32],
}

/// Muestras mínimas de la IMU para juzgar el reposo.
pub const IMU_MIN_SAMPLES: usize = 30;

impl Reading {
    pub fn api_or_default(&self) -> (u8, u8) {
        self.api.unwrap_or((1, 46))
    }

    /// Nombres de las banderas de armado activas.
    pub fn flags(&self) -> Vec<String> {
        self.status.as_ref().map_or_else(Vec::new, |s| {
            proto::active_flags(s.arming_flags, s.arming_flag_count, self.api_or_default())
        })
    }

    /// Edad de una bandera por nombre (0 si no está).
    pub fn flag_age(&self, name: &str) -> f32 {
        let Some(s) = &self.status else { return 0.0 };
        proto::arming_flag_names(s.arming_flag_count, self.api_or_default())
            .iter()
            .position(|n| n == name)
            .filter(|&i| s.arming_flags & (1 << i) != 0)
            .map_or(0.0, |i| self.flag_age_s[i].max(f32::MIN_POSITIVE))
    }

    pub fn has_flag(&self, name: &str) -> bool {
        self.flag_age(name) > 0.0
    }

    pub fn battery_present(&self) -> bool {
        self.battery.is_some_and(|b| b.cells > 0)
    }

    /// Actualiza la edad de las banderas tras un `MSP_STATUS` nuevo.
    pub fn age_flags(&mut self, dt_s: f32) {
        let flags = self.status.as_ref().map_or(0, |s| s.arming_flags);
        for (i, age) in self.flag_age_s.iter_mut().enumerate() {
            *age = if flags & (1 << i) != 0 {
                *age + dt_s
            } else {
                0.0
            };
        }
    }

    pub fn push_imu(&mut self, imu: RawImu) {
        self.imu = Some(imu);
        if self.imu_window.len() >= 150 {
            self.imu_window.pop_front();
        }
        self.imu_window.push_back(imu);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Estado {
    /// No aplicable o sin datos.
    Na,
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub titulo: &'static str,
    pub estado: Estado,
    pub valor: String,
    pub explicacion: &'static str,
    pub accion: &'static str,
}

fn check(
    id: &'static str,
    titulo: &'static str,
    estado: Estado,
    valor: impl Into<String>,
    explicacion: &'static str,
    accion: &'static str,
) -> Check {
    Check {
        id,
        titulo,
        estado,
        valor: valor.into(),
        explicacion,
        accion,
    }
}

/// Aviso fijo de la página: el banco no protege del armado.
pub const NOTICE: &str =
    "Cometa solo lee: no bloquea el armado. Quita las hélices antes de conectar la batería.";

const NO_DATA: &str = "Sin datos todavía.";
const WAIT_IMU: &str = "Faltan muestras: deja el dron quieto unos segundos.";

/// Qué significa una bandera de armado en esta mesa (anexo C §3.4).
pub fn flag_verdict(name: &str, r: &Reading) -> (Estado, &'static str) {
    use Estado::*;
    let battery = r.battery_present();
    let age = r.flag_age(name);
    match name {
        "NOGYRO" => (Fail, "No se detecta el giroscopio: así no puede volar."),
        "FAILSAFE" => (Warn, "El failsafe está activo: el FC perdió el control por radio."),
        "RXLOSS" => (
            Pass,
            "No llega señal del receptor. Es normal sin emisora encendida y enlazada.",
        ),
        "NOT_DISARMED" => (Pass, "El receptor volvió con el interruptor de armado arriba: bájalo."),
        "BOXFAILSAFE" => (Warn, "Un interruptor tiene puesto el modo failsafe."),
        "RUNAWAY" => (
            Warn,
            "Saltó la protección contra despegue descontrolado. Desconecta y vuelve a conectar.",
        ),
        "CRASH" => (Warn, "El FC detectó un choque. Desconecta y vuelve a conectar."),
        "THROTTLE" if r.has_flag("RXLOSS") => (Pass, "Gas por encima del mínimo. Sin emisora no importa."),
        "THROTTLE" => (Warn, "El gas no está abajo del todo: bájalo en la emisora."),
        "ANGLE" => (Pass, "Demasiado inclinado para armar. Este dron permite cualquier ángulo."),
        "BOOTGRACE" if age < 10.0 => (Pass, "Recién encendido: espera unos segundos."),
        "BOOTGRACE" => (Warn, "Sigue en la espera de arranque más de lo normal."),
        "NOPREARM" => (Pass, "Falta el interruptor de prearmado (este dron no lo usa)."),
        "LOAD" => (Fail, "La CPU va demasiado cargada para volar."),
        "CALIB" if age < 10.0 => (Pass, "Calibrando el giroscopio: no lo muevas."),
        "CALIB" => (Fail, "No termina de calibrar: déjalo quieto sobre la mesa."),
        "CLI" => (
            Warn,
            "Hay un CLI abierto (lo dejó el Configurator u otro programa). Desenchufa el USB y vuelve a enchufarlo.",
        ),
        "CMS" => (Warn, "El menú del OSD está abierto."),
        "BST" | "GPS" | "RESC" => (Pass, "No aplica a este dron."),
        "MSP" => (
            Pass,
            "Otro programa pidió por MSP que no se arme. Cometa no lo hace: solo lee.",
        ),
        "PARALYZE" => (Warn, "El modo parálisis está puesto: hay que reiniciar."),
        "DSHOT_TELEM" if !battery => (
            Pass,
            "Normal con solo USB: sin batería los ESC no contestan.",
        ),
        "DSHOT_TELEM" if age < 5.0 => (Pass, "Esperando a los ESC tras conectar la batería."),
        "DSHOT_TELEM" if age < 15.0 => (Warn, "Los ESC no contestan con la batería puesta."),
        "DSHOT_TELEM" => (Fail, "Los ESC siguen sin contestar con la batería puesta."),
        "REBOOT_REQD" => (Warn, "Hay un cambio que exige reiniciar el FC."),
        "DSHOT_BBANG" => (Fail, "Falla la señal DShot hacia los motores."),
        "NO_ACC_CAL" => (Fail, "El acelerómetro no está calibrado."),
        "MOTOR_PROTO" => (Fail, "El protocolo de los motores está desactivado."),
        "ARMSWITCH" => (Pass, "El interruptor de armado está arriba mientras hay otras banderas."),
        "CRASHFLIP" | "ALTHOLD" | "POSHOLD" | "AUTOPILOT" => {
            (Warn, "Un interruptor de modo impide armar.")
        }
        _ => (Warn, "Bandera desconocida para esta versión de Betaflight."),
    }
}

fn v3(v: (u8, u8, u8)) -> String {
    proto::version_text(v)
}

fn worst(it: impl IntoIterator<Item = Estado>) -> Estado {
    it.into_iter().max().unwrap_or(Estado::Na)
}

/// Estado global (semáforo): la peor comprobación aplicable.
pub fn overall(checks: &[Check]) -> Estado {
    worst(checks.iter().map(|c| c.estado))
}

/// Todas las comprobaciones, en orden.
pub fn run(r: &Reading, p: &Profile) -> Vec<Check> {
    vec![
        b01(r),
        b02(r, p),
        b03(r),
        b04(r, p),
        b05(r),
        b06(r),
        b07(r),
        b08(r),
        b09(r),
        b10(r),
        b11(r),
        b12(r),
        b15(r),
        b16(r),
        b17(r),
        b18(r),
        b19(r),
        b20(r, p),
        b21(r, p),
        b22(r, p),
    ]
}

fn b01(r: &Reading) -> Check {
    let (id, t) = ("B01", "Enlace MSP");
    let (Some(variant), Some(api)) = (&r.variant, r.api) else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let valor = format!("{variant} · API {}.{}", api.0, api.1);
    if variant != "BTFL" {
        return check(
            id,
            t,
            Estado::Fail,
            valor,
            "No es Betaflight: el banco solo entiende Betaflight.",
            "",
        );
    }
    if !((1, 46)..=(1, 49)).contains(&api) {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Versión de la API que Cometa no conoce: algún dato puede leerse mal.",
            "Compáralo con el Configurator de Betaflight.",
        );
    }
    check(id, t, Estado::Pass, valor, "La FC contesta por MSP.", "")
}

fn b02(r: &Reading, p: &Profile) -> Check {
    let (id, t) = ("B02", "Firmware");
    let Some(v) = r.version else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    if v == p.firmware {
        return check(
            id,
            t,
            Estado::Pass,
            v3(v),
            "Es el firmware de la copia de seguridad.",
            "",
        );
    }
    check(
        id,
        t,
        Estado::Warn,
        v3(v),
        "Firmware distinto del de la copia de seguridad (4.5.3).",
        "Revisa la configuración en el Configurator antes de volar.",
    )
}

fn b03(r: &Reading) -> Check {
    let (id, t) = ("B03", "Versión más reciente");
    let Some(v) = r.version else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let newer = if v.0 == 4 { LATEST_45 } else { LATEST };
    if v < newer {
        return check(
            id,
            t,
            Estado::Warn,
            format!("{} → {}", v3(v), v3(newer)),
            "Hay una versión más nueva de la misma rama.",
            "Actualizar es opcional y se hace en el Configurator: Cometa no flashea nada.",
        );
    }
    check(
        id,
        t,
        Estado::Pass,
        v3(v),
        "Al día según la tabla de Cometa (13-dic-2026).",
        "",
    )
}

fn b04(r: &Reading, p: &Profile) -> Check {
    let (id, t) = ("B04", "Placa");
    let Some(b) = &r.board else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let mut valor = format!("{} · {}", b.board_name, b.board_id);
    if let Some(h) = &r.uid_hash {
        valor.push_str(&format!(" · UID #{h}"));
    }
    if b.board_id == p.board_id && (b.board_name.is_empty() || b.board_name == p.board_name) {
        return check(id, t, Estado::Pass, valor, "Placa del perfil.", "");
    }
    check(
        id,
        t,
        Estado::Fail,
        valor,
        "Placa distinta de la del perfil.",
        "Comprueba que has enchufado el dron correcto.",
    )
}

fn b05(r: &Reading) -> Check {
    let (id, t) = ("B05", "Sensores");
    let Some(s) = &r.status else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let names: Vec<&str> = [
        (sensor::GYRO, "GYRO"),
        (sensor::ACC, "ACC"),
        (sensor::BARO, "BARO"),
        (sensor::MAG, "MAG"),
        (sensor::GPS, "GPS"),
        (sensor::RANGEFINDER, "RANGEFINDER"),
    ]
    .iter()
    .filter(|(b, _)| s.sensors & b != 0)
    .map(|(_, n)| *n)
    .collect();
    let valor = names.join(" ");
    let core = sensor::ACC | sensor::GYRO;
    if s.sensors & core != core || r.has_flag("NOGYRO") {
        return check(
            id,
            t,
            Estado::Fail,
            valor,
            "Falta el giroscopio o el acelerómetro.",
            "No vueles: revisa la placa en el Configurator.",
        );
    }
    if s.sensors & (sensor::BARO | sensor::MAG | sensor::GPS) != 0 {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Hay sensores que este dron no lleva (barómetro, brújula o GPS).",
            "",
        );
    }
    check(
        id,
        t,
        Estado::Pass,
        valor,
        "Giroscopio y acelerómetro presentes.",
        "",
    )
}

fn b06(r: &Reading) -> Check {
    let (id, t) = ("B06", "Ciclo y carga");
    let Some(s) = &r.status else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let valor = format!(
        "{} µs · CPU {} % · I2C {}",
        s.cycle_us, s.load_pct, s.i2c_errors
    );
    // † Umbrales del anexo, a validar con el dron enchufado.
    if s.load_pct > 90 || r.has_flag("LOAD") {
        return check(
            id,
            t,
            Estado::Fail,
            valor,
            "CPU sobrecargada.",
            "Revisa la frecuencia del PID en el Configurator.",
        );
    }
    if !(280..=340).contains(&s.cycle_us) || s.i2c_errors > 0 || s.load_pct >= 70 {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Ciclo, carga o errores de I2C fuera de lo habitual.",
            "",
        );
    }
    check(
        id,
        t,
        Estado::Pass,
        valor,
        "Bucle de control y carga normales.",
        "",
    )
}

fn b07(r: &Reading) -> Check {
    let (id, t) = ("B07", "Temperatura");
    let Some(c) = r
        .status
        .as_ref()
        .and_then(|s| s.cpu_temp_c)
        .filter(|&c| c > 0)
    else {
        return check(
            id,
            t,
            Estado::Na,
            "—",
            "Este firmware no da la temperatura.",
            "",
        );
    };
    let valor = format!("{c} °C");
    match c {
        0..70 => check(
            id,
            t,
            Estado::Pass,
            valor,
            "Temperatura del procesador normal.",
            "",
        ),
        70..=85 => check(
            id,
            t,
            Estado::Warn,
            valor,
            "Procesador caliente.",
            "Dale aire o desconéctalo un rato.",
        ),
        _ => check(
            id,
            t,
            Estado::Fail,
            valor,
            "Procesador demasiado caliente.",
            "Desconecta y deja que se enfríe.",
        ),
    }
}

fn b08(r: &Reading) -> Check {
    let (id, t) = ("B08", "Banderas de armado");
    let Some(s) = &r.status else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let flags = r.flags();
    let valor = if flags.is_empty() {
        "—".to_string()
    } else {
        flags.join(" ")
    };
    if s.armed() {
        return check(
            id,
            t,
            Estado::Fail,
            format!("ARMED {valor}"),
            "¡El dron está ARMADO!",
            "Quita la batería ya, sin acercar las manos a las hélices.",
        );
    }
    match worst(flags.iter().map(|f| flag_verdict(f, r).0)) {
        Estado::Fail => check(
            id,
            t,
            Estado::Fail,
            valor,
            "Hay banderas que impiden volar: mira la explicación de cada una.",
            "",
        ),
        Estado::Warn => check(
            id,
            t,
            Estado::Warn,
            valor,
            "Hay banderas que conviene revisar: mira la explicación de cada una.",
            "",
        ),
        _ => check(
            id,
            t,
            Estado::Pass,
            valor,
            "Solo las banderas normales en la mesa.",
            "",
        ),
    }
}

fn b09(r: &Reading) -> Check {
    let (id, t) = ("B09", "Acelerómetro calibrado");
    if r.status.is_none() {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    }
    let problem = r
        .board
        .as_ref()
        .and_then(|b| b.config_problems)
        .is_some_and(|p| p & 1 != 0);
    if r.has_flag("NO_ACC_CAL") || problem {
        return check(
            id,
            t,
            Estado::Fail,
            "NO_ACC_CAL",
            "El acelerómetro no está calibrado.",
            "Calíbralo en el Configurator de Betaflight, sobre una superficie plana. Cometa no escribe en la FC.",
        );
    }
    check(id, t, Estado::Pass, "OK", "Calibrado.", "")
}

/// (media, máximo) de una serie.
fn mean_max(v: impl Iterator<Item = f32> + Clone) -> (f32, f32) {
    let n = v.clone().count().max(1) as f32;
    (v.clone().sum::<f32>() / n, v.fold(0.0, f32::max))
}

fn b10(r: &Reading) -> Check {
    let (id, t) = ("B10", "Acelerómetro (1 G)");
    if r.imu_window.len() < IMU_MIN_SAMPLES {
        return check(id, t, Estado::Na, "—", WAIT_IMU, "");
    }
    let g = |i: &RawImu| {
        let [x, y, z] = i.acc_g();
        (x * x + y * y + z * z).sqrt()
    };
    let (mean, _) = mean_max(r.imu_window.iter().map(g));
    let valor = format!("{mean:.3} G");
    let off = (mean - 1.0).abs();
    if off <= 0.03 {
        check(id, t, Estado::Pass, valor, "Mide 1 G en reposo.", "")
    } else if off <= 0.05 {
        check(
            id,
            t,
            Estado::Warn,
            valor,
            "Casi 1 G: ¿se está moviendo?",
            "Déjalo quieto sobre la mesa.",
        )
    } else {
        check(
            id,
            t,
            Estado::Fail,
            valor,
            "No mide 1 G en reposo.",
            "Déjalo quieto sobre la mesa; si sigue igual, revisa el sensor.",
        )
    }
}

fn b11(r: &Reading) -> Check {
    let (id, t) = ("B11", "Giroscopio en reposo");
    if r.imu_window.len() < IMU_MIN_SAMPLES {
        return check(id, t, Estado::Na, "—", WAIT_IMU, "");
    }
    // °/s = LSB / 16,384 (no LSB a pelo: un whoop quieto daría falsos avisos).
    let (mean, max) = mean_max(r.imu_window.iter().flat_map(|i| i.gyro_dps()).map(f32::abs));
    let valor = format!("{mean:.2} / {max:.2} °/s");
    if max >= 10.0 || r.flag_age("CALIB") >= 10.0 {
        check(
            id,
            t,
            Estado::Fail,
            valor,
            "Ruido o deriva del giroscopio demasiado altos.",
            "Déjalo quieto; si sigue igual, no vueles.",
        )
    } else if mean > 1.0 || max > 2.0 {
        check(
            id,
            t,
            Estado::Warn,
            valor,
            "Algo de movimiento: ¿se está moviendo?",
            "Déjalo quieto sobre la mesa.",
        )
    } else {
        check(
            id,
            t,
            Estado::Pass,
            valor,
            "Quieto: el giroscopio no deriva.",
            "",
        )
    }
}

fn b12(r: &Reading) -> Check {
    let (id, t) = ("B12", "Nivel");
    let Some(a) = r.attitude else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let valor = format!("roll {:.1}° · pitch {:.1}°", a.roll_deg, a.pitch_deg);
    let tilt = a.roll_deg.abs().max(a.pitch_deg.abs());
    if tilt < 3.0 {
        check(id, t, Estado::Pass, valor, "Plano en reposo.", "")
    } else if tilt <= 8.0 || r.has_flag("NO_ACC_CAL") {
        check(
            id,
            t,
            Estado::Warn,
            valor,
            "Algo inclinado.",
            "Ponlo sobre una superficie plana.",
        )
    } else {
        check(
            id,
            t,
            Estado::Fail,
            valor,
            "Muy inclinado con el acelerómetro calibrado.",
            "Si la mesa está plana, recalibra en el Configurator.",
        )
    }
}

fn b15(r: &Reading) -> Check {
    let (id, t) = ("B15", "Enlace de radio");
    if r.status.is_none() {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    }
    let rssi = r.analog.map_or(0, |a| a.rssi);
    let valor = format!("RSSI {rssi}");
    if r.has_flag("RXLOSS") {
        return check(id, t, Estado::Na, valor, "Sin emisora: no aplicable.", "");
    }
    if rssi == 0 {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Llegan canales pero el RSSI es 0.",
            "",
        );
    }
    check(id, t, Estado::Pass, valor, "Llega señal del receptor.", "")
}

fn b16(r: &Reading) -> Check {
    let (id, t) = ("B16", "Batería");
    let Some(b) = r.battery else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    if b.cells == 0 {
        return check(
            id,
            t,
            Estado::Na,
            format!("{:.2} V", b.vbat_v),
            "Sin batería: solo USB.",
            "",
        );
    }
    let cell = b.vbat_v / b.cells as f32;
    let valor = format!("{}S · {cell:.2} V/celda", b.cells);
    if !(3.3..=4.40).contains(&cell) {
        return check(
            id,
            t,
            Estado::Fail,
            valor,
            "Tensión fuera de lo seguro para una LiPo.",
            "No vueles con esta batería.",
        );
    }
    if b.cells != METEOR75_PRO.cells {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Número de celdas distinto de 1: este dron es 1S.",
            "",
        );
    }
    if cell < 3.7 {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Batería baja.",
            "Cárgala antes de volar.",
        );
    }
    check(id, t, Estado::Pass, valor, "1S cargada.", "")
}

fn b17(r: &Reading) -> Check {
    let (id, t) = ("B17", "Corriente en reposo");
    if !r.battery_present() {
        return check(id, t, Estado::Na, "—", "Sin batería: solo USB.", "");
    }
    let amps = r.analog.map_or(0.0, |a| a.amps);
    let valor = format!("{amps:.2} A");
    // † 0,3 A a validar con el dron enchufado.
    if amps.abs() < 0.3 {
        check(id, t, Estado::Pass, valor, "Consumo en reposo normal.", "")
    } else {
        check(
            id,
            t,
            Estado::Warn,
            valor,
            "Consumo alto en reposo.",
            "Revisa el ajuste ibata_offset en el Configurator.",
        )
    }
}

fn b18(r: &Reading) -> Check {
    let (id, t) = ("B18", "ESC y DShot");
    if r.status.is_none() {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    }
    if !r.battery_present() {
        return check(
            id,
            t,
            Estado::Na,
            "—",
            "Normal con solo USB: sin batería los ESC no contestan.",
            "",
        );
    }
    let ok = r.motors.as_ref().map_or(0, |m| {
        m.iter().filter(|m| m.invalid_centi_pct < 10_000).count()
    });
    let valor = format!("{ok}/4 ESC");
    let age = r.flag_age("DSHOT_TELEM");
    let (estado, text) = if age <= 0.0 {
        (Estado::Pass, "Los ESC contestan.")
    } else {
        flag_verdict("DSHOT_TELEM", r)
    };
    let accion = match estado {
        Estado::Pass => "",
        _ => "Quita la batería y revisa motores y DShot bidireccional en el Configurator.",
    };
    check(id, t, estado, valor, text, accion)
}

fn b19(r: &Reading) -> Check {
    let (id, t) = ("B19", "Caja negra (flash)");
    let Some(f) = r.flash else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    if !f.supported {
        return check(
            id,
            t,
            Estado::Na,
            "—",
            "Este FC no tiene flash para la caja negra.",
            "",
        );
    }
    let pct = f.used_pct().unwrap_or(0.0);
    let mb = |b: u32| b as f32 / 1_048_576.0;
    let valor = format!(
        "{:.1} / {:.1} MB · {pct:.1} %",
        mb(f.used_bytes),
        mb(f.total_bytes)
    );
    if !f.ready {
        return check(id, t, Estado::Fail, valor, "La flash no está lista.", "");
    }
    if pct >= 80.0 {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Flash casi llena.",
            "Descarga los registros con el Configurator y bórrala allí.",
        );
    }
    check(id, t, Estado::Pass, valor, "Flash lista y con espacio.", "")
}

/// «ARM AUX1 1700-2100» por cada rango.
pub fn mode_text(m: &ModeRange) -> String {
    format!(
        "{} AUX{} {}-{}",
        proto::box_name(m.permanent_id),
        m.aux + 1,
        m.start_us,
        m.end_us
    )
}

fn b20(r: &Reading, p: &Profile) -> Check {
    let (id, t) = ("B20", "Modos");
    let Some(modes) = &r.modes else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let valor = modes.iter().map(mode_text).collect::<Vec<_>>().join(" · ");
    if !modes.iter().any(|m| m.permanent_id == 0) {
        return check(
            id,
            t,
            Estado::Fail,
            valor,
            "No hay interruptor de armado.",
            "Revísalos en la pestaña Modos del Configurator.",
        );
    }
    let mut got = modes.clone();
    let mut want = p.modes.to_vec();
    got.sort_by_key(|m| (m.permanent_id, m.aux, m.start_us));
    want.sort_by_key(|m| (m.permanent_id, m.aux, m.start_us));
    if got != want {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Rangos distintos de los del perfil.",
            "Revísalos en la pestaña Modos del Configurator.",
        );
    }
    check(id, t, Estado::Pass, valor, "Igual que el perfil.", "")
}

fn b21(r: &Reading, p: &Profile) -> Check {
    let (id, t) = ("B21", "Receptor y puertos");
    let (Some(f), Some(rx), Some(serial)) = (r.features, r.rx, &r.serial) else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let ports = serial
        .iter()
        .filter(|s| s.functions != 0)
        .map(|s| {
            let what = match s.functions {
                serial_fn::MSP => "MSP".to_string(),
                serial_fn::RX_SERIAL => "RX".to_string(),
                other => format!("0x{other:X}"),
            };
            format!("{} {what}", proto::serial_port_name(s.identifier))
        })
        .collect::<Vec<_>>();
    let valor = format!(
        "{} · RX {} · {}",
        feature::names(f).join(" "),
        if rx.serialrx_provider == proto::SERIALRX_CRSF {
            "CRSF".to_string()
        } else {
            rx.serialrx_provider.to_string()
        },
        ports.join(" · ")
    );
    if f & feature::RX_MSP != 0 {
        return check(
            id,
            t,
            Estado::Fail,
            valor,
            "RX_MSP activo: el receptor ELRS no manda.",
            "Vuelve a poner RX_SERIAL en el Configurator.",
        );
    }
    let has = |id: u8, func: u32| {
        serial
            .iter()
            .any(|s| s.identifier == id && s.functions & func != 0)
    };
    let as_profile = f == p.features
        && rx.serialrx_provider == p.serialrx_provider
        && has(p.rx_port, serial_fn::RX_SERIAL)
        && has(proto::SERIAL_PORT_USB_VCP, serial_fn::MSP);
    if !as_profile {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Configuración distinta de la del perfil.",
            "Revisa Puertos y Configuración en el Configurator.",
        );
    }
    if f & feature::TELEMETRY == 0 {
        return check(
            id,
            t,
            Estado::Warn,
            valor,
            "Como el perfil, pero TELEMETRY está apagada: el dron no devolverá datos por radio.",
            "Para volar con Cometa por ELRS hará falta activarla en el Configurator.",
        );
    }
    check(
        id,
        t,
        Estado::Pass,
        valor,
        "Receptor CRSF en UART3 y USB por MSP, como el perfil.",
        "",
    )
}

fn b22(r: &Reading, p: &Profile) -> Check {
    let (id, t) = ("B22", "Failsafe");
    let Some(fs) = r.failsafe else {
        return check(id, t, Estado::Na, "—", NO_DATA, "");
    };
    let name = match fs.procedure {
        0 => "LAND",
        1 => "DROP",
        2 => "GPS RESCUE",
        _ => "?",
    };
    let valor = format!("{name} · {:.1} s", fs.delay_ds as f32 / 10.0);
    if fs.procedure == p.failsafe_procedure && fs.delay_ds == p.failsafe_delay_ds {
        return check(
            id,
            t,
            Estado::Pass,
            valor,
            "Igual que el perfil: si pierde la radio, para los motores.",
            "",
        );
    }
    check(
        id,
        t,
        Estado::Warn,
        valor,
        "Failsafe distinto del perfil.",
        "Revísalo en la pestaña Failsafe del Configurator.",
    )
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use crate::bench::mock::Scenario;

    /// Lectura completa del escenario, como la montaría el trabajador.
    pub fn reading(s: &Scenario) -> Reading {
        use crate::bench::link::FcLink;
        use crate::bench::mock::MockFc;
        let mut link = FcLink::new(Box::new(MockFc::new(s.clone())));
        let mut r = Reading::default();
        crate::bench::read_static(&mut link, &mut r).unwrap();
        for _ in 0..IMU_MIN_SAMPLES {
            crate::bench::read_live(&mut link, &mut r, 0, 0.0).unwrap();
        }
        crate::bench::read_live(&mut link, &mut r, 0, 0.0).unwrap();
        r
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::reading;
    use super::*;
    use crate::bench::mock::Scenario;

    fn by_id(checks: &[Check], id: &str) -> Check {
        checks.iter().find(|c| c.id == id).unwrap().clone()
    }

    #[test]
    fn usb_only_on_the_bench_is_all_green_or_not_applicable() {
        let r = reading(&Scenario::usb_only());
        let c = run(&r, &METEOR75_PRO);
        for (id, want) in [
            ("B01", Estado::Pass),
            ("B02", Estado::Pass),
            ("B03", Estado::Warn), // hay 4.5.5
            ("B04", Estado::Pass),
            ("B05", Estado::Pass),
            ("B06", Estado::Pass),
            ("B07", Estado::Pass),
            ("B08", Estado::Pass), // RXLOSS y DSHOT_TELEM son normales
            ("B09", Estado::Pass),
            ("B10", Estado::Pass),
            ("B11", Estado::Pass),
            ("B12", Estado::Pass),
            ("B15", Estado::Na), // sin emisora
            ("B16", Estado::Na), // sin batería
            ("B17", Estado::Na),
            ("B18", Estado::Na),
            ("B19", Estado::Pass),
            ("B20", Estado::Pass),
            ("B21", Estado::Warn), // TELEMETRY apagada, como en el backup
            ("B22", Estado::Pass),
        ] {
            assert_eq!(by_id(&c, id).estado, want, "{id}: {:?}", by_id(&c, id));
        }
        assert_eq!(by_id(&c, "B08").valor, "RXLOSS DSHOT_TELEM");
        assert_eq!(by_id(&c, "B16").valor, "0.69 V");
        assert_eq!(overall(&c), Estado::Warn);
    }

    #[test]
    fn with_battery_the_escs_answer() {
        let mut r = reading(&Scenario::with_battery());
        let c = run(&r, &METEOR75_PRO);
        assert_eq!(by_id(&c, "B16").estado, Estado::Pass);
        assert_eq!(by_id(&c, "B16").valor, "1S · 4.15 V/celda");
        assert_eq!(by_id(&c, "B17").estado, Estado::Pass);
        assert_eq!(by_id(&c, "B18").estado, Estado::Pass);
        assert_eq!(by_id(&c, "B18").valor, "4/4 ESC");
        // Batería puesta y DSHOT_TELEM que no se va: aviso a los 5 s, fallo a los 15 s.
        r.status.as_mut().unwrap().arming_flags |= 1 << 20;
        r.age_flags(6.0);
        assert_eq!(b18(&r).estado, Estado::Warn);
        assert_eq!(flag_verdict("DSHOT_TELEM", &r).0, Estado::Warn);
        r.age_flags(10.0);
        assert_eq!(b18(&r).estado, Estado::Fail);
        assert_eq!(b08(&r).estado, Estado::Fail);
    }

    #[test]
    fn a_cli_left_open_is_a_warning() {
        let r = reading(&Scenario::cli_open());
        assert_eq!(r.flags(), ["RXLOSS", "CLI", "DSHOT_TELEM"]);
        assert_eq!(flag_verdict("CLI", &r).0, Estado::Warn);
        assert_eq!(b08(&r).estado, Estado::Warn);
    }

    #[test]
    fn armed_is_a_failure() {
        let r = reading(&Scenario::armed());
        let c = b08(&r);
        assert_eq!(c.estado, Estado::Fail);
        assert!(c.valor.starts_with("ARMED"));
    }

    #[test]
    fn unknown_api_1_49_reads_the_new_flags() {
        let r = reading(&Scenario::api_149());
        assert_eq!(r.flags(), ["RXLOSS", "DSHOT_TELEM", "ARMSWITCH"]);
        let c = run(&r, &METEOR75_PRO);
        assert_eq!(by_id(&c, "B01").estado, Estado::Pass);
        assert_eq!(by_id(&c, "B02").estado, Estado::Warn);
        assert_eq!(by_id(&c, "B02").valor, "2026.12.2");
        assert_eq!(by_id(&c, "B03").estado, Estado::Pass);
        assert_eq!(by_id(&c, "B07").valor, "48 °C");
        let mut r = r;
        r.api = Some((1, 50));
        assert_eq!(b01(&r).estado, Estado::Warn);
    }

    #[test]
    fn imu_thresholds_are_in_lsb() {
        let mut r = Reading::default();
        // 0,5 °/s de ruido = 8 LSB: con umbrales en LSB habría salido WARN.
        for i in 0..IMU_MIN_SAMPLES {
            let n = if i % 2 == 0 { 8 } else { -8 };
            r.push_imu(RawImu {
                acc: [0, 0, 2048],
                gyro: [n, -n, n],
                mag: [0; 3],
            });
        }
        assert_eq!(b10(&r).estado, Estado::Pass);
        assert_eq!(b11(&r).estado, Estado::Pass);
        // 12 °/s (≈197 LSB): se está moviendo de verdad.
        r.push_imu(RawImu {
            acc: [0, 0, 2048],
            gyro: [197, 0, 0],
            mag: [0; 3],
        });
        assert_eq!(b11(&r).estado, Estado::Fail);
        // 0,9 G: fuera de tolerancia.
        let mut r = Reading::default();
        for _ in 0..IMU_MIN_SAMPLES {
            r.push_imu(RawImu {
                acc: [0, 0, 1843],
                gyro: [0; 3],
                mag: [0; 3],
            });
        }
        assert_eq!(b10(&r).estado, Estado::Fail);
        assert_eq!(b10(&Reading::default()).estado, Estado::Na);
    }

    #[test]
    fn level_battery_and_config_rules() {
        let mut r = reading(&Scenario::usb_only());
        r.attitude = Some(Attitude {
            roll_deg: 5.0,
            pitch_deg: 0.0,
            yaw_deg: 0.0,
        });
        assert_eq!(b12(&r).estado, Estado::Warn);
        r.attitude.as_mut().unwrap().roll_deg = 12.0;
        assert_eq!(b12(&r).estado, Estado::Fail);

        let mut b = r.battery.unwrap();
        b.cells = 1;
        b.vbat_v = 3.5;
        r.battery = Some(b);
        assert_eq!(b16(&r).estado, Estado::Warn);
        r.battery.as_mut().unwrap().vbat_v = 4.5;
        assert_eq!(b16(&r).estado, Estado::Fail);

        r.features = Some(r.features.unwrap() | feature::RX_MSP);
        assert_eq!(b21(&r, &METEOR75_PRO).estado, Estado::Fail);
        r.features = Some(METEOR75_PRO.features | feature::TELEMETRY);
        assert_eq!(
            b21(&r, &METEOR75_PRO).estado,
            Estado::Warn,
            "features distintas del perfil"
        );

        r.modes.as_mut().unwrap().retain(|m| m.permanent_id != 0);
        assert_eq!(b20(&r, &METEOR75_PRO).estado, Estado::Fail);
        r.modes = Some(vec![mode(0, 0, 1800, 2100)]);
        assert_eq!(b20(&r, &METEOR75_PRO).estado, Estado::Warn);

        r.failsafe.as_mut().unwrap().delay_ds = 20;
        assert_eq!(b22(&r, &METEOR75_PRO).estado, Estado::Warn);

        r.flash.as_mut().unwrap().used_bytes = 15_000_000;
        assert_eq!(b19(&r).estado, Estado::Warn);
        r.flash.as_mut().unwrap().ready = false;
        assert_eq!(b19(&r).estado, Estado::Fail);
    }

    #[test]
    fn every_flag_has_a_verdict_and_calib_must_end() {
        let mut r = reading(&Scenario::usb_only());
        for name in proto::arming_flag_names(30, (1, 49)) {
            assert!(!flag_verdict(&name, &r).1.is_empty(), "{name}");
        }
        r.status.as_mut().unwrap().arming_flags |= 1 << 12; // CALIB
        r.age_flags(1.0);
        assert_eq!(flag_verdict("CALIB", &r).0, Estado::Pass);
        r.age_flags(10.0);
        assert_eq!(flag_verdict("CALIB", &r).0, Estado::Fail);
        assert_eq!(b11(&r).estado, Estado::Fail);
    }
}
