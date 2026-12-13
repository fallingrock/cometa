//! Demo flight simulator: the demo drone flies with the pilot's own sticks.
//!
//! GPS-mode physics with inertia, wind and battery drain, the safety rules of the Neo
//! engine (battery landing, geofence, RTH, 120 m ceiling) and an FPV camera over IGN's
//! aerial photo (`demo_ortho`), painted on its own thread into the same `frame_slot` a
//! real decoder fills. Away from the photo it draws fields, a road and trees.
//! `step` takes the elapsed time, so tests fly it with fixed steps.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::demo_ortho::{Photo, Placed};
use crate::flight::{GimbalPos, CH_CENTER, CH_MAX, NEUTRAL_STICKS};
use crate::session::Snapshot;
use crate::video::{RgbFrame, VideoWorker};

pub(crate) const M_PER_DEG: f64 = 111_320.0;
/// Horizontal speed at full stick with gain 1.0 (sport); the normal gain scales it down.
const MAX_SPEED: f64 = 14.0;
const MAX_CLIMB: f64 = 3.0;
const MAX_SINK: f64 = 3.0;
const MAX_YAW: f64 = 130.0;
const LAG_S: f64 = 0.6;
const MAX_ACCEL: f64 = 6.0;
const TAKEOFF_ALT: f64 = 1.2;
const RTH_ALT: f64 = 30.0;
const RTH_SPEED: f64 = 6.0;
const CEILING: f64 = 120.0;
/// Hover endurance from 100 % to 0 %.
const ENDURANCE_S: f64 = 18.0 * 60.0;
/// Quadratic drag: about 25° of lean holds 14 m/s of airspeed.
const DRAG: f64 = 0.023;
const G: f64 = 9.81;
/// Mean wind from the WSW (blowing towards the ENE) at ~3 m/s.
const WIND: [f64; 2] = [2.82, 1.03];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Landed,
    TakingOff,
    Flying,
    Landing,
    ForceLanding,
    GoingHome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    Pilot,
    Battery,
    Geofence,
    /// The end of a return to home: it holds over the pad while it comes down.
    Home,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Takeoff,
    Land,
    ForceLand,
    GoHome,
}

/// Pilot input, normalised from the DJI channels the link would send.
#[derive(Clone, Copy, Debug)]
pub struct SimInput {
    pub roll: f64,
    pub pitch: f64,
    pub throttle: f64,
    pub yaw: f64,
    /// Gimbal speed, -1 (down) .. 1 (up).
    pub gimbal: f64,
    pub channels: [u16; 4],
}

impl SimInput {
    /// `channels` in DJI order [roll, pitch, throttle, yaw], as `flight::pilot_channels` gives.
    pub fn from_channels(channels: [u16; 4], gimbal: f64) -> Self {
        let n = |c: u16| {
            ((f64::from(c) - f64::from(CH_CENTER)) / f64::from(CH_MAX - CH_CENTER)).clamp(-1.0, 1.0)
        };
        Self {
            roll: n(channels[0]),
            pitch: n(channels[1]),
            throttle: n(channels[2]),
            yaw: n(channels[3]),
            gimbal: gimbal.clamp(-1.0, 1.0),
            channels,
        }
    }

    pub fn neutral() -> Self {
        Self::from_channels(NEUTRAL_STICKS, 0.0)
    }

    fn moving(&self) -> bool {
        [self.roll, self.pitch, self.throttle, self.yaw, self.gimbal]
            .iter()
            .any(|v| v.abs() > 0.05)
    }
}

/// The pilot's settings that shape the flight (same clamps as the engine).
#[derive(Clone, Copy, Debug)]
pub struct SimConfig {
    pub gain: f64,
    pub batt_land_soc: u8,
    pub geofence_alt_m: f64,
    pub geofence_dist_m: f64,
    pub geofence_land: bool,
}

/// Something the pilot should hear about (the app shows it as a toast).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub text: &'static str,
    pub warn: bool,
}

impl Note {
    fn info(text: &'static str) -> Self {
        Self { text, warn: false }
    }
    fn warn(text: &'static str) -> Self {
        Self { text, warn: true }
    }
}

/// Where the camera is: metres from home (east, north, up) and attitude in degrees.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub e: f64,
    pub n: f64,
    pub up: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub gimbal: f64,
    pub time: f64,
    /// 0 frozen, 1 flying: propwash wobble of the picture.
    pub shake: f64,
    /// Home (lat, lon): where the camera finds the aerial photo.
    pub home: [f64; 2],
}

pub struct Sim {
    base: Snapshot,
    home: [f64; 2],
    /// East, north, up (m) from home.
    pos: [f64; 3],
    vel: [f64; 3],
    yaw: f64,
    yaw_rate: f64,
    pitch: f64,
    roll: f64,
    gimbal: f64,
    gimbal_target: f64,
    soc: f64,
    phase: Phase,
    reason: Reason,
    /// Throttle up cancels a landing only after it was released once: holding it up
    /// when the landing starts must not cancel it on the spot.
    cancel_armed: bool,
    /// Home point and satellites: without them there is no RTH, geofence or position hold.
    gps: bool,
    pub sport: bool,
    engaged: bool,
    time: f64,
    flight_s: f64,
    session_s: f64,
    ground_s: f64,
    rth_alt: f64,
    gohome_state: u8,
    batt_cancel_soc: Option<f64>,
    geo_cancelled: bool,
    geo_warned: Option<f64>,
    ceiling_warned: bool,
    flew: bool,
    channels: [u16; 4],
}

impl Sim {
    /// Starts exactly where `start` is (the demo snapshot) and stays frozen until the
    /// pilot moves a stick or gives a command, so captures of the demo do not change.
    pub fn new(start: &Snapshot) -> Self {
        let osd = start.osd.as_ref();
        let here = osd.map_or(crate::demo::START, |o| [o.lat, o.lon]);
        let home = start
            .home
            .filter(|h| h.homepoint_set)
            .map_or(here, |h| [h.lat, h.lon]);
        let cos = home[0].to_radians().cos().max(0.01);
        let flying = osd.is_some_and(|o| o.motors_running());
        let gps = start.home.is_some_and(|h| h.homepoint_set);
        let gimbal = start.gimbal.map_or(-15.0, |g| g.pitch);
        Self {
            base: start.clone(),
            home,
            pos: [
                (here[1] - home[1]) * M_PER_DEG * cos,
                (here[0] - home[0]) * M_PER_DEG,
                osd.map_or(0.0, |o| o.height_m.max(0.0)),
            ],
            vel: osd.map_or([0.0; 3], |o| [o.vgy, o.vgx, -o.vgz]),
            yaw: osd.map_or(0.0, |o| o.yaw.rem_euclid(360.0)),
            yaw_rate: 0.0,
            pitch: osd.map_or(0.0, |o| o.pitch),
            roll: osd.map_or(0.0, |o| o.roll),
            gimbal,
            gimbal_target: gimbal,
            soc: start.batt.map_or(100.0, |b| f64::from(b.soc)),
            phase: if flying { Phase::Flying } else { Phase::Landed },
            reason: Reason::Pilot,
            cancel_armed: false,
            gps,
            sport: start.sport_mode,
            engaged: false,
            time: 0.0,
            flight_s: if flying {
                start.flight_time_s.unwrap_or(0.0)
            } else {
                0.0
            },
            session_s: start.session_age_s.unwrap_or(0.0),
            ground_s: 0.0,
            rth_alt: RTH_ALT,
            gohome_state: 0,
            batt_cancel_soc: None,
            geo_cancelled: false,
            geo_warned: None,
            ceiling_warned: false,
            flew: flying,
            channels: start.last_sticks,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn engaged(&self) -> bool {
        self.engaged
    }

    pub fn airborne(&self) -> bool {
        self.phase != Phase::Landed
    }

    /// The buttons of the flight rail. A refused command says why.
    pub fn command(&mut self, cmd: Command, cfg: &SimConfig) -> Option<Note> {
        match cmd {
            Command::Takeoff if self.phase == Phase::Landed => {
                if self.soc <= f64::from(cfg.batt_land_soc) {
                    return Some(Note::warn("Batería baja: despegue bloqueado"));
                }
                self.phase = Phase::TakingOff;
                self.flight_s = 0.0;
                self.flew = true;
                self.batt_cancel_soc = None;
                self.geo_cancelled = false;
            }
            Command::Land
                if matches!(
                    self.phase,
                    Phase::TakingOff | Phase::Flying | Phase::GoingHome
                ) =>
            {
                self.start_landing(Reason::Pilot);
            }
            Command::ForceLand if self.airborne() => self.phase = Phase::ForceLanding,
            Command::GoHome if !self.gps && self.airborne() => {
                return Some(Note::warn(
                    "RTH no disponible: el dron no tiene home point (necesita GPS)",
                ));
            }
            Command::GoHome if matches!(self.phase, Phase::Flying | Phase::Landing) => {
                // Close to home it comes back at the height it has; farther, at 30 m, but
                // never above the geofence height (as DJI caps it at the altitude limit).
                let far = self.pos[0].hypot(self.pos[1]) > 15.0;
                let fence = cfg.geofence_alt_m.clamp(10.0, 120.0);
                self.rth_alt = if far {
                    self.pos[2].max(RTH_ALT.min(fence))
                } else {
                    self.pos[2]
                };
                // Asking for home during a battery landing counts as cancelling it once.
                if self.phase == Phase::Landing && self.reason == Reason::Battery {
                    self.batt_cancel_soc = Some(self.soc);
                }
                self.phase = Phase::GoingHome;
            }
            Command::Takeoff => return Some(Note::info("El dron ya está en el aire")),
            _ if self.phase == Phase::Landed => {
                return Some(Note::info("El dron está en tierra"));
            }
            _ => return None,
        }
        // Solo un comando que actuó suelta el simulador: un rechazo no debe
        // arrastrar la velocidad de partida.
        self.engaged = true;
        None
    }

    pub fn set_sport(&mut self, on: bool) {
        self.sport = on;
        self.engaged = true;
    }

    /// A gimbal preset: it turns there at its own speed (only in the air).
    pub fn aim_gimbal(&mut self, pitch: f64) {
        self.gimbal_target = pitch.clamp(-90.0, 10.0);
        self.engaged = true;
    }

    /// Advances `dt` seconds (capped at 0.1 s: a stalled window must not teleport it).
    pub fn step(&mut self, dt: f64, input: &SimInput, cfg: &SimConfig) -> Vec<Note> {
        let mut notes = Vec::new();
        if !self.engaged {
            if !input.moving() {
                return notes;
            }
            self.engaged = true;
        }
        self.channels = input.channels;
        let mut left = dt.clamp(0.0, 0.1);
        while left > 1e-9 {
            let h = left.min(0.02);
            self.substep(h, input, cfg, &mut notes);
            left -= h;
        }
        notes
    }

    fn substep(&mut self, h: f64, i: &SimInput, cfg: &SimConfig, notes: &mut Vec<Note>) {
        self.time += h;
        self.session_s += h;
        if self.phase == Phase::Landed {
            self.vel = [0.0; 3];
            self.yaw_rate = 0.0;
            self.pitch = 0.0;
            self.roll = 0.0;
            self.pos[2] = 0.0;
            return;
        }
        self.flight_s += h;
        self.tick_gimbal(h, i);
        self.safety(cfg, i, notes);
        let thr = self.throttle_stick(cfg, i);
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let stick = |scale: f64| {
            let fwd = i.pitch * MAX_SPEED * scale;
            let right = i.roll * MAX_SPEED * scale;
            [fwd * sy + right * cy, fwd * cy - right * sy]
        };
        let mut target = [0.0; 2];
        let mut climb = 0.0;
        let mut turn = 0.0;
        match self.phase {
            Phase::Landed => return,
            Phase::TakingOff => {
                // Slows down on the way up so it settles at the take-off height.
                let left = TAKEOFF_ALT - self.pos[2];
                climb = (left * 2.5 + 0.15).min(1.5);
                if left <= 0.03 {
                    self.phase = Phase::Flying;
                }
            }
            Phase::Flying => {
                target = stick(1.0);
                climb = i.throttle
                    * if i.throttle > 0.0 {
                        MAX_CLIMB
                    } else {
                        MAX_SINK
                    };
                turn = i.yaw * MAX_YAW;
                if self.pos[2] < 2.0 {
                    climb = climb.max(-0.8); // landing protection near the ground
                }
                // On the ground, throttle held down for a second stops the motors.
                if self.pos[2] <= 0.02 && thr < -0.6 {
                    self.ground_s += h;
                    if self.ground_s >= 1.0 {
                        self.touch_down(notes);
                        return;
                    }
                } else {
                    self.ground_s = 0.0;
                }
            }
            Phase::Landing => {
                target = stick(0.5);
                if self.reason == Reason::Home {
                    let pull = [-self.pos[0] * 0.5, -self.pos[1] * 0.5];
                    let k = (2.0 / pull[0].hypot(pull[1]).max(2.0)).min(1.0);
                    target = [target[0] + pull[0] * k, target[1] + pull[1] * k];
                }
                turn = i.yaw * MAX_YAW * 0.5;
                climb = if self.pos[2] > 3.0 { -2.0 } else { -0.8 };
            }
            Phase::ForceLanding => climb = if self.pos[2] > 3.0 { -2.5 } else { -1.0 },
            Phase::GoingHome => {
                let g = self.gain(cfg);
                if (i.pitch / g).abs() > 0.5 || (i.roll / g).abs() > 0.5 {
                    self.phase = Phase::Flying;
                    notes.push(Note::info("Vuelta a casa cancelada"));
                } else {
                    (target, climb, turn) = self.homing();
                    let at_home = self.pos[0].hypot(self.pos[1]) < 0.8;
                    if at_home && self.vel[0].hypot(self.vel[1]) < 0.6 {
                        self.start_landing(Reason::Home);
                        notes.push(Note::info("En casa: aterrizando"));
                    }
                }
            }
        }
        self.integrate(h, target, climb, turn, notes);
    }

    /// RTH: climb to the return height, turn to home, cruise and brake over it.
    fn homing(&mut self) -> ([f64; 2], f64, f64) {
        let [e, n, up] = self.pos;
        if up < self.rth_alt - 0.5 {
            self.gohome_state = 3; // ASCENDING
            return ([0.0; 2], MAX_CLIMB, 0.0);
        }
        let climb = (self.rth_alt - up).clamp(-1.0, 1.0);
        let dist = e.hypot(n);
        if dist < 0.8 {
            self.gohome_state = 5; // BRAKING
            return ([0.0; 2], climb, 0.0);
        }
        let bearing = (-e).atan2(-n).to_degrees().rem_euclid(360.0);
        let err = (bearing - self.yaw + 540.0).rem_euclid(360.0) - 180.0;
        let aligned = if err.abs() < 30.0 { 1.0 } else { 0.15 };
        let speed = RTH_SPEED.min(dist * 0.5) * aligned;
        self.gohome_state = if dist < 10.0 { 5 } else { 4 }; // BRAKING / CRUISE
        (
            [-e / dist * speed, -n / dist * speed],
            climb,
            (err * 3.0).clamp(-90.0, 90.0),
        )
    }

    /// Battery and geofence rules of the engine, plus cancelling a landing with throttle.
    fn safety(&mut self, cfg: &SimConfig, i: &SimInput, notes: &mut Vec<Note>) {
        if self.phase == Phase::Landing {
            let limit = match self.reason {
                Reason::Battery | Reason::Geofence => 0.25,
                Reason::Pilot | Reason::Home => 0.5,
            };
            if self.throttle_stick(cfg, i) <= limit {
                self.cancel_armed = true;
            } else if self.cancel_armed {
                if self.reason == Reason::Battery {
                    self.batt_cancel_soc = Some(self.soc);
                }
                self.phase = Phase::Flying;
                self.reason = Reason::Pilot;
                notes.push(Note::info("Aterrizaje cancelado"));
            }
        }
        // A cancelled battery landing comes back 4 % later, or at 6 %.
        if let Some(c) = self.batt_cancel_soc {
            if self.soc <= c - 4.0 || self.soc <= 6.0 {
                self.batt_cancel_soc = None;
            }
        }
        if self.soc <= 3.0 && self.phase != Phase::ForceLanding {
            self.phase = Phase::ForceLanding;
            notes.push(Note::warn("Batería agotada: aterrizaje forzoso"));
            return;
        }
        let cruising = matches!(self.phase, Phase::Flying | Phase::GoingHome);
        if cruising && self.batt_cancel_soc.is_none() && self.soc <= f64::from(cfg.batt_land_soc) {
            self.start_landing(Reason::Battery);
            notes.push(Note::warn("Aterrizaje automático por batería"));
            return;
        }
        if !self.gps {
            return; // no home point: no geofence (as in the engine)
        }
        let [e, n, up] = self.pos;
        let dist = e.hypot(n);
        let alt_max = cfg.geofence_alt_m.clamp(10.0, 120.0);
        let dist_max = cfg.geofence_dist_m.clamp(10.0, 200.0);
        // A return to home is already the way back: the fence only watches the pilot.
        if self.phase == Phase::Flying && (up > alt_max || dist > dist_max) {
            if self.geo_warned.is_none_or(|t| self.time - t >= 8.0) {
                self.geo_warned = Some(self.time);
                notes.push(Note::warn("Fuera de la geocerca · Vuelve hacia casa"));
            }
            let far = up > alt_max * 1.2 || dist > dist_max * 1.2;
            if cfg.geofence_land && far && !self.geo_cancelled {
                self.geo_cancelled = true;
                self.start_landing(Reason::Geofence);
                notes.push(Note::warn("Aterrizaje automático por geocerca"));
            }
        }
    }

    /// The gain `pilot_channels` applied to what the app sends. Thresholds belong on the
    /// stick the pilot holds: on the scaled channel a low gain could never reach them.
    fn gain(&self, cfg: &SimConfig) -> f64 {
        if self.sport {
            crate::session::SPORT_GAIN
        } else {
            cfg.gain.max(0.1)
        }
    }

    fn throttle_stick(&self, cfg: &SimConfig, i: &SimInput) -> f64 {
        (i.throttle / crate::flight::throttle_gain(self.gain(cfg))).clamp(-1.0, 1.0)
    }

    fn start_landing(&mut self, reason: Reason) {
        self.phase = Phase::Landing;
        self.reason = reason;
        self.cancel_armed = false;
    }

    fn tick_gimbal(&mut self, h: f64, i: &SimInput) {
        if i.gimbal.abs() > 0.05 {
            self.gimbal = (self.gimbal + i.gimbal * 60.0 * h).clamp(-90.0, 10.0);
            self.gimbal_target = self.gimbal;
        } else {
            let step = 45.0 * h;
            self.gimbal += (self.gimbal_target.clamp(-90.0, 10.0) - self.gimbal).clamp(-step, step);
        }
    }

    fn integrate(
        &mut self,
        h: f64,
        target: [f64; 2],
        climb: f64,
        turn: f64,
        notes: &mut Vec<Note>,
    ) {
        let wind = self.wind();
        // Without GPS (ATTI) the sticks set the speed through the air: the wind carries it.
        let target = if self.gps {
            target
        } else {
            [target[0] + wind[0], target[1] + wind[1]]
        };
        let mut acc = [
            (target[0] - self.vel[0]) / LAG_S,
            (target[1] - self.vel[1]) / LAG_S,
        ];
        let cap = if self.sport {
            MAX_ACCEL * 1.4
        } else {
            MAX_ACCEL
        };
        let a = acc[0].hypot(acc[1]);
        if a > cap {
            acc = [acc[0] * cap / a, acc[1] * cap / a];
        }
        // GPS hold is not perfect: gusts nudge the drone before the loop corrects it.
        let gust = [wind[0] - WIND[0], wind[1] - WIND[1]];
        self.vel[0] += (acc[0] + gust[0] * 0.4) * h;
        self.vel[1] += (acc[1] + gust[1] * 0.4) * h;
        self.vel[2] += ((climb - self.vel[2]) / 0.35).clamp(-5.0, 5.0) * h;
        self.yaw_rate += (turn - self.yaw_rate) * (h / 0.15).min(1.0);
        self.yaw = (self.yaw + self.yaw_rate * h).rem_euclid(360.0);
        for k in 0..3 {
            self.pos[k] += self.vel[k] * h;
        }
        if self.pos[2] >= CEILING {
            self.pos[2] = CEILING;
            self.vel[2] = self.vel[2].min(0.0);
            if !self.ceiling_warned {
                self.ceiling_warned = true;
                notes.push(Note::warn("Altura máxima 120 m"));
            }
        } else if self.pos[2] < CEILING - 5.0 {
            self.ceiling_warned = false;
        }
        if self.pos[2] <= 0.0 {
            self.pos[2] = 0.0;
            self.vel = [0.0, 0.0, self.vel[2].max(0.0)];
            if matches!(self.phase, Phase::Landing | Phase::ForceLanding) {
                self.touch_down(notes);
                return;
            }
        }
        // Lean: the thrust tilts towards the acceleration plus what holds it against drag.
        let air = [self.vel[0] - wind[0], self.vel[1] - wind[1]];
        let airspeed = air[0].hypot(air[1]);
        let need = [
            acc[0] + DRAG * airspeed * air[0],
            acc[1] + DRAG * airspeed * air[1],
        ];
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let fwd = need[0] * sy + need[1] * cy;
        let right = need[0] * cy - need[1] * sy;
        let k = (h / 0.12).min(1.0);
        let pitch = (-fwd / G).atan().to_degrees().clamp(-30.0, 30.0);
        let roll = (right / G).atan().to_degrees().clamp(-30.0, 30.0);
        self.pitch += (pitch - self.pitch) * k;
        self.roll += (roll - self.roll) * k;
        let speed = self.vel[0].hypot(self.vel[1]);
        let load = 1.0 + 0.03 * speed + 0.08 * self.vel[2].max(0.0) + 0.02 * wind[0].hypot(wind[1]);
        self.soc = (self.soc - h * load * 100.0 / ENDURANCE_S).max(0.0);
    }

    fn touch_down(&mut self, notes: &mut Vec<Note>) {
        self.phase = Phase::Landed;
        self.reason = Reason::Pilot;
        self.pos[2] = 0.0;
        self.vel = [0.0; 3];
        self.yaw_rate = 0.0;
        self.pitch = 0.0;
        self.roll = 0.0;
        self.ground_s = 0.0;
        notes.push(Note::info("Aterrizado · Motores parados"));
    }

    /// The mean wind plus slow gusts, along and across it.
    fn wind(&self) -> [f64; 2] {
        let t = self.time;
        let along = 1.2 * (0.37 * t).sin() + 0.6 * (1.13 * t + 1.0).sin();
        let across = 0.5 * (0.71 * t + 2.0).sin();
        let (de, dn) = (0.940, 0.342);
        [
            WIND[0] + along * de + across * dn,
            WIND[1] + along * dn - across * de,
        ]
    }

    /// Writes the simulated telemetry. Until the pilot engages, `s` stays as it was.
    pub fn write(&self, s: &mut Snapshot, cfg: &SimConfig) {
        if !self.engaged {
            return;
        }
        let Some(mut o) = self.base.osd.clone() else {
            return;
        };
        let cos = self.home[0].to_radians().cos().max(0.01);
        let [e, n, up] = self.pos;
        let airborne = self.airborne();
        let speed = self.vel[0].hypot(self.vel[1]);
        if self.gps {
            o.lat = self.home[0] + n / M_PER_DEG;
            o.lon = self.home[1] + e / (M_PER_DEG * cos);
        }
        o.height_m = up;
        o.vgx = self.vel[1];
        o.vgy = self.vel[0];
        o.vgz = -self.vel[2];
        o.pitch = self.pitch;
        o.roll = self.roll;
        o.yaw = if self.yaw > 180.0 {
            self.yaw - 360.0
        } else {
            self.yaw
        };
        o.motor_on = airborne;
        o.on_ground = up <= 0.05;
        o.in_air = airborne && up > 0.05;
        o.flyc_state = match self.phase {
            Phase::TakingOff => 0x0B,
            Phase::Landing => 0x0C,
            Phase::ForceLanding => 0x21,
            Phase::GoingHome => 0x0F,
            _ if !self.gps => 0x01,
            _ if self.sport => 0x1F,
            _ => 0x06,
        };
        o.gohome_state = if self.phase == Phase::GoingHome {
            self.gohome_state
        } else {
            0
        };
        o.batt_req_land = self.soc <= f64::from(cfg.batt_land_soc);
        o.ultrasonic_m = (up < 8.0).then_some(up);
        s.dist_home_m = crate::telemetry::distance_to_home_m(Some(&o), s.home.as_ref());
        s.osd = Some(o);
        if let Some(b) = s.batt.as_mut() {
            b.soc = self.soc.round().clamp(0.0, 100.0) as u8;
            b.voltage_mv = (2.0 * (3.40 + 0.00685 * self.soc) * 1000.0) as u32;
            b.current_ma = if airborne {
                (5200.0 + 260.0 * speed + 900.0 * self.vel[2].max(0.0)) as i32
            } else {
                0
            };
            b.remain_mah = (f64::from(b.full_mah) * self.soc / 100.0) as u32;
        }
        s.gimbal = Some(GimbalPos {
            pitch: self.gimbal,
            roll: 0.0,
            yaw: 0.0,
        });
        s.speed_ms = Some(speed);
        s.vspeed_ms = Some(self.vel[2]);
        s.heading_deg = Some(self.yaw);
        s.flight_time_s = Some(self.flight_s);
        s.session_age_s = Some(self.session_s);
        s.last_sticks = self.channels;
        s.sport_mode = self.sport;
        s.gain = if self.sport { 1.0 } else { cfg.gain };
        s.landing_active = self.phase == Phase::Landing && self.reason != Reason::Pilot;
        s.flew_this_session |= self.flew;
        s.pad_connected = true;
        s.takeoff_refusal.clear();
        let ticks = (self.time * 20.0) as u64;
        s.tx_packets = self.base.tx_packets + ticks;
        s.rx_packets = self.base.rx_packets + ticks * 3 / 2;
    }

    pub fn pose(&self) -> Pose {
        Pose {
            e: self.pos[0],
            n: self.pos[1],
            up: self.pos[2],
            yaw: self.yaw,
            pitch: self.pitch,
            roll: self.roll,
            gimbal: self.gimbal,
            time: self.time,
            shake: if self.engaged && self.airborne() {
                1.0
            } else {
                0.0
            },
            home: self.home,
        }
    }
}

// ---------------------------------------------------------------------------
// FPV camera
// ---------------------------------------------------------------------------

/// tan(45°): 90° horizontal field of view.
const HFOV_TAN: f64 = 1.0;
const HAZE: [f64; 3] = [198.0, 211.0, 224.0];
const ZENITH: [f64; 3] = [78.0, 132.0, 204.0];
const FOG_M: f64 = 420.0;
/// Over the aerial photo the air is clearer: the real landscape reaches further.
const FOG_PHOTO_M: f64 = 1100.0;
/// A glancing pixel is filtered over at most this many times its width.
const ANISO: f64 = 4.0;
/// Radius of the take-off pad, painted over the photo too.
const PAD_R: f64 = 2.3;
/// Sun from the south-west, 35° up.
const SUN: [f64; 3] = [-0.579, -0.579, 0.574];
/// Asphalt road running east-west, north of home.
const ROAD_Y: f64 = 32.0;
/// Field grid, turned 17° so the furrows do not line up with north.
const FIELD_SIN: f64 = 0.292_371_7;
const FIELD_COS: f64 = 0.956_304_8;
const FIELD: [f64; 2] = [52.0, 37.0];
const TREE_GRID: f64 = 6.0;
const TREE_RANGE: f64 = 170.0;

struct Camera {
    pos: [f64; 3],
    f: [f64; 3],
    r: [f64; 3],
    u: [f64; 3],
    /// Tangent units per pixel.
    k: f64,
    w: f64,
    h: f64,
}

impl Camera {
    /// The Neo's gimbal keeps the picture steady: only part of the body's tilt shows.
    fn new(p: &Pose, w: u32, h: u32) -> Self {
        let wobble = p.shake * 0.25;
        let pitch = (p.gimbal + 0.3 * p.pitch + wobble * (5.1 * p.time).sin()).clamp(-90.0, 30.0);
        let roll = 0.5 * p.roll + wobble * (7.3 * p.time).sin();
        let (sy, cy) = p.yaw.to_radians().sin_cos();
        let (sp, cp) = pitch.to_radians().sin_cos();
        let (sr, cr) = roll.to_radians().sin_cos();
        let f = [sy * cp, cy * cp, sp];
        let r0 = [cy, -sy, 0.0];
        let u0 = [-sy * sp, -cy * sp, cp];
        Self {
            pos: [p.e, p.n, p.up.max(0.2) + 0.08],
            f,
            r: [
                r0[0] * cr - u0[0] * sr,
                r0[1] * cr - u0[1] * sr,
                r0[2] * cr - u0[2] * sr,
            ],
            u: [
                u0[0] * cr + r0[0] * sr,
                u0[1] * cr + r0[1] * sr,
                u0[2] * cr + r0[2] * sr,
            ],
            k: 2.0 * HFOV_TAN / f64::from(w),
            w: f64::from(w),
            h: f64::from(h),
        }
    }

    /// The camera's right on the ground plane: billboards stay upright when it rolls.
    fn flat_right(&self) -> [f64; 2] {
        let len = self.f[0].hypot(self.f[1]);
        if len < 1e-3 {
            [self.r[0], self.r[1]]
        } else {
            [self.f[1] / len, -self.f[0] / len]
        }
    }

    /// Screen position and depth of a world point; None behind the camera.
    fn project(&self, q: [f64; 3]) -> Option<(f32, f32, f64)> {
        let v = [q[0] - self.pos[0], q[1] - self.pos[1], q[2] - self.pos[2]];
        let z = dot(v, self.f);
        if z < 0.5 {
            return None;
        }
        let sx = dot(v, self.r) / z / self.k;
        let sy = dot(v, self.u) / z / self.k;
        Some(((self.w / 2.0 + sx) as f32, (self.h / 2.0 - sy) as f32, z))
    }
}

/// One FPV frame (RGB24) seen from `p`, over the aerial photo when home is on it.
pub fn render(p: &Pose, w: u32, h: u32, photo: Option<&Photo>) -> RgbFrame {
    let (w, h) = (w.max(2), h.max(2));
    let cam = Camera::new(p, w, h);
    let photo = photo.and_then(|ph| ph.around(p.home));
    let Some(mut px) = Pixmap::new(w, h) else {
        return RgbFrame {
            rgb: vec![0; (w * h * 3) as usize],
            width: w,
            height: h,
        };
    };
    paint_world(
        &cam,
        p.time,
        photo.as_ref(),
        px.data_mut(),
        w as usize,
        h as usize,
    );
    if photo.is_none() {
        paint_trees(&cam, &mut px);
    }
    let rgb = px
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|c| [c[0], c[1], c[2]])
        .collect();
    RgbFrame {
        rgb,
        width: w,
        height: h,
    }
}

/// Sky and ground, one ray per pixel against the flat ground plane, in bands of rows.
fn paint_world(
    cam: &Camera,
    time: f64,
    photo: Option<&Placed>,
    data: &mut [u8],
    w: usize,
    h: usize,
) {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
    let band = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, rows) in data.chunks_mut(band * w * 4).enumerate() {
            s.spawn(move || paint_rows(cam, time, photo, rows, w, k * band));
        }
    });
}

fn paint_rows(
    cam: &Camera,
    time: f64,
    photo: Option<&Placed>,
    rows: &mut [u8],
    w: usize,
    y0: usize,
) {
    let fog = if photo.is_some() { FOG_PHOTO_M } else { FOG_M };
    for (dy, line) in rows.chunks_exact_mut(w * 4).enumerate() {
        let y = y0 + dy;
        let sy = (cam.h / 2.0 - y as f64 - 0.5) * cam.k;
        let row = [
            cam.f[0] + cam.u[0] * sy,
            cam.f[1] + cam.u[1] * sy,
            cam.f[2] + cam.u[2] * sy,
        ];
        for x in 0..w {
            let sx = (x as f64 + 0.5 - cam.w / 2.0) * cam.k;
            let d = [
                row[0] + cam.r[0] * sx,
                row[1] + cam.r[1] * sx,
                row[2] + cam.r[2] * sx,
            ];
            let len = dot(d, d).sqrt();
            let c = if d[2] > -1e-4 * len {
                sky(d, len, cam.pos, time)
            } else {
                let t = -cam.pos[2] / d[2];
                let dist = t * len;
                let (e, n) = (cam.pos[0] + t * d[0], cam.pos[1] + t * d[1]);
                let g = match photo {
                    Some(ph) if e.hypot(n) >= PAD_R => {
                        // Ground under the pixel: its width across the ray, longer
                        // along it at a glancing angle.
                        let across = dist * cam.k / len;
                        photo_ground(ph, e, n, across.max(across * len / -d[2] / ANISO))
                    }
                    _ => ground(e, n, dist),
                };
                mix(g, HAZE, 1.0 - (-dist / fog).exp())
            };
            line[x * 4..x * 4 + 4].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, 255]);
        }
    }
}

/// The photo under a pixel. Closer than its own 23 cm pixels it would only blur, so
/// fine grain stands in for the detail it lacks.
fn photo_ground(ph: &Placed, e: f64, n: f64, foot: f64) -> [f64; 3] {
    let c = ph.ground(e, n, foot);
    let zoom = 1.0 - foot / ph.finest_m();
    if zoom <= 0.0 {
        return c;
    }
    let grain = value_noise(e * 4.0, n * 4.0) + 0.5 * value_noise(e * 11.0, n * 11.0) - 0.75;
    shade(c, grain * 0.16 * zoom)
}

fn sky(d: [f64; 3], len: f64, pos: [f64; 3], time: f64) -> [f64; 3] {
    let el = (d[2] / len).max(0.0);
    let mut c = mix(HAZE, ZENITH, el.sqrt());
    // A cloud layer 700 m up, drifting with the wind.
    if el > 0.015 {
        let t = 700.0 / d[2];
        let cx = (pos[0] + t * d[0] + time * 3.0) / 260.0;
        let cy = (pos[1] + t * d[1] + time * 1.0) / 260.0;
        let n = 0.65 * value_noise(cx, cy) + 0.35 * value_noise(cx * 2.3 + 5.2, cy * 2.3 - 1.7);
        let cover = smoothstep(0.52, 0.78, n) * smoothstep(0.015, 0.12, el);
        c = mix(c, [246.0, 247.0, 250.0], cover * 0.9);
    }
    let s = (dot(d, SUN) / len).max(0.0);
    let glow = s.powi(64) * 0.9 + s.powi(8) * 0.18;
    mix(c, [255.0, 246.0, 224.0], glow.min(1.0))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pasture,
    Wheat,
    Plowed,
    Crop,
    Dry,
    Forest,
}

struct Cell {
    kind: Kind,
    hash: u32,
    /// Position inside the field (m, along the rotated grid).
    local: [f64; 2],
    /// Distance to the nearest field edge (m).
    edge: f64,
}

fn cell(x: f64, y: f64) -> Cell {
    let u = x * FIELD_COS - y * FIELD_SIN;
    let v = x * FIELD_SIN + y * FIELD_COS;
    let (i, j) = ((u / FIELD[0]).floor(), (v / FIELD[1]).floor());
    let local = [u - i * FIELD[0], v - j * FIELD[1]];
    let edge = local[0]
        .min(FIELD[0] - local[0])
        .min(local[1])
        .min(FIELD[1] - local[1]);
    let hash = hash(i as i64, j as i64);
    // The four fields around the take-off point are open ground.
    let near_home = (-1.0..=0.0).contains(&i) && (-1.0..=0.0).contains(&j);
    let kind = match hash % 100 {
        _ if near_home && hash.is_multiple_of(2) => Kind::Pasture,
        _ if near_home => Kind::Crop,
        0..=27 => Kind::Pasture,
        28..=43 => Kind::Wheat,
        44..=55 => Kind::Plowed,
        56..=67 => Kind::Crop,
        68..=74 => Kind::Dry,
        _ => Kind::Forest,
    };
    Cell {
        kind,
        hash,
        local,
        edge,
    }
}

fn ground(x: f64, y: f64, dist: f64) -> [f64; 3] {
    let detail = (1.0 - dist / 90.0).clamp(0.0, 1.0);
    let grain = if detail > 0.0 {
        (value_noise(x * 0.7, y * 0.7) - 0.5) * 0.16 * detail
    } else {
        0.0
    };
    let r = x.hypot(y);
    if r < PAD_R {
        return pad(x, y, r);
    }
    let dy = (y - ROAD_Y).abs();
    if dy < 3.2 {
        let dash = dy < 0.1 && x.rem_euclid(9.0) < 4.5;
        let edge_line = (dy - 2.9).abs() < 0.08;
        return if dash || edge_line {
            [214.0, 214.0, 206.0]
        } else {
            shade([92.0, 94.0, 98.0], grain * 0.5)
        };
    }
    // Dirt track from the pad to the road.
    if x.abs() < 1.3 && y > 0.0 && y < ROAD_Y {
        return shade([170.0, 148.0, 112.0], grain);
    }
    let c = cell(x, y);
    if c.edge < 0.9 {
        return shade([66.0, 88.0, 50.0], grain); // hedge
    }
    let tone = unit(c.hash.rotate_left(7)) - 0.5;
    let stripes = |period: f64, depth: f64| {
        if detail > 0.0 && (c.local[1] / period).fract() < 0.5 {
            -depth * detail
        } else {
            0.0
        }
    };
    let base = match c.kind {
        Kind::Pasture => shade([84.0, 128.0, 58.0], tone * 0.18),
        Kind::Wheat => shade([196.0, 172.0, 98.0], tone * 0.12 + stripes(1.1, 0.06)),
        Kind::Plowed => shade([128.0, 98.0, 72.0], tone * 0.1 + stripes(1.6, 0.14)),
        Kind::Crop => shade([98.0, 142.0, 66.0], tone * 0.12 + stripes(0.9, 0.12)),
        Kind::Dry => shade([164.0, 152.0, 96.0], tone * 0.14),
        Kind::Forest => shade([50.0, 70.0, 40.0], tone * 0.1),
    };
    shade(base, grain)
}

/// Take-off pad: dark asphalt, white ring and an H pointing north.
fn pad(x: f64, y: f64, r: f64) -> [f64; 3] {
    let white = [232.0, 232.0, 226.0];
    if (1.85..2.05).contains(&r) {
        return white;
    }
    let (ax, ay) = (x.abs(), y.abs());
    let leg = (0.55..0.8).contains(&ax) && ay < 1.0;
    let bar = ax < 0.8 && ay < 0.12;
    if leg || bar {
        white
    } else {
        [64.0, 66.0, 70.0]
    }
}

struct Tree {
    base: [f64; 3],
    height: f64,
    crown: f64,
    pine: bool,
    color: [f64; 3],
}

/// The tree of one lattice cell, if it has one: woods fill forest fields, a few
/// stand along the hedges. The pad, the track and the road stay clear.
fn tree_at(a: i64, b: i64) -> Option<Tree> {
    let hsh = hash(a.wrapping_mul(7919) ^ 0x5bd1, b);
    let x = (a as f64 + unit(hsh)) * TREE_GRID;
    let y = (b as f64 + unit(hsh.rotate_left(11))) * TREE_GRID;
    let clear =
        x.hypot(y) < 14.0 || (y - ROAD_Y).abs() < 6.0 || (x.abs() < 3.5 && y > 0.0 && y < ROAD_Y);
    if clear {
        return None;
    }
    let c = cell(x, y);
    let roll = unit(hsh.rotate_left(23));
    let keep = match c.kind {
        Kind::Forest => c.edge > 1.5 && roll < 0.8,
        _ => c.edge < 2.0 && roll < 0.16,
    };
    if !keep {
        return None;
    }
    let size = unit(hsh.rotate_left(5));
    let pine = unit(hsh.rotate_left(17)) < 0.45;
    Some(Tree {
        base: [x, y, 0.0],
        height: if pine {
            9.0 + 6.0 * size
        } else {
            6.0 + 5.0 * size
        },
        // Pines: half the width of the skirt. Broadleaves: radius of the crown.
        crown: if pine {
            2.2 + 1.4 * size
        } else {
            2.4 + 2.0 * size
        },
        pine,
        color: if pine {
            [38.0, 62.0, 40.0]
        } else {
            [58.0, 92.0, 46.0]
        },
    })
}

/// Trees as billboards, far to near, so nearer crowns cover farther ones.
fn paint_trees(cam: &Camera, px: &mut Pixmap) {
    let ahead = [cam.f[0], cam.f[1]];
    let ahead_len = ahead[0].hypot(ahead[1]);
    let lattice = |c: f64| {
        (
            ((c - TREE_RANGE) / TREE_GRID).floor() as i64,
            ((c + TREE_RANGE) / TREE_GRID).ceil() as i64,
        )
    };
    let (a0, a1) = lattice(cam.pos[0]);
    let (b0, b1) = lattice(cam.pos[1]);
    let mut trees = Vec::new();
    for a in a0..=a1 {
        for b in b0..=b1 {
            let dx = (a as f64 + 0.5) * TREE_GRID - cam.pos[0];
            let dy = (b as f64 + 0.5) * TREE_GRID - cam.pos[1];
            if dx * dx + dy * dy > TREE_RANGE * TREE_RANGE {
                continue;
            }
            // Looking ahead (not straight down): skip what is well behind.
            if ahead_len > 0.2 && (dx * ahead[0] + dy * ahead[1]) / ahead_len < -12.0 {
                continue;
            }
            if let Some(t) = tree_at(a, b) {
                let mid = [t.base[0], t.base[1], t.height * 0.5];
                if let Some((_, _, z)) = cam.project(mid) {
                    trees.push((z, t));
                }
            }
        }
    }
    trees.sort_by(|x, y| y.0.total_cmp(&x.0));
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    for (_, t) in &trees {
        draw_tree(cam, px, &mut paint, t);
    }
}

fn draw_tree(cam: &Camera, px: &mut Pixmap, paint: &mut Paint, t: &Tree) {
    let [x, y, _] = t.base;
    let side = cam.flat_right();
    // A point of the billboard: `s` metres to the camera's right, `h` up.
    let at = |s: f64, h: f64| [x + side[0] * s, y + side[1] * s, h];
    let Some((_, _, z)) = cam.project(at(0.0, t.height * 0.5)) else {
        return;
    };
    let per_m = (1.0 / z / cam.k) as f32;
    if !(0.6..=cam.w as f32 * 2.0).contains(&(t.crown as f32 * per_m)) {
        return;
    }
    let fog = 1.0 - (-z / FOG_M).exp();
    let tone = |k: f64| mix(shade(t.color, k), HAZE, fog);
    let trunk_top = if t.pine {
        t.height * 0.3
    } else {
        t.height - t.crown
    };
    if let (Some(a), Some(b)) = (cam.project(at(0.0, 0.0)), cam.project(at(0.0, trunk_top))) {
        set_color(paint, mix([84.0, 62.0, 44.0], HAZE, fog));
        let mut pb = PathBuilder::new();
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: (0.04 * t.height as f32 * per_m).max(1.0),
                ..Stroke::default()
            };
            px.stroke_path(&path, paint, &stroke, Transform::identity(), None);
        }
    }
    let r = t.crown;
    if t.pine {
        // Two stacked cones: a wide skirt and a narrower top.
        cone(
            cam,
            px,
            paint,
            [at(-r, 0.8), at(r, 0.8), at(0.0, t.height * 0.78)],
            tone(-0.15),
        );
        let mid = t.height * 0.42;
        cone(
            cam,
            px,
            paint,
            [at(-r * 0.72, mid), at(r * 0.72, mid), at(0.0, t.height)],
            tone(0.05),
        );
    } else {
        let c = t.height - r;
        let blob = |px: &mut Pixmap, paint: &mut Paint, s: f64, h: f64, k: f64, col: [f64; 3]| {
            if let Some((cx, cy, _)) = cam.project(at(s, h)) {
                fill_circle(px, paint, cx, cy, (r * k) as f32 * per_m, col);
            }
        };
        blob(px, paint, -0.45 * r, c - 0.2 * r, 0.72, tone(-0.2));
        blob(px, paint, 0.45 * r, c - 0.25 * r, 0.68, tone(-0.2));
        blob(px, paint, 0.0, c, 1.0, tone(0.0));
        if r as f32 * per_m > 3.0 {
            blob(px, paint, -0.28 * r, c + 0.3 * r, 0.5, tone(0.3));
        }
    }
}

fn cone(cam: &Camera, px: &mut Pixmap, paint: &mut Paint, q: [[f64; 3]; 3], c: [f64; 3]) {
    let (Some(a), Some(b), Some(top)) = (cam.project(q[0]), cam.project(q[1]), cam.project(q[2]))
    else {
        return;
    };
    set_color(paint, c);
    let mut pb = PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(b.0, b.1);
    pb.line_to(top.0, top.1);
    pb.close();
    if let Some(path) = pb.finish() {
        px.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn fill_circle(px: &mut Pixmap, paint: &mut Paint, x: f32, y: f32, r: f32, c: [f64; 3]) {
    set_color(paint, c);
    if let Some(path) = PathBuilder::from_circle(x, y, r) {
        px.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn set_color(paint: &mut Paint, c: [f64; 3]) {
    paint.set_color_rgba8(c[0] as u8, c[1] as u8, c[2] as u8, 255);
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn shade(c: [f64; 3], k: f64) -> [f64; 3] {
    [c[0] * (1.0 + k), c[1] * (1.0 + k), c[2] * (1.0 + k)]
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(i: i64, j: i64) -> u32 {
    let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    h as u32
}

fn unit(h: u32) -> f64 {
    f64::from(h) / f64::from(u32::MAX)
}

/// Smooth 2D value noise in 0..1.
fn value_noise(x: f64, y: f64) -> f64 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (xi as i64, yi as i64);
    let a = unit(hash(i, j));
    let b = unit(hash(i + 1, j));
    let c = unit(hash(i, j + 1));
    let d = unit(hash(i + 1, j + 1));
    let top = a + (b - a) * sx;
    let bottom = c + (d - c) * sx;
    top + (bottom - top) * sy
}

/// Paints the FPV view at ~30 fps into the video worker, like a decoder would.
pub struct Feed {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Feed {
    pub fn start(pose: Arc<Mutex<Pose>>, worker: Arc<VideoWorker>, size: (u32, u32)) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::Builder::new()
            .name("cometa-demo-fpv".into())
            .spawn(move || {
                let photo = Photo::load();
                while !flag.load(Ordering::Acquire) {
                    let t0 = Instant::now();
                    let p = *pose.lock().unwrap_or_else(|e| e.into_inner());
                    let frame = render(&p, size.0, size.1, photo.as_ref());
                    *worker.frame_slot.lock().unwrap() = Some(frame);
                    std::thread::sleep(Duration::from_millis(33).saturating_sub(t0.elapsed()));
                }
            })
            .ok();
        Self { stop, handle }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::demo_snapshot;

    fn cfg() -> SimConfig {
        SimConfig {
            gain: 0.6,
            batt_land_soc: 15,
            geofence_alt_m: 60.0,
            geofence_dist_m: 60.0,
            geofence_land: false,
        }
    }

    fn sticks(roll: f64, pitch: f64, throttle: f64, yaw: f64) -> SimInput {
        let ch = |v: f64| crate::flight::axis(v);
        SimInput::from_channels([ch(roll), ch(pitch), ch(throttle), ch(yaw)], 0.0)
    }

    fn fly(sim: &mut Sim, secs: f64, input: &SimInput, cfg: &SimConfig) -> Vec<Note> {
        let mut notes = Vec::new();
        for _ in 0..(secs / 0.05).round() as usize {
            notes.extend(sim.step(0.05, input, cfg));
        }
        notes
    }

    fn landed() -> Snapshot {
        let mut s = demo_snapshot();
        if let Some(o) = s.osd.as_mut() {
            o.motor_on = false;
            o.in_air = false;
            o.height_m = 0.0;
        }
        s
    }

    #[test]
    fn a_refused_takeoff_leaves_the_sim_frozen() {
        // Arranca ya en el aire: despegar no hace nada y no debe soltar el simulador.
        let mut sim = Sim::new(&demo_snapshot());
        let note = sim.command(Command::Takeoff, &cfg()).expect("a refusal");
        assert!(note.text.starts_with("El dron ya está en el aire"));
        assert!(!sim.engaged(), "a refusal must not engage the sim");
        assert_eq!(sim.vel, [0.0; 3], "no residual speed");
        assert_eq!(sim.flight_s, 0.0);
        assert_eq!(sim.soc, 100.0);
        // En tierra, aterrizar tampoco lo suelta.
        let mut sim = Sim::new(&landed());
        let note = sim.command(Command::Land, &cfg()).expect("a refusal");
        assert!(note.text.starts_with("El dron está en tierra"));
        assert!(!sim.engaged());
    }

    #[test]
    fn frozen_until_the_pilot_moves() {
        let start = demo_snapshot();
        let mut sim = Sim::new(&start);
        fly(&mut sim, 5.0, &SimInput::neutral(), &cfg());
        let mut s = start.clone();
        sim.write(&mut s, &cfg());
        assert!(!sim.engaged());
        assert_eq!(s.osd, start.osd, "the demo snapshot stays as it was");
        // Once engaged, the position written matches the start (round trip).
        fly(&mut sim, 0.05, &sticks(0.0, 0.0, 0.0, 0.2), &cfg());
        sim.write(&mut s, &cfg());
        let (a, b) = (s.osd.unwrap(), start.osd.unwrap());
        assert!((a.lat - b.lat).abs() < 2e-6 && (a.lon - b.lon).abs() < 2e-6);
        assert!((s.dist_home_m.unwrap() - 48.0).abs() < 2.0);
    }

    #[test]
    fn forward_stick_flies_along_the_heading_and_noses_down() {
        let mut sim = Sim::new(&demo_snapshot()); // heading 275°: west
        let e0 = sim.pos[0];
        fly(&mut sim, 6.0, &sticks(0.0, 1.0, 0.0, 0.0), &cfg());
        let speed = sim.vel[0].hypot(sim.vel[1]);
        assert!((speed - MAX_SPEED).abs() < 1.5, "speed {speed}");
        assert!(sim.pos[0] < e0 - 50.0, "went west");
        assert!(sim.pitch < -10.0, "nose down: {}", sim.pitch);
        // Let go: it brakes and holds within a few metres.
        fly(&mut sim, 8.0, &SimInput::neutral(), &cfg());
        assert!(sim.vel[0].hypot(sim.vel[1]) < 1.0);
    }

    #[test]
    fn hover_holds_position_in_the_wind() {
        let mut sim = Sim::new(&demo_snapshot());
        fly(&mut sim, 0.1, &sticks(0.0, 0.0, 0.0, 0.1), &cfg());
        let start = sim.pos;
        fly(&mut sim, 60.0, &SimInput::neutral(), &cfg());
        let drift = (sim.pos[0] - start[0]).hypot(sim.pos[1] - start[1]);
        assert!(drift < 4.0, "drift {drift}");
        // It leans into the wind (from the WSW) to hold still.
        let lean = sim.pitch.abs() + sim.roll.abs();
        assert!(lean > 0.2, "lean {lean}");
    }

    #[test]
    fn takeoff_climbs_to_takeoff_height_and_landing_stops_the_motors() {
        let mut sim = Sim::new(&landed());
        assert_eq!(sim.phase(), Phase::Landed);
        assert!(sim.command(Command::Takeoff, &cfg()).is_none());
        fly(&mut sim, 3.0, &SimInput::neutral(), &cfg());
        assert_eq!(sim.phase(), Phase::Flying);
        assert!((sim.pos[2] - TAKEOFF_ALT).abs() < 0.4, "{}", sim.pos[2]);
        sim.command(Command::Land, &cfg());
        let notes = fly(&mut sim, 6.0, &SimInput::neutral(), &cfg());
        assert_eq!(sim.phase(), Phase::Landed);
        assert!(notes.contains(&Note::info("Aterrizado · Motores parados")));
        let mut s = landed();
        sim.write(&mut s, &cfg());
        assert!(!s.osd.unwrap().motor_on);
    }

    #[test]
    fn low_battery_lands_and_throttle_cancels_it_once() {
        let mut sim = Sim::new(&demo_snapshot());
        let mut c = cfg();
        c.batt_land_soc = 99;
        let mut notes = Vec::new();
        for _ in 0..600 {
            notes.extend(sim.step(0.05, &sticks(0.0, 0.0, 0.0, 0.1), &c));
            if sim.phase() == Phase::Landing {
                break;
            }
        }
        assert!(notes.contains(&Note::warn("Aterrizaje automático por batería")));
        assert_eq!(sim.phase(), Phase::Landing);
        let mut s = demo_snapshot();
        sim.write(&mut s, &c);
        assert!(s.landing_active, "the HUD shows the throttle-up hint");
        // Holding the throttle up when it starts does not cancel it; pushing it up again does.
        fly(&mut sim, 0.1, &SimInput::neutral(), &c);
        fly(&mut sim, 0.5, &sticks(0.0, 0.0, 0.6, 0.0), &c);
        assert_eq!(sim.phase(), Phase::Flying);
        // No new automatic landing until 4 % more is gone.
        let notes = fly(&mut sim, 20.0, &SimInput::neutral(), &c);
        assert!(!notes.contains(&Note::warn("Aterrizaje automático por batería")));
    }

    #[test]
    fn go_home_climbs_returns_and_lands_on_the_pad() {
        let mut sim = Sim::new(&demo_snapshot()); // 48 m out at 12.4 m
        sim.command(Command::GoHome, &cfg());
        let mut top: f64 = 0.0;
        for _ in 0..2400 {
            sim.step(0.05, &SimInput::neutral(), &cfg());
            top = top.max(sim.pos[2]);
            if sim.phase() == Phase::Landed {
                break;
            }
        }
        assert_eq!(sim.phase(), Phase::Landed);
        assert!(top > RTH_ALT - 1.0, "climbed to {top}");
        assert!(sim.pos[0].hypot(sim.pos[1]) < 1.5, "on the pad");
    }

    /// What the app sends for a throttle stick `v` at gain `gain` (Mode 2, +Y up).
    fn throttle(v: f64, gain: f64) -> SimInput {
        pilot([0.0, v, 0.0, 0.0], gain)
    }

    /// What the app sends for raw sticks [lx, ly, rx, ry] at this gain (Mode 2, +Y up).
    fn pilot(raw: [f64; 4], gain: f64) -> SimInput {
        let ch = crate::flight::pilot_channels(raw, 0.0, 2, [false; 4], 0.0, gain);
        SimInput::from_channels(ch, 0.0)
    }

    #[test]
    fn a_full_stick_cancels_go_home_at_the_default_gain() {
        let c = cfg();
        let mut sim = Sim::new(&demo_snapshot());
        sim.command(Command::GoHome, &c);
        fly(&mut sim, 0.5, &pilot([0.0, 0.0, 0.0, 0.3], c.gain), &c);
        assert_eq!(
            sim.phase(),
            Phase::GoingHome,
            "a light touch does not cancel it"
        );
        let notes = fly(&mut sim, 0.2, &pilot([0.0, 0.0, 0.0, 1.0], c.gain), &c);
        assert_eq!(sim.phase(), Phase::Flying);
        assert!(notes.contains(&Note::info("Vuelta a casa cancelada")));
    }

    #[test]
    fn the_lowest_gain_still_stops_the_motors_and_cancels_a_landing() {
        let mut c = cfg();
        c.gain = 0.1; // full stick is a fifth of the channel
        let mut sim = Sim::new(&demo_snapshot());
        sim.command(Command::Land, &c);
        fly(&mut sim, 0.1, &SimInput::neutral(), &c);
        fly(&mut sim, 0.3, &throttle(1.0, c.gain), &c);
        assert_eq!(
            sim.phase(),
            Phase::Flying,
            "full throttle cancels the landing"
        );
        let notes = fly(&mut sim, 30.0, &throttle(-1.0, c.gain), &c);
        assert_eq!(
            sim.phase(),
            Phase::Landed,
            "held down on the ground it stops"
        );
        assert!(notes.contains(&Note::info("Aterrizado · Motores parados")));
    }

    #[test]
    fn go_home_stays_under_the_geofence_and_does_not_trip_it() {
        let mut sim = Sim::new(&demo_snapshot()); // 48 m out at 12.4 m
        let mut c = cfg();
        c.geofence_land = true;
        c.geofence_alt_m = 20.0;
        sim.command(Command::GoHome, &c);
        let mut top: f64 = 0.0;
        let mut notes = Vec::new();
        for _ in 0..2400 {
            notes.extend(sim.step(0.05, &SimInput::neutral(), &c));
            top = top.max(sim.pos[2]);
            if sim.phase() == Phase::Landed {
                break;
            }
        }
        assert!(top <= 20.5, "climbed to {top}");
        assert!(notes.iter().all(|n| !n.warn), "{notes:?}");
        assert_eq!(sim.phase(), Phase::Landed);
        assert!(sim.pos[0].hypot(sim.pos[1]) < 1.5, "on the pad");
    }

    #[test]
    fn go_home_says_why_without_gps_and_takes_over_a_battery_landing() {
        let mut snap = demo_snapshot();
        snap.home = None;
        let mut sim = Sim::new(&snap);
        let note = sim.command(Command::GoHome, &cfg()).expect("a refusal");
        assert!(note.warn && note.text.starts_with("RTH no disponible"));
        assert_eq!(sim.phase(), Phase::Flying);

        let mut sim = Sim::new(&demo_snapshot());
        let mut c = cfg();
        c.batt_land_soc = 100;
        let notes = fly(&mut sim, 0.1, &sticks(0.0, 0.0, 0.0, 0.1), &c);
        assert!(notes.contains(&Note::warn("Aterrizaje automático por batería")));
        sim.command(Command::GoHome, &c);
        let notes = fly(&mut sim, 2.0, &SimInput::neutral(), &c);
        assert_eq!(sim.phase(), Phase::GoingHome, "{notes:?}");
    }

    #[test]
    fn geofence_warns_and_lands_when_asked() {
        let mut sim = Sim::new(&demo_snapshot());
        let mut c = cfg();
        c.geofence_land = true;
        c.geofence_alt_m = 20.0;
        let notes = fly(&mut sim, 6.0, &sticks(0.0, 0.0, 1.0, 0.0), &c);
        assert!(notes.contains(&Note::warn("Fuera de la geocerca · Vuelve hacia casa")));
        assert!(notes.contains(&Note::warn("Aterrizaje automático por geocerca")));
        assert_eq!(sim.phase(), Phase::Landing);
    }

    #[test]
    fn the_ceiling_holds_at_120_m() {
        let mut sim = Sim::new(&demo_snapshot());
        let notes = fly(&mut sim, 60.0, &sticks(0.0, 0.0, 1.0, 0.0), &cfg());
        assert!(sim.pos[2] <= CEILING + 1e-9);
        assert!(notes.contains(&Note::warn("Altura máxima 120 m")));
    }

    #[test]
    #[ignore = "timing: cargo test --release -p cometa-core fpv_frame_cost -- --ignored --nocapture"]
    fn fpv_frame_cost() {
        let t = Instant::now();
        let photo = Photo::load();
        println!("photo load: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        let pose = Pose {
            up: 20.0,
            yaw: 300.0,
            gimbal: -20.0,
            home: crate::demo::HOME,
            ..Pose::default()
        };
        for (name, ph) in [("drawn", None), ("photo", photo.as_ref())] {
            render(&pose, 960, 540, ph);
            let t = Instant::now();
            for i in 0..30 {
                let time = f64::from(i) / 30.0;
                render(&Pose { time, ..pose }, 960, 540, ph);
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0 / 30.0;
            println!("fpv 960x540 {name}: {ms:.1} ms/frame");
        }
    }

    #[test]
    fn over_the_photo_the_camera_sees_the_real_ground_and_still_the_pad() {
        let photo = Photo::load().expect("bundled photo");
        let pose = Pose {
            up: 30.0,
            yaw: 30.0,
            gimbal: -30.0,
            home: crate::demo::HOME,
            ..Pose::default()
        };
        let real = render(&pose, 160, 90, Some(&photo));
        let away = Pose {
            home: [0.0, 0.0],
            ..pose
        };
        let drawn = render(&away, 160, 90, None);
        assert_eq!(render(&away, 160, 90, Some(&photo)).rgb, drawn.rgb);
        // The lower half is ground in both: real dehesa against drawn fields.
        let half = 45 * 160 * 3;
        let diff = real.rgb[half..]
            .iter()
            .zip(&drawn.rgb[half..])
            .map(|(a, b)| f64::from(a.abs_diff(*b)))
            .sum::<f64>()
            / (real.rgb.len() - half) as f64;
        assert!(diff > 20.0, "the photo looks like the drawing: {diff:.1}");
        let down = Pose {
            up: 3.0,
            gimbal: -90.0,
            ..pose
        };
        let f = render(&down, 160, 90, Some(&photo));
        let i = (45 * 160 + 80) * 3;
        assert!(f.rgb[i] > 200, "the H crossbar is under the drone");
    }

    #[test]
    fn the_camera_sees_sky_above_and_fields_below() {
        let pose = Pose {
            up: 12.0,
            yaw: 30.0,
            gimbal: 0.0,
            ..Pose::default()
        };
        let f = render(&pose, 160, 90, None);
        assert_eq!(f.rgb.len(), 160 * 90 * 3);
        let at = |x: usize, y: usize| {
            let i = (y * 160 + x) * 3;
            [f.rgb[i], f.rgb[i + 1], f.rgb[i + 2]]
        };
        let top = at(80, 2);
        assert!(top[2] > top[0], "sky is blue: {top:?}");
        let bottom = at(80, 88);
        assert!(bottom[2] < bottom[1], "ground is not sky: {bottom:?}");
        // Looking straight down from 3 m: the pad and its H.
        let down = Pose {
            up: 3.0,
            gimbal: -90.0,
            ..Pose::default()
        };
        let f = render(&down, 160, 90, None);
        let i = (45 * 160 + 80) * 3;
        assert!(f.rgb[i] > 200, "the H crossbar is under the drone");
    }
}
