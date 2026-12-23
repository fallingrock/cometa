//! Demo flight simulator: the demo drone flies with the pilot's own sticks.
//!
//! GPS-mode physics with inertia, wind and battery drain, the safety rules of the Neo
//! engine (battery landing, geofence, RTH, 120 m ceiling) and an FPV camera over IGN's
//! aerial photo (`demo_ortho`), painted on its own thread into the same `frame_slot` a
//! real decoder fills. Away from the photo it draws fields, a road and trees.
//! With a `demo_world` the ground has relief and the trees are solid: the drone stops
//! against them and the camera draws their trunks and crowns.
//! `step` takes the elapsed time, so tests fly it with fixed steps.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::demo_ortho::{Photo, Placed};
use crate::demo_world::{self, World};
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
/// The drone as a sphere against trunks and crowns (a Neo is 13 cm across).
pub const DRONE_R: f64 = 0.15;
/// The demo opens hovering this high over the take-off point...
pub const START_AGL: f64 = 3.0;
/// ...facing north-north-west: the track on the left between the two hero oaks.
pub const START_YAW: f64 = 345.0;
/// A swept move never jumps more than this between two collision checks.
const SWEEP_M: f64 = 0.1;

/// BetaFPV Meteor75 Pro P1 / HD · Betaflight 4.5.3 ACTUAL rates & physics constants.
pub const WHOOP_RC_RATE: f64 = 5.0; // 50 °/s at centre
pub const WHOOP_EXPO: f64 = 45.0; // 0.45
pub const WHOOP_SRATE_RP: f64 = 72.0; // 720 °/s roll & pitch
pub const WHOOP_SRATE_YAW: f64 = 54.0; // 540 °/s yaw
pub const WHOOP_ANGLE_LIMIT_DEG: f64 = 60.0;
pub const WHOOP_ANGLE_P_GAIN: f64 = 50.0; // 5.0 s^-1
pub const WHOOP_THR_MID: f64 = 0.45;
pub const WHOOP_THR_EXPO: f64 = 0.50;
pub const WHOOP_HOVER_THR: f64 = 0.35;
pub const WHOOP_DEFAULT_TILT_DEG: f64 = 25.0;
pub const WHOOP_DEFAULT_FOV_DEG: f64 = 115.0;
const WHOOP_IDLE: f64 = 0.05;
/// Thrust-to-weight calibrated so u = WHOOP_HOVER_THR (0.35) yields T/W = 1.0 exactly.
const WHOOP_TWR: f64 = 1.0 / (WHOOP_IDLE + (1.0 - WHOOP_IDLE) * (0.35 * 0.35 + 0.65 * 0.35 * 0.35));
const WHOOP_RATE_TAU_S: f64 = 0.020;
const WHOOP_MOTOR_TAU_S: f64 = 0.040;
const WHOOP_DRAG_LIN: f64 = 0.35;
const WHOOP_DRAG_QUAD: f64 = 0.045;

/// Simulator-only flight profile (NEVER used in real DJI/ELRS flight).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SimProfile {
    /// GPS-assisted camera drone (Neo-style, stabilised gimbal, 90° FOV).
    #[default]
    Assisted,
    /// ELRS transmitter response, progressive manual throttle, still air by default.
    MeteorElrs,
    /// BetaFPV Meteor75 Pro P1 / HD · Angle mode with assisted hover throttle (~35 % at centre).
    WhoopAngle,
    /// BetaFPV Meteor75 Pro P1 / HD · Acro mode with pure Betaflight 4.5 ACTUAL rates.
    WhoopAcro,
}

impl SimProfile {
    pub const ALL: [Self; 4] = [
        Self::Assisted,
        Self::MeteorElrs,
        Self::WhoopAngle,
        Self::WhoopAcro,
    ];

    pub fn is_whoop(self) -> bool {
        !matches!(self, Self::Assisted)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Assisted => "Asistido",
            Self::MeteorElrs => "Meteor75 · ELRS manual",
            Self::WhoopAngle => "Meteor75 · Angle asistido",
            Self::WhoopAcro => "Meteor75 Pro P1 / HD · Acro",
        }
    }
}

/// Betaflight 4.5 ACTUAL rates (`src/main/fc/rc.c:209-219`), returning °/s for stick in `[-1, 1]`.
pub fn actual_rate_deg_s(stick: f64, rc_rate: f64, expo: f64, srate: f64) -> f64 {
    let s = stick.clamp(-1.0, 1.0);
    let center = rc_rate * 10.0;
    let max_rate = srate * 10.0;
    let e = (expo / 100.0).clamp(0.0, 1.0);
    let expof = s.abs() * (s.powi(5) * e + s * (1.0 - e));
    s * center + (max_rate - center).max(0.0) * expof
}

/// Betaflight 4.5 `lookupThrottleRC` curve pivoting at `thr_mid` (`rc.c:781-788`).
/// At `u = thr_mid` (0.45), output is `0.45`; at `u = 0.50` with `thr_expo = 0.50`, output is `0.475`.
pub fn lookup_throttle_rc(u: f64, thr_mid: f64, thr_expo: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    let mid = thr_mid.clamp(0.05, 0.95);
    let expo = thr_expo.clamp(0.0, 1.0);
    let t = u - mid;
    let y = if t < 0.0 { t / mid } else { t / (1.0 - mid) };
    let curved = mid + t * (1.0 - expo + expo * y * y);
    curved.clamp(0.0, 1.0)
}

fn whoop_thrust_norm(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    WHOOP_IDLE + (1.0 - WHOOP_IDLE) * (0.35 * u + 0.65 * u * u)
}

fn quat_norm(q: [f64; 4]) -> [f64; 4] {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l < 1e-12 {
        [1.0, 0.0, 0.0, 0.0]
    } else {
        [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
    }
}

fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

fn quat_rot(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let qv = [0.0, v[0], v[1], v[2]];
    let qc = [q[0], -q[1], -q[2], -q[3]];
    let r = quat_mul(quat_mul(q, qv), qc);
    [r[1], r[2], r[3]]
}

fn quat_axis_x(rad: f64) -> [f64; 4] {
    let (s, c) = (0.5 * rad).sin_cos();
    [c, s, 0.0, 0.0]
}

fn quat_axis_y(rad: f64) -> [f64; 4] {
    let (s, c) = (0.5 * rad).sin_cos();
    [c, 0.0, s, 0.0]
}

fn quat_axis_z(rad: f64) -> [f64; 4] {
    let (s, c) = (0.5 * rad).sin_cos();
    [c, 0.0, 0.0, s]
}

/// Builds body quaternion `[w, x, y, z]` matching Cometa's `(yaw, pitch, roll)` convention:
/// yaw clockwise from North, +pitch nose up, +roll right wing down.
fn quat_from_euler(yaw_deg: f64, pitch_deg: f64, roll_deg: f64) -> [f64; 4] {
    let qz = quat_axis_z(-yaw_deg.to_radians());
    let qx = quat_axis_x(pitch_deg.to_radians());
    let qy = quat_axis_y(roll_deg.to_radians());
    quat_norm(quat_mul(quat_mul(qz, qx), qy))
}

/// Extracts `(yaw_deg [0, 360), pitch_deg [-90, 90], roll_deg [-180, 180])` from body quaternion.
fn euler_from_quat(q: [f64; 4]) -> (f64, f64, f64) {
    let f = quat_rot(q, [0.0, 1.0, 0.0]);
    let r = quat_rot(q, [1.0, 0.0, 0.0]);
    let u = quat_rot(q, [0.0, 0.0, 1.0]);
    let pitch = f[2].clamp(-1.0, 1.0).asin().to_degrees();
    let yaw = f[0].atan2(f[1]).to_degrees().rem_euclid(360.0);
    let roll = (-r[2]).atan2(u[2]).to_degrees();
    (yaw, pitch, roll)
}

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

    /// Stage-1 normalised axes `[roll, pitch, throttle, yaw]` (deadzone, mode & inversion
    /// applied, NO expo or gain) for the whoop simulator profile.
    pub fn from_axes(axes: [f64; 4], gimbal: f64) -> Self {
        let [roll, pitch, throttle, yaw] = axes.map(|v| v.clamp(-1.0, 1.0));
        let channels = [
            crate::flight::axis(roll),
            crate::flight::axis(pitch),
            crate::flight::axis(throttle),
            crate::flight::axis(yaw),
        ];
        Self {
            roll,
            pitch,
            throttle,
            yaw,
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

/// More than half of pitch or roll takes the aircraft back from «return home».
fn takes_over(i: &SimInput, full: f64) -> bool {
    (i.pitch / full).abs() > 0.5 || (i.roll / full).abs() > 0.5
}

/// Simulate the direct CRSF channel scale. Keep exact centre neutral so that
/// a still-air experiment can isolate drift from firmware rounding.
fn meteor_axis(value: f64) -> f64 {
    let ch = crate::crsf::axis_to_channel(value);
    if ch == crate::crsf::CH_CENTER {
        return 0.;
    }
    let us = f32::from(ch) * 0.624_771_2 + 881.;
    f64::from((us - 1500.) / 500.).clamp(-1., 1.)
}

/// The ELRS profile shares the transmitter mapping. Only the two original
/// whoop profiles intentionally bypass transmitter gain and expo.
#[allow(clippy::too_many_arguments)]
pub fn sim_input_for_profile(
    profile: SimProfile,
    raw: [f64; 4],
    gimbal: f64,
    deadzone: f64,
    control_mode: u8,
    invert: [bool; 4],
    expo: f64,
    gain: f64,
) -> SimInput {
    if profile == SimProfile::MeteorElrs {
        return meteor_input(raw, deadzone, control_mode, invert, expo, gain, false);
    }
    let axes = crate::flight::pilot_axes(raw, deadzone, control_mode, invert);
    if profile.is_whoop() {
        SimInput::from_axes(axes, gimbal)
    } else {
        let channels = crate::flight::axes_to_channels(axes, expo, gain);
        SimInput::from_channels(channels, gimbal)
    }
}

/// The gas axis controls rate of change. Its integrated value lives in Sim.
pub fn meteor_input(
    raw: [f64; 4],
    deadzone: f64,
    mode: u8,
    invert: [bool; 4],
    expo: f64,
    gain: f64,
    angle_curve: bool,
) -> SimInput {
    use crate::drivers::crsf::{pilot_axes, throttle_input};
    let [roll, pitch, gas, yaw] = pilot_axes(raw, mode, invert, deadzone, gain, expo, angle_curve);
    let throttle = if gas <= -0.95 || !gas.is_finite() {
        -1.
    } else {
        throttle_input(gas, deadzone)
    };
    SimInput::from_axes(
        [
            meteor_axis(roll),
            meteor_axis(pitch),
            throttle,
            meteor_axis(yaw),
        ],
        0.,
    )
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
#[derive(Clone, Copy, Debug)]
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
    /// Ground under the drone (m above home).
    pub ground: f64,
    /// Body attitude quaternion `[w, x, y, z]` (used by body-fixed whoop camera).
    pub quat: [f64; 4],
    /// Upward camera tilt in degrees for the fixed whoop camera (default 25°).
    pub cam_tilt_deg: f64,
    /// Horizontal field of view in degrees (90° assisted, ~115° whoop).
    pub fov_h_deg: f64,
    /// Active simulator flight/camera profile.
    pub profile: SimProfile,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            e: 0.0,
            n: 0.0,
            up: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            gimbal: 0.0,
            time: 0.0,
            shake: 0.0,
            home: [0.0, 0.0],
            ground: 0.0,
            quat: [1.0, 0.0, 0.0, 0.0],
            cam_tilt_deg: WHOOP_DEFAULT_TILT_DEG,
            fov_h_deg: 90.0,
            profile: SimProfile::Assisted,
        }
    }
}

impl Pose {
    /// `tan(fov_h / 2)` for both CPU and GPU projection matrices.
    pub fn hfov_tan(&self) -> f64 {
        (self.fov_h_deg.clamp(60.0, 140.0) * 0.5).to_radians().tan()
    }
}

#[derive(Clone)]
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
    world: &'static World,
    /// When the last tree contact was announced.
    contact_at: Option<f64>,
    /// True after `hover_at_home()`: HUD reflects this pose even before the first stick moves.
    home_hover: bool,
    /// Active simulator profile (Assisted, Whoop Angle, Whoop Acro).
    profile: SimProfile,
    /// Body attitude quaternion `[w, x, y, z]`.
    quat: [f64; 4],
    /// Body angular velocity `[wx_pitch, wy_roll, wz_yaw]` in rad/s (whoop).
    omega: [f64; 3],
    /// Filtered whoop motor throttle `[0, 1]` (40 ms motor lag).
    whoop_thr: f64,
    meteor_level: f64,
    meteor_locked: bool,
    pub meteor_wind: bool,
    pub meteor_angle_curve: bool,
    /// Fixed upward camera tilt in degrees for whoop profiles (default 25°).
    whoop_cam_tilt_deg: f64,
    /// Horizontal FOV in degrees for whoop profiles (default 115°).
    whoop_fov_deg: f64,
    /// Last obstacle-free airborne position recorded before any collision.
    last_free: [f64; 3],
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
            world: World::flat(),
            contact_at: None,
            home_hover: false,
            profile: SimProfile::Assisted,
            quat: quat_from_euler(
                osd.map_or(0.0, |o| o.yaw.rem_euclid(360.0)),
                osd.map_or(0.0, |o| o.pitch),
                osd.map_or(0.0, |o| o.roll),
            ),
            omega: [0.0; 3],
            whoop_thr: WHOOP_HOVER_THR,
            meteor_level: 0.,
            meteor_locked: true,
            meteor_wind: false,
            meteor_angle_curve: false,
            whoop_cam_tilt_deg: WHOOP_DEFAULT_TILT_DEG,
            whoop_fov_deg: WHOOP_DEFAULT_FOV_DEG,
            last_free: [0.0, 0.0, START_AGL],
        }
    }

    /// As `new`, flying over `world`: relief under it and trees it cannot go through.
    pub fn with_world(start: &Snapshot, world: &'static World) -> Self {
        let mut sim = Self::new(start);
        sim.world = world;
        let ground = sim.ground();
        sim.pos[2] = if sim.airborne() {
            sim.pos[2].max(ground + 0.5)
        } else {
            ground
        };
        sim
    }

    /// Hovering `START_AGL` over the take-off point, still and facing the track.
    /// Stays frozen (`engaged = false`) until the first real stick movement or accepted
    /// command, while `write()` already exposes this clean 3 m hover to the HUD.
    pub fn hover_at_home(&mut self) {
        self.pos = [0.0, 0.0, self.world.ground_h(0.0, 0.0) + START_AGL];
        self.vel = [0.0; 3];
        self.yaw = START_YAW;
        self.yaw_rate = 0.0;
        self.pitch = 0.0;
        self.roll = 0.0;
        self.quat = quat_from_euler(START_YAW, 0.0, 0.0);
        self.omega = [0.0; 3];
        self.whoop_thr = WHOOP_HOVER_THR;
        self.reset_meteor(true);
        self.phase = Phase::Flying;
        self.reason = Reason::Pilot;
        self.flight_s = 0.0;
        self.flew = true;
        self.engaged = false;
        self.home_hover = true;
        self.contact_at = None;
        self.last_free = self.pos;
    }

    pub fn profile(&self) -> SimProfile {
        self.profile
    }

    pub fn meteor_throttle(&self) -> Option<u8> {
        (self.profile == SimProfile::MeteorElrs).then(|| (self.meteor_level * 100.).round() as u8)
    }

    fn reset_meteor(&mut self, airborne: bool) {
        self.meteor_locked = !airborne;
        self.meteor_level = 0.;
        if airborne {
            // Invert the simulated motor curve only for an explicit airborne reset.
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..32 {
                let mid = (lo + hi) / 2.;
                if lookup_throttle_rc(mid, WHOOP_THR_MID, WHOOP_THR_EXPO) < WHOOP_HOVER_THR {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            self.meteor_level = (lo + hi) / 2.;
        }
    }

    pub fn set_profile(&mut self, profile: SimProfile) {
        self.profile = profile;
        self.reset_meteor(self.airborne());
        self.quat = quat_from_euler(self.yaw, self.pitch, self.roll);
        self.omega = [0.0; 3];
        self.whoop_thr = WHOOP_HOVER_THR;
    }

    pub fn whoop_cam_tilt(&self) -> f64 {
        self.whoop_cam_tilt_deg
    }

    pub fn set_whoop_cam_tilt(&mut self, deg: f64) {
        self.whoop_cam_tilt_deg = deg.clamp(0.0, 50.0);
    }

    pub fn whoop_fov(&self) -> f64 {
        self.whoop_fov_deg
    }

    pub fn set_whoop_fov(&mut self, deg: f64) {
        self.whoop_fov_deg = deg.clamp(95.0, 130.0);
    }

    /// True shortly after contacting a tree so the UI can offer «Volver al claro».
    pub fn collided_recently(&self) -> bool {
        self.contact_at.is_some_and(|t| self.time - t < 12.0)
    }

    /// Returns the drone cleanly to the take-off clearing (free of trees, level hover)
    /// while preserving the active simulator profile and camera parameters.
    pub fn return_to_clearing(&mut self) {
        self.pos = [0.0, 0.0, self.world.ground_h(0.0, 0.0) + START_AGL];
        self.vel = [0.0; 3];
        self.yaw = START_YAW;
        self.yaw_rate = 0.0;
        self.pitch = 0.0;
        self.roll = 0.0;
        self.quat = quat_from_euler(START_YAW, 0.0, 0.0);
        self.omega = [0.0; 3];
        self.whoop_thr = WHOOP_HOVER_THR;
        self.reset_meteor(true);
        self.phase = Phase::Flying;
        self.reason = Reason::Pilot;
        self.contact_at = None;
        self.last_free = self.pos;
        self.home_hover = true;
        self.engaged = false;
    }

    fn ground(&self) -> f64 {
        self.world.ground_h(self.pos[0], self.pos[1])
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
                    return Some(Note::warn("No puede despegar · Batería baja"));
                }
                if self.profile == SimProfile::MeteorElrs {
                    self.phase = Phase::Flying;
                    self.whoop_thr = 0.;
                    self.meteor_level = 0.;
                    self.meteor_locked = false;
                    self.ground_s = 0.;
                } else {
                    self.phase = Phase::TakingOff;
                }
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
                    "No puede volver a casa · Aún no tiene punto de casa",
                ));
            }
            Command::GoHome if matches!(self.phase, Phase::Flying | Phase::Landing) => {
                // Close to home it comes back at the height it has; farther, at 30 m, but
                // never above the geofence height (as DJI caps it at the altitude limit).
                let far = self.pos[0].hypot(self.pos[1]) > 15.0;
                let fence = cfg.geofence_alt_m.clamp(10.0, 120.0);
                self.rth_alt = if self.pos[2] > fence {
                    fence
                } else if far {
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
        let max_h = if self.profile.is_whoop() { 0.001 } else { 0.02 };
        while left > 1e-9 {
            let h = left.min(max_h);
            if self.profile.is_whoop() {
                self.substep_whoop(h, input, cfg, &mut notes);
            } else {
                self.substep(h, input, cfg, &mut notes);
            }
            left -= h;
        }
        notes
    }

    /// 1 ms 6-DOF quaternion physics for the BetaFPV Meteor75 Pro P1 / HD whoop profile.
    /// Angle mode provides assisted hover throttle (~35 % at centre) and 60° tilt limit;
    /// Acro mode uses pure Betaflight 4.5 ACTUAL rates.
    fn substep_whoop(&mut self, h: f64, i: &SimInput, cfg: &SimConfig, notes: &mut Vec<Note>) {
        self.time += h;
        self.session_s += h;
        if self.phase == Phase::Landed {
            self.vel = [0.0; 3];
            self.omega = [0.0; 3];
            self.yaw_rate = 0.0;
            self.pitch = 0.0;
            self.roll = 0.0;
            self.quat = quat_from_euler(self.yaw, 0.0, 0.0);
            self.whoop_thr = 0.0;
            self.pos[2] = self.ground();
            return;
        }
        self.flight_s += h;
        self.safety(cfg, i, notes);
        let agl = self.pos[2] - self.ground();
        // Auto-land / ForceLand / TakingOff reuse clean vertical guidance while upright.
        if matches!(
            self.phase,
            Phase::TakingOff | Phase::Landing | Phase::ForceLanding | Phase::GoingHome
        ) {
            self.substep_whoop_auto(h, agl, i, cfg, notes);
            return;
        }

        let manual = self.profile == SimProfile::MeteorElrs;
        if manual {
            if i.throttle <= -1. || !i.throttle.is_finite() {
                self.meteor_level = 0.;
                self.meteor_locked = true;
            } else if !self.meteor_locked {
                self.meteor_level =
                    crate::drivers::crsf::progressive_level(self.meteor_level, i.throttle, h);
            }
            self.channels[2] = crate::flight::axis(2. * self.meteor_level - 1.);
        }
        // A locked minimum must survive spring return until a fresh start.
        if agl <= 0.05
            && (if manual {
                self.meteor_locked
            } else {
                i.throttle < -0.6
            })
        {
            self.ground_s += h;
            if self.ground_s >= 1.0 {
                self.touch_down(notes);
                return;
            }
        } else {
            self.ground_s = 0.0;
        }

        let sp_roll = actual_rate_deg_s(i.roll, WHOOP_RC_RATE, WHOOP_EXPO, WHOOP_SRATE_RP);
        let sp_pitch = actual_rate_deg_s(i.pitch, WHOOP_RC_RATE, WHOOP_EXPO, WHOOP_SRATE_RP);
        let sp_yaw = actual_rate_deg_s(i.yaw, WHOOP_RC_RATE, WHOOP_EXPO, WHOOP_SRATE_YAW);

        let (omega_roll_deg, omega_pitch_deg, omega_yaw_deg) = match self.profile {
            SimProfile::WhoopAngle | SimProfile::MeteorElrs => {
                let (_, cur_pitch, cur_roll) = euler_from_quat(self.quat);
                // Betaflight 4.5 Angle: angleTarget = angle_limit * setpoint / maxRate.
                let max_r = WHOOP_SRATE_RP * 10.0;
                let target_roll = WHOOP_ANGLE_LIMIT_DEG * (sp_roll / max_r);
                let target_pitch = -WHOOP_ANGLE_LIMIT_DEG * (sp_pitch / max_r);
                let p_gain = WHOOP_ANGLE_P_GAIN / 10.0; // 5.0 s^-1
                let wr = ((target_roll - cur_roll) * p_gain).clamp(-max_r, max_r);
                let wp = ((target_pitch - cur_pitch) * p_gain).clamp(-max_r, max_r);
                (wr, wp, sp_yaw)
            }
            SimProfile::WhoopAcro => (sp_roll, -sp_pitch, sp_yaw),
            SimProfile::Assisted => unreachable!(),
        };

        // First-order gyro/PID angular rate tracking (tau ≈ 20 ms).
        let target_omega = [
            omega_pitch_deg.to_radians(), // +X_b: nose up
            omega_roll_deg.to_radians(),  // +Y_b: right wing down
            -omega_yaw_deg.to_radians(),  // +Z_b: CCW (+yaw is clockwise)
        ];
        let k_rate = (h / WHOOP_RATE_TAU_S).min(1.0);
        for a in 0..3 {
            self.omega[a] += (target_omega[a] - self.omega[a]) * k_rate;
        }
        // Quaternion integration: dq = 0.5 * q * [0, wx, wy, wz] * h.
        let dq = quat_mul(
            self.quat,
            [0.0, self.omega[0], self.omega[1], self.omega[2]],
        );
        for k in 0..4 {
            self.quat[k] += 0.5 * dq[k] * h;
        }
        self.quat = quat_norm(self.quat);
        let (yaw, pitch, roll) = euler_from_quat(self.quat);
        self.yaw = yaw;
        self.pitch = pitch;
        self.roll = roll;
        self.yaw_rate = -self.omega[2].to_degrees();

        let bu = quat_rot(self.quat, [0.0, 0.0, 1.0]);
        let thr_cmd = match self.profile {
            SimProfile::WhoopAngle => {
                // Assisted hover throttle for spring-centred sticks: centre = hover (~35 %).
                let target_vz = i.throttle * 4.0;
                let az = (target_vz - self.vel[2]) * 3.5;
                let tilt_comp = 1.0 / bu[2].max(0.45);
                let desired_norm =
                    (((G + az) * tilt_comp) / (G * WHOOP_TWR)).clamp(WHOOP_IDLE, 1.0);
                // Invert `whoop_thrust_norm(u)` smoothly around WHOOP_HOVER_THR.
                let y = ((desired_norm - WHOOP_IDLE) / (1.0 - WHOOP_IDLE)).clamp(0.0, 1.0);
                // Solve 0.65*u^2 + 0.35*u - y = 0 for u >= 0.
                ((-0.35 + (0.35 * 0.35 + 4.0 * 0.65 * y).sqrt()) / (2.0 * 0.65)).clamp(0.0, 1.0)
            }
            SimProfile::MeteorElrs => {
                lookup_throttle_rc(self.meteor_level, WHOOP_THR_MID, WHOOP_THR_EXPO)
            }
            SimProfile::WhoopAcro => {
                let raw_u = ((i.throttle + 1.0) * 0.5).clamp(0.0, 1.0);
                lookup_throttle_rc(raw_u, WHOOP_THR_MID, WHOOP_THR_EXPO)
            }
            SimProfile::Assisted => unreachable!(),
        };
        let k_mot = (h / WHOOP_MOTOR_TAU_S).min(1.0);
        self.whoop_thr += (thr_cmd - self.whoop_thr) * k_mot;

        let thrust = G * WHOOP_TWR * whoop_thrust_norm(self.whoop_thr);
        let wind = self.wind();
        let air = [
            self.vel[0] - wind[0] * 0.35,
            self.vel[1] - wind[1] * 0.35,
            self.vel[2],
        ];
        let air_speed = (air[0] * air[0] + air[1] * air[1] + air[2] * air[2]).sqrt();
        let drag_k = WHOOP_DRAG_LIN + WHOOP_DRAG_QUAD * air_speed;
        let acc = [
            thrust * bu[0] - drag_k * air[0],
            thrust * bu[1] - drag_k * air[1],
            thrust * bu[2] - G - drag_k * air[2],
        ];
        for k in 0..3 {
            self.vel[k] += acc[k] * h;
        }
        self.advance(h, notes);
        if self.pos[2] >= CEILING {
            self.pos[2] = CEILING;
            self.vel[2] = self.vel[2].min(0.0);
        }
        let ground = self.ground();
        if self.pos[2] <= ground {
            self.pos[2] = ground;
            self.vel[0] *= (1.0 - 6.0 * h).max(0.0);
            self.vel[1] *= (1.0 - 6.0 * h).max(0.0);
            self.vel[2] = self.vel[2].max(0.0);
        }
        // Track last obstacle-free airborne spot (outside tree reach by ≥ 1.5 m).
        if self.pos[2] > ground + 0.8 && self.world.collide(self.pos, DRONE_R + 1.5).is_none() {
            self.last_free = self.pos;
        }
        // Drain the battery so the shared safety rules (battery landing) apply.
        self.soc = (self.soc - h * 100.0 / (ENDURANCE_S * 0.6)).max(0.0);
    }

    fn substep_whoop_auto(
        &mut self,
        h: f64,
        agl: f64,
        i: &SimInput,
        cfg: &SimConfig,
        notes: &mut Vec<Note>,
    ) {
        // Level attitude gently during automated takeoff/landing/RTH.
        self.pitch += -self.pitch * (h / 0.15).min(1.0);
        self.roll += -self.roll * (h / 0.15).min(1.0);
        self.quat = quat_from_euler(self.yaw, self.pitch, self.roll);
        self.omega = [0.0; 3];
        self.whoop_thr = WHOOP_HOVER_THR;
        let mut target = [0.0; 2];
        let mut climb = 0.0;
        let mut turn = 0.0;
        match self.phase {
            Phase::TakingOff => {
                let left = TAKEOFF_ALT - agl;
                climb = (left * 2.5 + 0.15).min(1.5);
                if left <= 0.03 {
                    self.phase = Phase::Flying;
                }
            }
            Phase::Landing => {
                climb = if agl > 3.0 { -2.0 } else { -0.8 };
            }
            Phase::ForceLanding => {
                climb = if agl > 3.0 { -2.5 } else { -1.0 };
            }
            Phase::GoingHome => {
                // The ELRS stick carries the transmitter gain; the other whoops bypass it.
                let manual = self.profile == SimProfile::MeteorElrs;
                let full = if manual { self.gain(cfg) } else { 1.0 };
                if takes_over(i, full) {
                    self.phase = Phase::Flying;
                    // The pilot gets the aircraft hovering, not with the gas it left with.
                    if manual {
                        self.reset_meteor(true);
                    }
                    notes.push(Note::info("Vuelta a casa cancelada"));
                    return;
                }
                (target, climb, turn) = self.homing();
                let at_home = self.pos[0].hypot(self.pos[1]) < 0.8;
                if at_home && self.vel[0].hypot(self.vel[1]) < 0.6 {
                    self.start_landing(Reason::Home);
                    notes.push(Note::info("En casa · Aterrizando"));
                }
            }
            _ => {}
        }
        self.integrate(h, target, climb, turn, notes);
        self.quat = quat_from_euler(self.yaw, self.pitch, self.roll);
    }

    fn substep(&mut self, h: f64, i: &SimInput, cfg: &SimConfig, notes: &mut Vec<Note>) {
        self.time += h;
        self.session_s += h;
        if self.phase == Phase::Landed {
            self.vel = [0.0; 3];
            self.yaw_rate = 0.0;
            self.pitch = 0.0;
            self.roll = 0.0;
            self.pos[2] = self.ground();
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
        // Height over the ground under it: what the landing rules look at.
        let agl = self.pos[2] - self.ground();
        match self.phase {
            Phase::Landed => return,
            Phase::TakingOff => {
                // Slows down on the way up so it settles at the take-off height.
                let left = TAKEOFF_ALT - agl;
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
                if agl < 2.0 {
                    climb = climb.max(-0.8); // landing protection near the ground
                }
                // On the ground, throttle held down for a second stops the motors.
                if agl <= 0.02 && thr < -0.6 {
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
                climb = if agl > 3.0 { -2.0 } else { -0.8 };
            }
            Phase::ForceLanding => climb = if agl > 3.0 { -2.5 } else { -1.0 },
            Phase::GoingHome => {
                if takes_over(i, self.gain(cfg)) {
                    self.phase = Phase::Flying;
                    notes.push(Note::info("Vuelta a casa cancelada"));
                } else {
                    (target, climb, turn) = self.homing();
                    let at_home = self.pos[0].hypot(self.pos[1]) < 0.8;
                    if at_home && self.vel[0].hypot(self.vel[1]) < 0.6 {
                        self.start_landing(Reason::Home);
                        notes.push(Note::info("En casa · Aterrizando"));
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
            notes.push(Note::warn("Batería agotada · Aterrizando ya"));
            return;
        }
        let cruising = matches!(self.phase, Phase::Flying | Phase::GoingHome);
        if cruising && self.batt_cancel_soc.is_none() && self.soc <= f64::from(cfg.batt_land_soc) {
            self.start_landing(Reason::Battery);
            notes.push(Note::warn("Aterrizando · Batería baja"));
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
                notes.push(Note::warn("Aterrizando · Fuera de la geocerca"));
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
        let gust = if self.still_air() {
            [0.; 2]
        } else {
            [wind[0] - WIND[0], wind[1] - WIND[1]]
        };
        self.vel[0] += (acc[0] + gust[0] * 0.4) * h;
        self.vel[1] += (acc[1] + gust[1] * 0.4) * h;
        self.vel[2] += ((climb - self.vel[2]) / 0.35).clamp(-5.0, 5.0) * h;
        self.yaw_rate += (turn - self.yaw_rate) * (h / 0.15).min(1.0);
        self.yaw = (self.yaw + self.yaw_rate * h).rem_euclid(360.0);
        self.advance(h, notes);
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
        let ground = self.ground();
        if self.pos[2] <= ground {
            self.pos[2] = ground;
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
        self.quat = quat_from_euler(self.yaw, self.pitch, self.roll);
        if self.pos[2] > ground + 0.8 && self.world.collide(self.pos, DRONE_R + 1.5).is_none() {
            self.last_free = self.pos;
        }
        let speed = self.vel[0].hypot(self.vel[1]);
        let load = 1.0 + 0.03 * speed + 0.08 * self.vel[2].max(0.0) + 0.02 * wind[0].hypot(wind[1]);
        self.soc = (self.soc - h * load * 100.0 / ENDURANCE_S).max(0.0);
    }

    /// Moves by the velocity over `h`, in short hops so no trunk is skipped at full
    /// speed. A tree stops it dead, pushed back out to where it touched.
    fn advance(&mut self, h: f64, notes: &mut Vec<Note>) {
        let mv = [self.vel[0] * h, self.vel[1] * h, self.vel[2] * h];
        let hops = (dot(mv, mv).sqrt() / SWEEP_M).ceil().max(1.0);
        for _ in 0..hops as usize {
            for (p, m) in self.pos.iter_mut().zip(mv) {
                *p += m / hops;
            }
            let Some(hit) = self.world.collide(self.pos, DRONE_R) else {
                continue;
            };
            for k in 0..3 {
                self.pos[k] += hit.push[k];
            }
            self.vel = [0.0; 3];
            if self.contact_at.is_none_or(|t| self.time - t >= 3.0) {
                self.contact_at = Some(self.time);
                notes.push(Note::warn("Contacto con un árbol"));
            }
            break;
        }
    }

    fn touch_down(&mut self, notes: &mut Vec<Note>) {
        self.reset_meteor(false);
        self.phase = Phase::Landed;
        self.reason = Reason::Pilot;
        self.pos[2] = self.ground();
        self.vel = [0.0; 3];
        self.yaw_rate = 0.0;
        self.pitch = 0.0;
        self.roll = 0.0;
        self.ground_s = 0.0;
        notes.push(Note::info("Aterrizado · Motores parados"));
    }

    pub fn still_air(&self) -> bool {
        self.profile == SimProfile::MeteorElrs && !self.meteor_wind
    }

    /// The mean wind plus slow gusts, along and across it.
    fn wind(&self) -> [f64; 2] {
        if self.still_air() {
            return [0.; 2];
        }
        let t = self.time;
        let along = 1.2 * (0.37 * t).sin() + 0.6 * (1.13 * t + 1.0).sin();
        let across = 0.5 * (0.71 * t + 2.0).sin();
        let (de, dn) = (0.940, 0.342);
        [
            WIND[0] + along * de + across * dn,
            WIND[1] + along * dn - across * de,
        ]
    }

    /// Writes the simulated telemetry. Until the pilot engages (or `hover_at_home`
    /// places the drone over the clearing), `s` stays as it was.
    pub fn write(&self, s: &mut Snapshot, cfg: &SimConfig) {
        if !self.engaged && !self.home_hover {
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
        let agl = up - self.ground();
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
        o.on_ground = agl <= 0.05;
        o.in_air = airborne && agl > 0.05;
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
        o.ultrasonic_m = (agl < 8.0).then_some(agl);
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
        // Avoid displaying 00:09 for 10 s after repeated 20 ms integration steps.
        s.flight_time_s = Some((self.flight_s * 1e9).round() / 1e9);
        s.session_age_s = Some(self.session_s);
        s.last_sticks = self.channels;
        s.sport_mode = self.sport;
        s.gain = if self.sport { 1.0 } else { cfg.gain };
        s.landing_active = self.phase == Phase::Landing && self.reason != Reason::Pilot;
        let asked = match self.phase {
            Phase::ForceLanding => self.soc > 3.0,
            phase => phase == Phase::Landing && self.reason == Reason::Pilot,
        };
        s.pilot_descent_age_s = asked.then_some(0.0);
        s.flew_this_session |= self.flew;
        s.pad_connected = true;
        s.takeoff_refusal.clear();
        let ticks = (self.time * 20.0) as u64;
        s.tx_packets = self.base.tx_packets + ticks;
        s.rx_packets = self.base.rx_packets + ticks * 3 / 2;
    }

    pub(crate) fn horizontal_velocity(&self) -> [f64; 2] {
        [self.vel[0], self.vel[1]]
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
            ground: self.ground(),
            quat: self.quat,
            cam_tilt_deg: self.whoop_cam_tilt_deg,
            fov_h_deg: if self.profile.is_whoop() {
                self.whoop_fov_deg
            } else {
                90.0
            },
            profile: self.profile,
        }
    }
}

/// The scripted 30 s of `--demo-bench`, as normalised sticks at `t` seconds: forward
/// from the clearing, a turn to face the track, a sideways pass beside the first hero
/// oak (its trunk crosses the track), a climb over the crowns and a slow turn.
pub fn bench_input(t: f64) -> SimInput {
    // (until, roll, pitch, throttle, yaw)
    const ROUTE: [(f64, f64, f64, f64, f64); 7] = [
        (2.0, 0.0, 0.0, 0.0, 0.0),
        (3.3, 0.0, 0.0, 0.0, -0.45),
        (4.5, 0.0, 0.2, 0.0, 0.0),
        (12.0, 0.25, 0.0, 0.0, 0.0),
        (13.0, 0.0, 0.0, 0.0, 0.0),
        (19.0, 0.0, 0.1, 0.8, 0.0),
        (f64::INFINITY, 0.0, 0.15, 0.0, 0.3),
    ];
    let &(_, roll, pitch, throttle, yaw) = ROUTE
        .iter()
        .find(|r| t < r.0)
        .unwrap_or(&ROUTE[ROUTE.len() - 1]);
    let ch = crate::flight::axis;
    SimInput::from_channels([ch(roll), ch(pitch), ch(throttle), ch(yaw)], 0.0)
}

// ---------------------------------------------------------------------------
// FPV camera
// ---------------------------------------------------------------------------

const HAZE: [f64; 3] = [218.0, 222.0, 222.0];
const ZENITH: [f64; 3] = [46.0, 102.0, 162.0];
const FOG_M: f64 = 420.0;
/// Over the aerial photo the air is clearer: the real landscape reaches further.
const FOG_PHOTO_M: f64 = 1100.0;
/// A glancing pixel is filtered over at most this many times its width.
const ANISO: f64 = 4.0;
/// Radius of the take-off pad, painted over the photo too.
const PAD_R: f64 = 2.3;
const SUN: [f64; 3] = crate::demo_world::SUN;
/// Trees farther than this are left to the photo (the CPU camera's budget).
const TREE_DRAW_M: f64 = 260.0;
/// March one ray in this many (each axis) and refine at the silhouette.
const COARSE: usize = 4;
/// Asphalt road running east-west, north of home.
const ROAD_Y: f64 = 32.0;
/// Field grid, turned 17° so the furrows do not line up with north.
const FIELD_SIN: f64 = 0.292_371_7;
const FIELD_COS: f64 = 0.956_304_8;
const FIELD: [f64; 2] = [52.0, 37.0];
const TREE_GRID: f64 = 6.0;
const TREE_RANGE: f64 = 170.0;

/// Where the FPV camera is and where it looks: position (east, north, up from home),
/// forward, right and up unit vectors. Both cameras, CPU and GPU, start from it.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub pos: [f64; 3],
    pub f: [f64; 3],
    pub r: [f64; 3],
    pub u: [f64; 3],
}

impl View {
    /// Camera orientation: fixed to the body (tilted up by `cam_tilt_deg`, no gimbal)
    /// for whoop profiles, or Neo's stabilised gimbal for the assisted profile.
    pub fn new(p: &Pose) -> Self {
        let pos = [p.e, p.n, p.up.max(p.ground + 0.2) + 0.08];
        if p.profile.is_whoop() {
            let q_cam = quat_mul(quat_norm(p.quat), quat_axis_x(p.cam_tilt_deg.to_radians()));
            return Self {
                pos,
                f: quat_rot(q_cam, [0.0, 1.0, 0.0]),
                r: quat_rot(q_cam, [1.0, 0.0, 0.0]),
                u: quat_rot(q_cam, [0.0, 0.0, 1.0]),
            };
        }
        let wobble = p.shake * 0.25;
        let pitch = (p.gimbal + 0.3 * p.pitch + wobble * (5.1 * p.time).sin()).clamp(-90.0, 30.0);
        let roll = 0.5 * p.roll + wobble * (7.3 * p.time).sin();
        let (sy, cy) = p.yaw.to_radians().sin_cos();
        let (sp, cp) = pitch.to_radians().sin_cos();
        let (sr, cr) = roll.to_radians().sin_cos();
        let r0 = [cy, -sy, 0.0];
        let u0 = [-sy * sp, -cy * sp, cp];
        Self {
            pos,
            f: [sy * cp, cy * cp, sp],
            r: std::array::from_fn(|k| r0[k] * cr - u0[k] * sr),
            u: std::array::from_fn(|k| u0[k] * cr + r0[k] * sr),
        }
    }
}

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
    fn new(p: &Pose, w: u32, h: u32) -> Self {
        let View { pos, f, r, u } = View::new(p);
        Self {
            pos,
            f,
            r,
            u,
            k: 2.0 * p.hfov_tan() / f64::from(w),
            w: f64::from(w),
            h: f64::from(h),
        }
    }

    /// The ray (not normalised) through the centre of pixel (x, y).
    fn ray(&self, x: f64, y: f64) -> [f64; 3] {
        let sx = (x + 0.5 - self.w / 2.0) * self.k;
        let sy = (self.h / 2.0 - y - 0.5) * self.k;
        std::array::from_fn(|i| self.f[i] + self.u[i] * sy + self.r[i] * sx)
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
/// With `world`, the ground has its relief and the trees are drawn solid (trunks as
/// branching cylinders, crowns as overlapping clumps of foliage).
pub fn render(p: &Pose, w: u32, h: u32, photo: Option<&Photo>, world: Option<&World>) -> RgbFrame {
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
    let scene = world.map(|world| {
        let mut sc = Scene {
            world,
            trees: visible_trees(&cam, world),
            slope: world.max_slope() * 1.42 + 0.01,
            range: world.height_range(),
            coarse: Vec::new(),
            coarse_w: w as usize / COARSE + 2,
        };
        sc.coarse = coarse_depths(&cam, &sc, h as usize / COARSE + 2);
        sc
    });
    paint_world(
        &cam,
        p.time,
        photo.as_ref(),
        scene.as_ref(),
        px.data_mut(),
        w as usize,
        h as usize,
    );
    if photo.is_none() && world.is_none() {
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

/// The world the CPU camera draws: relief to march and the trees in sight.
struct Scene<'a> {
    world: &'a World,
    trees: Vec<VisTree>,
    /// Bound on the ground's rise per metre, bilinear diagonals included.
    slope: f64,
    range: (f64, f64),
    /// Ground for every `COARSE`-th ray, row-major. Infinite depth is sky.
    coarse: Vec<GroundHit>,
    coarse_w: usize,
}

type GroundHit = (f64, [f64; 3]);

impl Scene<'_> {
    fn trace(&self, cam: &Camera, d: [f64; 3], from: f64) -> Option<GroundHit> {
        let t = march(self, cam.pos, d, from)?;
        Some((
            t,
            self.world
                .normal(cam.pos[0] + t * d[0], cam.pos[1] + t * d[1]),
        ))
    }

    /// Interpolate reciprocal depth (exact for a plane) and slope within a
    /// small patch of continuous relief. At ridges or the skyline, trace this
    /// pixel independently so the ground cannot bridge the gap.
    fn ground_at(&self, cam: &Camera, x: usize, y: usize, d: [f64; 3]) -> Option<GroundHit> {
        let w = self.coarse_w;
        let i = (y / COARSE) * w + x / COARSE;
        let (a, b, c, e) = (
            self.coarse[i],
            self.coarse[i + 1],
            self.coarse[i + w],
            self.coarse[i + w + 1],
        );
        let near = a.0.min(b.0).min(c.0).min(e.0);
        if !near.is_finite() {
            return if d[2] > 0.02 * d[0].hypot(d[1]) {
                None
            } else {
                self.trace(cam, d, 0.0)
            };
        }
        let far = a.0.max(b.0).max(c.0).max(e.0);
        if near <= 0.0 || far > near * 1.12 {
            return self.trace(cam, d, near * 0.92);
        }
        let u = (x % COARSE) as f64 / COARSE as f64;
        let v = (y % COARSE) as f64 / COARSE as f64;
        let blend = |p, q, r, s| {
            let top = p + u * (q - p);
            let bottom = r + u * (s - r);
            top + v * (bottom - top)
        };
        let depth = 1.0 / blend(1.0 / a.0, 1.0 / b.0, 1.0 / c.0, 1.0 / e.0);
        let normal = std::array::from_fn(|k| blend(a.1[k], b.1[k], c.1[k], e.1[k]));
        Some((depth, normal))
    }
}

/// One branch or leaf cluster, projected once for all scanlines. In its local
/// coordinates the ray intersects a vertical cylinder (stretch = 0) or sphere.
struct VisTree {
    origin: [f64; 3],
    c: f64,
    r2: f64,
    stretch: f64,
    slope: [f64; 2],
    z: f64,
    half_h: f64,
    tint: [f64; 3],
    near: f64,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

/// Sky and ground, one ray per pixel (against the flat plane, or marched over the
/// relief), then the trees with a depth test, in bands of rows.
fn paint_world(
    cam: &Camera,
    time: f64,
    photo: Option<&Placed>,
    scene: Option<&Scene>,
    data: &mut [u8],
    w: usize,
    h: usize,
) {
    let band = h.div_ceil(threads()).max(1);
    std::thread::scope(|s| {
        for (k, rows) in data.chunks_mut(band * w * 4).enumerate() {
            s.spawn(move || paint_rows(cam, time, photo, scene, rows, w, k * band));
        }
    });
}

fn paint_rows(
    cam: &Camera,
    time: f64,
    photo: Option<&Placed>,
    scene: Option<&Scene>,
    rows: &mut [u8],
    w: usize,
    y0: usize,
) {
    let fog = if photo.is_some() { FOG_PHOTO_M } else { FOG_M };
    // Distance along each pixel's ray to what it shows (the trees' depth test).
    let mut depth = vec![f64::INFINITY; w];
    for (dy, line) in rows.chunks_exact_mut(w * 4).enumerate() {
        let y = y0 + dy;
        for x in 0..w {
            let d = cam.ray(x as f64, y as f64);
            let len = dot(d, d).sqrt();
            let hit = match scene {
                Some(sc) => sc.ground_at(cam, x, y, d),
                None => (d[2] < -1e-4 * len).then(|| (-cam.pos[2] / d[2], [0.0, 0.0, 1.0])),
            };
            depth[x] = f64::INFINITY;
            let c = match hit {
                None => sky(d, len, cam.pos, time),
                Some((t, nrm)) => {
                    depth[x] = t;
                    let dist = t * len;
                    let (e, n) = (cam.pos[0] + t * d[0], cam.pos[1] + t * d[1]);
                    let g = match photo {
                        Some(ph) if e.hypot(n) >= PAD_R => {
                            // Ground under the pixel: its width across the ray, longer
                            // along it at a glancing angle.
                            let across = dist * cam.k / len;
                            let facing = (-dot(d, nrm) / len).max(1e-3);
                            photo_ground(ph, e, n, across.max(across / facing / ANISO))
                        }
                        _ => ground(e, n, dist),
                    };
                    // Slopes facing the sun brighter, the others darker; flat stays as is.
                    let lit = (0.55 + 0.45 * dot(nrm, SUN).max(0.0)) / (0.55 + 0.45 * SUN[2]);
                    mix(shade(g, lit - 1.0), HAZE, 1.0 - (-dist / fog).exp())
                }
            };
            line[x * 4..x * 4 + 4].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, 255]);
        }
        if let Some(sc) = scene {
            for v in sc.trees.iter().filter(|v| (v.y0..=v.y1).contains(&y)) {
                for x in v.x0..=v.x1.min(w - 1) {
                    let d = cam.ray(x as f64, y as f64);
                    let Some((t, color)) = v.sample(cam, d, depth[x]) else {
                        continue;
                    };
                    depth[x] = t;
                    let c = mix(color, HAZE, 1.0 - (-t * dot(d, d).sqrt() / FOG_M).exp());
                    line[x * 4..x * 4 + 3].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8]);
                }
            }
        }
    }
}

/// How far along `d` (not normalised) the ray from `o` meets the ground. Steps are as
/// long as the slope bound allows, so no hill is stepped over, but at least 2 % of the
/// way so far (a pixel there is wider than what that could skip); then a few halvings.
fn march(sc: &Scene, o: [f64; 3], d: [f64; 3], from: f64) -> Option<f64> {
    let gap = |t: f64| o[2] + t * d[2] - sc.world.ground_h(o[0] + t * d[0], o[1] + t * d[1]);
    // The fastest the gap to the ground can close, per unit of t.
    let close = sc.slope * d[0].hypot(d[1]) - d[2];
    if close <= 0.0 {
        return None;
    }
    // A start already under the ground was too far: march from the camera instead.
    let (mut t, mut g) = (from, gap(from));
    if g <= 0.0 && from > 0.0 {
        (t, g) = (0.0, gap(0.0));
    }
    if g <= 0.0 {
        return Some(0.0);
    }
    for _ in 0..64 {
        let step = (g / close).max(0.01 + 0.02 * t);
        let next = t + step;
        let gn = gap(next);
        if gn <= 0.0 {
            let (mut lo, mut hi) = (t, next);
            for _ in 0..6 {
                let mid = 0.5 * (lo + hi);
                if gap(mid) > 0.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            return Some(hi);
        }
        (t, g) = (next, gn);
        if g < 0.005 {
            return Some(t);
        }
        // Rising above every hill: it is sky from here on.
        if d[2] >= 0.0 && o[2] + t * d[2] > sc.range.1 {
            return None;
        }
        // Beyond the relief grid the ground is flat at the edge height.
        if t > 1800.0 {
            break;
        }
    }
    if d[2] < -1e-5 {
        let h = sc.world.ground_h(o[0] + t * d[0], o[1] + t * d[1]);
        let rest = (o[2] + t * d[2] - h) / -d[2];
        if rest >= 0.0 {
            return Some(t + rest);
        }
        return Some(t);
    }
    None
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4))
}

/// The march of every `COARSE`-th ray, from the camera, in bands of rows.
fn coarse_depths(cam: &Camera, sc: &Scene, rows: usize) -> Vec<GroundHit> {
    let cw = sc.coarse_w;
    let mut out = vec![(f64::INFINITY, [0.0; 3]); cw * rows];
    let band = rows.div_ceil(threads()).max(1);
    std::thread::scope(|s| {
        for (k, chunk) in out.chunks_mut(band * cw).enumerate() {
            s.spawn(move || {
                for (i, t) in chunk.iter_mut().enumerate() {
                    let (x, y) = (i % cw * COARSE, (k * band + i / cw) * COARSE);
                    let d = cam.ray(x as f64, y as f64);
                    if let Some(hit) = sc.trace(cam, d, 0.0) {
                        *t = hit;
                    }
                }
            });
        }
    });
    out
}

/// Spawn detail in two bands, growing it out of the parent crown rather
/// than swapping the whole silhouette at a fixed distance.
fn visible_trees(cam: &Camera, world: &World) -> Vec<VisTree> {
    let mut parts = Vec::new();
    for t in world.trees_near(cam.pos[0], cam.pos[1], TREE_DRAW_M) {
        let (cz, rz) = t.crown();
        let delta = [t.e - cam.pos[0], t.n - cam.pos[1], t.base + cz - cam.pos[2]];
        let dist = dot(delta, delta).sqrt();
        let r = t.crown_r;
        if dist > TREE_DRAW_M || dot(delta, cam.f) < -t.height - r {
            continue;
        }
        let mut add = |center, radius, height, slope, bark, tint| {
            if let Some(part) = VisTree::project(cam, center, radius, height, slope, bark, tint) {
                parts.push(part);
            }
        };
        let trunk = t.trunk_r();
        let z = t.base + cz;
        let bark_tint = [84.0, 62.0, 45.0];
        if trunk > 0.0 {
            add(
                [t.e, t.n, t.base + cz * 0.5 - 0.1],
                trunk,
                cz * 0.5 + 0.1,
                [0.0; 2],
                true,
                bark_tint,
            );
        }
        let base = match t.kind {
            demo_world::Kind::Encina => [84.0, 98.0, 48.0],
            demo_world::Kind::Pino => [54.0, 81.0, 53.0],
            demo_world::Kind::Matorral => [112.0, 112.0, 60.0],
        };
        let rand = |i| unit(hash(i, i64::from(t.seed)));
        let tint = shade(base, 0.26 * (rand(0) - 0.5));
        let detail = 1.0 - smoothstep(48.0, 92.0, dist);
        let fine = 1.0 - smoothstep(18.0, 36.0, dist);
        let core_h = if trunk == 0.0 {
            rz
        } else {
            rz * (1.0 - 0.20 * detail)
        };
        let center_z = if trunk == 0.0 {
            z
        } else {
            z + 0.12 * rz * detail
        };
        add(
            [t.e, t.n, center_z],
            r * (1.0 - 0.34 * detail),
            core_h,
            [0.0; 2],
            false,
            tint,
        );
        if detail == 0.0 {
            continue;
        }
        let turn = std::f64::consts::TAU * rand(1);
        for i in 0..6 {
            let angle = turn + i as f64 * std::f64::consts::TAU / 6.0 + 0.38 * rand(10 + i);
            let (sy, sx) = angle.sin_cos();
            let reach = r * detail * (0.53 + 0.12 * rand(20 + i));
            let (x, y) = (reach * sx, reach * sy);
            let h = z + rz * detail * (0.52 * rand(30 + i) - 0.34);
            let radius = r * (0.37 + 0.13 * rand(40 + i));
            let size_z = rz * (0.46 + 0.24 * rand(50 + i));
            let color = shade(tint, 0.26 * (rand(60 + i) - 0.5));
            add(
                [t.e + x, t.n + y, h],
                radius,
                size_z,
                [0.0; 2],
                false,
                color,
            );
            if fine > 0.0 {
                // Outlying sprays, varied in height and separated by glimpses of sky.
                let side = (rand(70 + i) - 0.5) * radius;
                add(
                    [
                        t.e + x + 0.47 * radius * sx - side * sy,
                        t.n + y + 0.47 * radius * sy + side * sx,
                        h + (1.6 * rand(80 + i) - 0.9) * size_z,
                    ],
                    radius * 0.55 * fine,
                    size_z * 0.52 * fine,
                    [0.0; 2],
                    false,
                    color,
                );
            }
            if trunk > 0.0 {
                // The fork starts below the canopy and ends inside this particular cluster.
                let start = t.base + cz - rz * (1.04 + 0.23 * rand(90 + i));
                let rise = h - start;
                add(
                    [t.e + x * 0.5, t.n + y * 0.5, start + rise * 0.5],
                    trunk * (0.40 + 0.20 * rand(100 + i)) * detail,
                    rise * 0.5,
                    [x / rise, y / rise],
                    true,
                    bark_tint,
                );
            }
        }
    }
    // A front-to-back depth test skips the expensive leaf shader behind opaque pixels.
    parts.sort_unstable_by(|a, b| a.near.total_cmp(&b.near));
    parts
}

impl VisTree {
    fn project(
        cam: &Camera,
        center: [f64; 3],
        radius: f64,
        half_h: f64,
        slope: [f64; 2],
        bark: bool,
        tint: [f64; 3],
    ) -> Option<Self> {
        if radius < 0.004 || half_h < 0.004 {
            return None;
        }
        // Reject parts outside the frustum before projecting the corners.
        // A tree beside the camera can straddle the near plane while lying
        // completely off screen. Such a part must not cost a full-screen pass.
        let delta = std::array::from_fn(|i| center[i] - cam.pos[i]);
        let depth = dot(delta, cam.f);
        let extent = |axis: [f64; 3]| {
            radius * (axis[0].abs() + axis[1].abs())
                + half_h * (axis[2] + slope[0] * axis[0] + slope[1] * axis[1]).abs()
        };
        let far = depth + extent(cam.f);
        if far < 0.5
            || dot(delta, cam.r).abs() > far * cam.k * cam.w * 0.5 + extent(cam.r)
            || dot(delta, cam.u).abs() > far * cam.k * cam.h * 0.5 + extent(cam.u)
        {
            return None;
        }
        let mut bounds = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
        let mut count = 0;
        for i in 0..8 {
            let dz = if i & 4 == 0 { -half_h } else { half_h };
            let corner = [
                center[0] + slope[0] * dz + if i & 1 == 0 { -radius } else { radius },
                center[1] + slope[1] * dz + if i & 2 == 0 { -radius } else { radius },
                center[2] + dz,
            ];
            if let Some((x, y, _)) = cam.project(corner) {
                count += 1;
                bounds[0] = bounds[0].min(f64::from(x));
                bounds[1] = bounds[1].max(f64::from(x));
                bounds[2] = bounds[2].min(f64::from(y));
                bounds[3] = bounds[3].max(f64::from(y));
            }
        }
        if count == 0 {
            return None;
        }
        let [x0, x1, y0, y1] = if count == 8 {
            bounds
        } else {
            [0.0, cam.w, 0.0, cam.h]
        };
        if x1 < 0.0 || y1 < 0.0 || x0 > cam.w || y0 > cam.h {
            return None;
        }
        let stretch = if bark { 0.0 } else { radius / half_h };
        let z = center[2] - cam.pos[2];
        let origin = [
            cam.pos[0] - center[0] + slope[0] * z,
            cam.pos[1] - center[1] + slope[1] * z,
            -z * stretch,
        ];
        let r2 = radius * radius;
        let c = dot(origin, origin) - r2;
        Some(Self {
            origin,
            c,
            r2,
            stretch,
            slope,
            z,
            half_h,
            tint,
            near: depth - radius,
            x0: x0 as usize,
            x1: x1.ceil().min(cam.w - 1.0) as usize,
            y0: y0 as usize,
            y1: y1.ceil().min(cam.h - 1.0) as usize,
        })
    }

    fn sample(&self, cam: &Camera, d: [f64; 3], depth: f64) -> Option<(f64, [f64; 3])> {
        let dir = [
            d[0] - self.slope[0] * d[2],
            d[1] - self.slope[1] * d[2],
            d[2] * self.stretch,
        ];
        let b = dot(self.origin, dir);
        if b >= 0.0 || self.c <= 0.0 {
            return None;
        }
        let a = dot(dir, dir);
        let disc = b * b - a * self.c;
        if disc <= 0.0 || a < 1e-12 {
            return None;
        }
        let t = (-b - disc.sqrt()) / a;
        if t >= depth || (t * d[2] - self.z).abs() > self.half_h {
            return None;
        }
        let q = [
            self.origin[0] + t * dir[0],
            self.origin[1] + t * dir[1],
            self.origin[2] + t * dir[2],
        ];
        let n = [
            q[0],
            q[1],
            q[2] * self.stretch - self.slope[0] * q[0] - self.slope[1] * q[1],
        ];
        let sun = dot(n, SUN) / dot(n, n).sqrt();
        let [x, y, z] = std::array::from_fn(|i| cam.pos[i] + t * d[i]);
        if self.stretch == 0.0 {
            let ridge = value_noise(18.0 * x + 24.0 * y, z * 3.5) - 0.5;
            let fissure = value_noise(43.0 * x - 32.0 * y, z * 6.0) - 0.5;
            return Some((
                t,
                shade(
                    self.tint,
                    0.52 * sun.max(0.0) - 0.25 + 0.45 * ridge + 0.30 * fissure,
                ),
            ));
        }
        // All texture coordinates are anchored in the scene. The coarse pattern
        // breaks the outline; the finest layer fades out before it can shimmer.
        let u = x + 0.53 * y + 0.34 * z;
        let v = z + 0.62 * y - 0.32 * x;
        let patch = value_noise(u * 2.35, v * 2.65) - 0.5;
        let tuft = value_noise((x + z) * 6.5, (y - z) * 6.5) - 0.5;
        let foot = t * cam.k;
        let leaf = if foot < 0.085 {
            // Blend adjacent slices of a 3D field. A single projected texture
            // stretches into streaks where a clump curves away from the camera.
            let layer = z * 17.0;
            let slice = layer.floor();
            let at = |i| value_noise(x * 18.0 + i * 31.0, y * 22.0 - i * 17.0);
            let a = at(slice);
            let b = at(slice + 1.0);
            let noise = a + (b - a) * smoothstep(0.0, 1.0, layer - slice);
            (noise - 0.5) * (1.0 - smoothstep(0.018, 0.085, foot))
        } else {
            0.0
        };
        let edge = disc / (a * self.r2);
        let texture = 0.55 * patch + 0.68 * tuft + 0.80 * leaf;
        if edge < 0.22 - texture * 0.86 {
            return None;
        }
        let lit = (0.22 + 0.73 * sun + texture * 0.66).clamp(0.0, 1.0);
        let light = 0.48 + 0.89 * lit + 0.42 * texture;
        let color = [
            self.tint[0] * light * (0.83 + 0.35 * lit),
            self.tint[1] * light,
            self.tint[2] * light * (1.36 - 0.48 * lit),
        ];
        Some((t, color))
    }
}

/// Keep the aerial photo's trails and shadows. Add rough dry pasture and flecks
/// of straw only where a projected pixel resolves them.
fn photo_ground(ph: &Placed, e: f64, n: f64, foot: f64) -> [f64; 3] {
    let c = ph.ground(e, n, foot);
    let zoom = 1.0 - smoothstep(0.018, ph.finest_m(), foot);
    if zoom <= 0.0 {
        return c;
    }
    let patch = value_noise(e * 2.1, n * 2.1) - 0.5;
    let grain = value_noise((e + n) * 8.5, (n - e) * 11.5) - 0.5;
    let straw = if foot < 0.075 {
        (value_noise(e * 34.0 + n * 12.0, n * 21.0 - e * 8.0) - 0.5)
            * (1.0 - smoothstep(0.018, 0.075, foot))
    } else {
        0.0
    };
    let pasture = 1.0 - smoothstep(172.0, 217.0, c[1]);
    let light = (0.16 * patch + 0.23 * grain + 0.33 * straw) * (0.45 + 0.55 * pasture);
    let warm = (0.025 + 0.09 * patch) * pasture;
    [
        c[0] * (1.0 + zoom * (light + warm)),
        c[1] * (1.0 + zoom * light),
        c[2] * (1.0 + zoom * (light - warm * 1.65)),
    ]
}

fn sky(d: [f64; 3], len: f64, pos: [f64; 3], time: f64) -> [f64; 3] {
    let el = (d[2] / len).max(0.0);
    let mut c = mix(HAZE, ZENITH, el.sqrt());
    // Broad soft-edged cloud banks. Fade toward the horizon instead of
    // projecting a stack of narrow white streaks at grazing incidence.
    if el > 0.04 {
        let t = 700.0 / d[2];
        let x = (pos[0] + t * d[0] + time * 3.0) / 650.0;
        let y = (pos[1] + t * d[1] + time) / 650.0;
        let cloud = 0.57 * value_noise(x, y)
            + 0.28 * value_noise(2.4 * x + 1.6 * y, 2.4 * y - 1.6 * x)
            + 0.15 * value_noise(x * 7.5, y * 7.5);
        let cover = smoothstep(0.47, 0.77, cloud) * smoothstep(0.04, 0.32, el);
        c = mix(c, [248.0, 244.0, 233.0], cover * 0.71);
    }
    let s = (dot(d, SUN) / len).max(0.0);
    let glow = s.powi(128) * 0.93 + s.powi(8) * 0.24;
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
    pub fn start(
        pose: Arc<Mutex<Pose>>,
        worker: Arc<VideoWorker>,
        size: (u32, u32),
        world: Option<&'static World>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::Builder::new()
            .name("cometa-demo-fpv".into())
            .spawn(move || {
                let photo = Photo::for_feed(|| flag.load(Ordering::Acquire));
                while !flag.load(Ordering::Acquire) {
                    let t0 = Instant::now();
                    let p = *pose.lock().unwrap_or_else(|e| e.into_inner());
                    let frame = render(&p, size.0, size.1, photo.as_deref(), world);
                    if flag.load(Ordering::Acquire) {
                        break;
                    }
                    *crate::sync::lock(&worker.frame_slot) = Some(frame);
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
        let mut s = landed();
        sim.write(&mut s, &cfg());
        assert!(s.pilot_descent_age_s.is_some(), "the pilot asked for it");
        let notes = fly(&mut sim, 6.0, &SimInput::neutral(), &cfg());
        assert_eq!(sim.phase(), Phase::Landed);
        assert!(notes.contains(&Note::info("Aterrizado · Motores parados")));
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
        assert!(notes.contains(&Note::warn("Aterrizando · Batería baja")));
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
        assert!(!notes.contains(&Note::warn("Aterrizando · Batería baja")));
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
    fn the_sticks_take_the_whoops_back_from_go_home() {
        let c = cfg();
        for profile in [
            SimProfile::MeteorElrs,
            SimProfile::WhoopAngle,
            SimProfile::WhoopAcro,
        ] {
            let mut sim = Sim::new(&demo_snapshot());
            sim.set_profile(profile);
            sim.hover_at_home();
            sim.pos[1] = 25.0;
            sim.command(Command::GoHome, &c);
            let stick = |v| {
                sim_input_for_profile(
                    profile,
                    [0.0, 0.0, 0.0, v],
                    0.0,
                    0.05,
                    2,
                    [false; 4],
                    0.0,
                    c.gain,
                )
            };
            let meteor =
                |v| meteor_input([0.0, 0.0, 0.0, v], 0.05, 2, [false; 4], 0.0, c.gain, false);
            let push = |v| {
                if profile == SimProfile::MeteorElrs {
                    meteor(v)
                } else {
                    stick(v)
                }
            };
            fly(&mut sim, 0.2, &push(0.3), &c);
            assert_eq!(sim.phase(), Phase::GoingHome, "{profile:?}: a light touch");
            let notes = fly(&mut sim, 0.05, &push(1.0), &c);
            assert_eq!(sim.phase(), Phase::Flying, "{profile:?}");
            assert!(notes.contains(&Note::info("Vuelta a casa cancelada")));
            if profile == SimProfile::MeteorElrs {
                assert!(sim.meteor_throttle() > Some(20), "it keeps hovering");
            }
        }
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
        assert!(note.warn && note.text.starts_with("No puede volver a casa"));
        assert_eq!(sim.phase(), Phase::Flying);

        let mut sim = Sim::new(&demo_snapshot());
        let mut c = cfg();
        c.batt_land_soc = 100;
        let notes = fly(&mut sim, 0.1, &sticks(0.0, 0.0, 0.0, 0.1), &c);
        assert!(notes.contains(&Note::warn("Aterrizando · Batería baja")));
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
        assert!(notes.contains(&Note::warn("Aterrizando · Fuera de la geocerca")));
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
        let world = Some(World::bundled());
        let close = Pose {
            up: 3.0,
            yaw: 345.0,
            gimbal: -15.0,
            ..pose
        };
        let runs = [
            ("drawn", None, None, pose),
            ("photo", photo.as_ref(), None, pose),
            ("photo+world", photo.as_ref(), world, pose),
            ("near oaks", photo.as_ref(), world, close),
        ];
        for (name, ph, world, pose) in runs {
            render(&pose, 960, 540, ph, world);
            let t = Instant::now();
            for i in 0..30 {
                let time = f64::from(i) / 30.0;
                render(&Pose { time, ..pose }, 960, 540, ph, world);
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
        let real = render(&pose, 160, 90, Some(&photo), None);
        let away = Pose {
            home: [0.0, 0.0],
            ..pose
        };
        let drawn = render(&away, 160, 90, None, None);
        assert_eq!(render(&away, 160, 90, Some(&photo), None).rgb, drawn.rgb);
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
        let f = render(&down, 160, 90, Some(&photo), None);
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
        let f = render(&pose, 160, 90, None, None);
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
        let f = render(&down, 160, 90, None, None);
        let i = (45 * 160 + 80) * 3;
        assert!(f.rgb[i] > 200, "the H crossbar is under the drone");
    }

    /// Flat ground and only the hero oaks, for the whole test run.
    fn heroes() -> &'static World {
        static W: std::sync::OnceLock<World> = std::sync::OnceLock::new();
        W.get_or_init(crate::demo_world::tests::heroes_only)
    }

    /// Hovering at `agl` over flat ground at (e, n), facing `yaw`.
    fn hovering(world: &'static World, e: f64, n: f64, agl: f64, yaw: f64) -> Sim {
        let mut sim = Sim::with_world(&demo_snapshot(), world);
        sim.hover_at_home();
        sim.pos = [e, n, world.ground_h(e, n) + agl];
        sim.yaw = yaw;
        sim
    }

    #[test]
    fn the_demo_opens_hovering_3_m_over_the_clearing_and_holds_there() {
        let mut sim = Sim::with_world(&demo_snapshot(), World::bundled());
        sim.hover_at_home();
        let p = sim.pose();
        assert!(
            (p.up - p.ground - START_AGL).abs() < 1e-9,
            "{} over {}",
            p.up,
            p.ground
        );
        assert_eq!((p.e, p.n, p.yaw), (0.0, 0.0, START_YAW));
        assert!(!sim.engaged() && sim.phase() == Phase::Flying);
        let mut s = demo_snapshot();
        sim.write(&mut s, &cfg());
        let osd = s.osd.unwrap();
        assert!((osd.height_m - p.up).abs() < 1e-9 && s.speed_ms == Some(0.0));
        assert!(s.dist_home_m.unwrap() < 0.1 && s.flight_time_s == Some(0.0));
        fly(&mut sim, 10.0, &SimInput::neutral(), &cfg());
        let p = sim.pose();
        assert!(p.e.hypot(p.n) < 4.0, "drifted to {:.2}, {:.2}", p.e, p.n);
        assert!((p.up - p.ground - START_AGL).abs() < 0.2);
    }

    #[test]
    fn full_speed_into_a_trunk_stops_against_it_without_tunnelling() {
        let tree = heroes().trees()[0];
        let mut sim = hovering(heroes(), tree.e + 30.0, tree.n, 1.5, 270.0);
        sim.set_sport(true); // 14 m/s at full stick
        let reach = tree.trunk_r() + DRONE_R;
        let mut notes = Vec::new();
        // 30 m at up to 14 m/s, then two seconds pressing against it.
        for _ in 0..100 {
            notes.extend(sim.step(0.05, &sticks(0.0, 1.0, 0.0, 0.0), &cfg()));
            let off = (sim.pos[0] - tree.e).hypot(sim.pos[1] - tree.n);
            assert!(off >= reach - 1e-6, "inside the trunk: {off}");
            assert!(sim.pos[0] > tree.e, "came out the far side");
        }
        assert!(
            sim.pos[0] < tree.e + reach + 0.05,
            "against it: {}",
            sim.pos[0]
        );
        assert!(sim.vel[0].hypot(sim.vel[1]) < 0.5, "stopped against it");
        assert!(notes.contains(&Note::warn("Contacto con un árbol")));
    }

    #[test]
    fn a_sideways_pass_at_trunk_height_is_blocked_by_the_hero_oak() {
        let tree = heroes().trees()[0];
        // Facing west, rolling right: sliding north straight at the trunk.
        let mut sim = hovering(heroes(), tree.e, tree.n - 8.0, 1.5, 270.0);
        let reach = tree.trunk_r() + DRONE_R;
        let mut top: f64 = f64::MIN;
        for _ in 0..80 {
            sim.step(0.05, &sticks(1.0, 0.0, 0.0, 0.0), &cfg());
            top = top.max(sim.pos[1]);
            let off = (sim.pos[0] - tree.e).hypot(sim.pos[1] - tree.n);
            assert!(off >= reach - 1e-6, "inside the trunk: {off}");
        }
        assert!(top < tree.n, "slipped past the trunk: {top}");
        // A metre and a half up it passes under the crown, beside the trunk.
        let mut sim = hovering(heroes(), tree.e + 1.5, tree.n - 8.0, 1.5, 270.0);
        fly(&mut sim, 8.0, &sticks(1.0, 0.0, 0.0, 0.0), &cfg());
        assert!(sim.pos[1] > tree.n + 5.0, "under the crown: {}", sim.pos[1]);
    }

    #[test]
    fn the_crown_stops_a_climb_from_under_it() {
        let tree = heroes().trees()[0];
        let (cz, rz) = tree.crown();
        let mut sim = hovering(heroes(), tree.e + 2.0, tree.n, 1.0, 0.0);
        fly(&mut sim, 3.0, &sticks(0.0, 0.0, 1.0, 0.0), &cfg());
        assert!(sim.pos[2] < tree.base + cz - 0.5 * rz, "{}", sim.pos[2]);
        assert!(sim.pos[2] > tree.base + 1.5, "it did climb: {}", sim.pos[2]);
        assert!(
            heroes().collide(sim.pos, DRONE_R - 1e-6).is_none(),
            "not in the crown"
        );
    }

    #[test]
    fn over_a_hill_the_drone_stays_above_the_ground_and_lands_on_it() {
        static HILL: std::sync::OnceLock<World> = std::sync::OnceLock::new();
        let hill = HILL.get_or_init(|| {
            let bin =
                crate::demo_world::tests::terrain(200.0, 5.0, |_, n| (n / 4.0).clamp(0.0, 12.0));
            World::parse(&bin, "e_m,n_m,height_m,crown_r_m,kind\n").unwrap()
        });
        let mut sim = hovering(hill, 0.0, -10.0, 1.0, 0.0);
        // Low and level into the slope: it meets the ground and stops on it.
        for _ in 0..80 {
            sim.step(0.05, &sticks(0.0, 0.6, 0.0, 0.0), &cfg());
            assert!(sim.pos[2] >= hill.ground_h(sim.pos[0], sim.pos[1]) - 1e-9);
        }
        assert!(sim.pos[1] < 8.0, "stopped at the foot: {}", sim.pos[1]);
        // Climbing as it goes, it gets over.
        for _ in 0..200 {
            sim.step(0.05, &sticks(0.0, 0.6, 1.0, 0.0), &cfg());
            assert!(sim.pos[2] >= hill.ground_h(sim.pos[0], sim.pos[1]) - 1e-9);
        }
        assert!(sim.pos[1] > 50.0, "over the hill: {}", sim.pos[1]);
        sim.command(Command::Land, &cfg());
        fly(&mut sim, 20.0, &SimInput::neutral(), &cfg());
        assert_eq!(sim.phase(), Phase::Landed);
        let p = sim.pose();
        assert!((p.up - 12.0).abs() < 1e-6 && (p.up - p.ground).abs() < 1e-9);
    }

    #[test]
    fn the_same_sticks_fly_the_same_flight() {
        let run = || {
            let mut sim = Sim::with_world(&demo_snapshot(), World::bundled());
            sim.hover_at_home();
            let mut track = Vec::new();
            for k in 0..600 {
                sim.step(0.05, &bench_input(f64::from(k) * 0.05), &cfg());
                track.push(sim.pos);
            }
            track
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn the_bench_route_passes_beside_the_hero_oak_facing_the_track_then_climbs() {
        let tree = heroes().trees()[0];
        let mut sim = Sim::with_world(&demo_snapshot(), heroes());
        sim.hover_at_home();
        let (mut closest, mut beside, mut top) = (f64::MAX, false, 0.0_f64);
        let mut notes = Vec::new();
        for k in 0..600 {
            notes.extend(sim.step(0.05, &bench_input(f64::from(k) * 0.05), &cfg()));
            let off = (sim.pos[0] - tree.e).hypot(sim.pos[1] - tree.n);
            closest = closest.min(off);
            // Level with the trunk, east of it, facing west: the trunk crosses the track.
            let west = (sim.yaw - 270.0).abs() < 25.0;
            beside |= west && (sim.pos[1] - tree.n).abs() < 1.0 && sim.pos[0] > tree.e + 3.0;
            top = top.max(sim.pos[2] - sim.ground());
        }
        assert!(notes.is_empty(), "{notes:?}");
        assert!(beside, "never level with the trunk facing west");
        assert!((3.0..9.0).contains(&closest), "closest {closest:.1} m");
        assert!(top > tree.height + 3.0, "climbed to {top:.1} m");
    }

    #[test]
    fn offscreen_cluster_across_the_near_plane_is_culled() {
        let cam = Camera::new(
            &Pose {
                up: 3.0,
                yaw: 0.0,
                gimbal: 0.0,
                ..Pose::default()
            },
            160,
            90,
        );
        let cluster =
            |x| VisTree::project(&cam, [x, 0.4, 3.0], 1.0, 0.8, [0.0; 2], false, [0.0; 3]);
        assert!(cluster(20.0).is_none());
        assert!(cluster(1.3).is_some());
    }

    #[test]
    fn interpolated_ground_matches_flat_relief_and_refines_a_sky_edge() {
        let cam = Camera::new(
            &Pose {
                up: 5.0,
                yaw: 0.0,
                gimbal: 0.0,
                ..Pose::default()
            },
            160,
            90,
        );
        let mut scene = Scene {
            world: heroes(),
            trees: vec![],
            slope: 0.01,
            range: (0.0, 0.0),
            coarse: vec![],
            coarse_w: 160 / COARSE + 2,
        };
        scene.coarse = coarse_depths(&cam, &scene, 90 / COARSE + 2);
        // Straddle the skyline (44,45) and sample a continuous patch (82).
        for y in [44, 45, 82] {
            let d = cam.ray(81.0, y as f64);
            let hit = scene.ground_at(&cam, 81, y, d);
            if d[2] >= 0.0 {
                assert!(hit.is_none());
            } else {
                let (t, normal) = hit.unwrap();
                assert!((cam.pos[2] + t * d[2]).abs() < 0.01, "y={y} t={t}");
                assert_eq!(normal, [0.0, 0.0, 1.0]);
            }
        }
    }

    #[test]
    fn cpu_canopies_have_depth_and_shed_fine_detail_at_distance() {
        let oak = heroes().trees()[0];
        let camera = |distance| {
            Camera::new(
                &Pose {
                    e: oak.e + distance,
                    n: oak.n,
                    up: oak.crown().0,
                    yaw: 270.0,
                    gimbal: 0.0,
                    ..Pose::default()
                },
                161,
                91,
            )
        };
        let close = camera(13.0);
        let parts = visible_trees(&close, heroes());
        assert!(parts.iter().any(|p| p.slope != [0.0; 2]));
        // A ray between two clusters may miss the leaves. Look across the
        // centre of this crown for actual overlap, then test depth rejection.
        let overlap = (65..=95).any(|x| {
            let d = close.ray(f64::from(x), 45.0);
            let mut hits = parts
                .iter()
                .filter(|p| p.stretch > 0.0)
                .filter_map(|p| p.sample(&close, d, f64::INFINITY).map(|(t, _)| t))
                .collect::<Vec<_>>();
            hits.sort_by(f64::total_cmp);
            hits.len() >= 2
                && hits[0] < hits[1]
                && parts.iter().all(|p| p.sample(&close, d, hits[0]).is_none())
        });
        assert!(overlap);
        let far = visible_trees(&camera(120.0), heroes());
        assert_eq!(
            far.len(),
            2 * heroes().trees().len(),
            "one trunk and crown per distant oak"
        );
        assert!(far.iter().all(|p| p.slope == [0.0; 2]));
    }

    #[test]
    fn the_cpu_camera_draws_the_trunk_in_front_of_it() {
        let tree = heroes().trees()[0];
        let pose = Pose {
            e: tree.e + 5.0,
            n: tree.n,
            up: 1.5,
            yaw: 270.0,
            gimbal: 0.0,
            home: crate::demo::HOME,
            ..Pose::default()
        };
        let photo = Photo::load().expect("bundled photo");
        let with = render(&pose, 160, 90, Some(&photo), Some(heroes()));
        let without = render(&pose, 160, 90, Some(&photo), None);
        let at = |f: &RgbFrame, x: usize, y: usize| {
            let i = (y * 160 + x) * 3;
            [f.rgb[i], f.rgb[i + 1], f.rgb[i + 2]]
        };
        // Straight ahead at eye level: bark, brown and dark, where the photo shows sky.
        let c = at(&with, 80, 45);
        assert!(c[0] > c[2] + 10 && c[0] < 150, "bark: {c:?}");
        assert_ne!(at(&without, 80, 45), c);
        // Above, the crown: green and dark, not sky.
        let c = at(&with, 80, 12);
        assert!(c[1] > c[2] && c[1] < 150, "leaves: {c:?}");
        // Beside the trunk, the same ground with or without the tree.
        let (a, b) = (at(&with, 10, 85), at(&without, 10, 85));
        assert!((0..3).all(|k| a[k].abs_diff(b[k]) <= 4), "{a:?} vs {b:?}");
    }

    #[test]
    fn the_cpu_camera_draws_the_relief() {
        // A ridge 12 m high 40 m north: level eyes at 2 m see it above the horizon.
        let bin = crate::demo_world::tests::terrain(300.0, 5.0, |_, n| {
            12.0 * ((n - 30.0) / 20.0).clamp(0.0, 1.0)
        });
        let ridge = World::parse(&bin, "e_m,n_m,height_m,crown_r_m,kind\n").unwrap();
        let pose = Pose {
            up: 2.0,
            gimbal: 0.0,
            home: crate::demo::HOME,
            ..Pose::default()
        };
        let photo = Photo::load().expect("bundled photo");
        let flat = render(&pose, 160, 90, Some(&photo), None);
        let hill = render(&pose, 160, 90, Some(&photo), Some(&ridge));
        let i = (30 * 160 + 80) * 3;
        let (a, b) = (&flat.rgb[i..i + 3], &hill.rgb[i..i + 3]);
        assert!(a[2] > a[0] + 20, "sky over flat ground: {a:?}");
        assert!(b[2] < b[0] + 20, "ground on the ridge: {b:?}");
    }

    #[test]
    fn whoop_actual_rates_match_betaflight_table() {
        // Betaflight 4.5 ACTUAL table for Meteor75 Pro P1 / HD:
        // rc_rate = 5, expo = 45, srate = 72 (roll/pitch) / 54 (yaw).
        let rp_cases = [(0.25, 35.6), (0.50, 121.8), (0.75, 298.5), (1.00, 720.0)];
        for (s, expected) in rp_cases {
            let r = actual_rate_deg_s(s, WHOOP_RC_RATE, WHOOP_EXPO, WHOOP_SRATE_RP);
            assert!(
                (r - expected).abs() < 0.15,
                "roll/pitch s={s}: got {r:.3}, expected {expected:.1}"
            );
            let neg = actual_rate_deg_s(-s, WHOOP_RC_RATE, WHOOP_EXPO, WHOOP_SRATE_RP);
            assert!((neg + r).abs() < 1e-9, "odd symmetry");
        }
        let yaw_cases = [(0.25, 29.4), (0.50, 95.8), (0.75, 228.4), (1.00, 540.0)];
        for (s, expected) in yaw_cases {
            let r = actual_rate_deg_s(s, WHOOP_RC_RATE, WHOOP_EXPO, WHOOP_SRATE_YAW);
            assert!(
                (r - expected).abs() < 0.15,
                "yaw s={s}: got {r:.3}, expected {expected:.1}"
            );
        }
        assert_eq!(
            actual_rate_deg_s(0.0, WHOOP_RC_RATE, WHOOP_EXPO, WHOOP_SRATE_RP),
            0.0
        );
        // Betaflight throttle curve pivots at thr_mid (45% -> 45%, 50% -> 47.5%).
        assert!((lookup_throttle_rc(0.45, WHOOP_THR_MID, WHOOP_THR_EXPO) - 0.45).abs() < 1e-9);
        assert!((lookup_throttle_rc(0.50, WHOOP_THR_MID, WHOOP_THR_EXPO) - 0.475).abs() < 1e-3);
    }

    #[test]
    fn meteor_tracks_both_elrs_curves_for_every_stick_position() {
        use crate::drivers::crsf::lateral_response;
        for i in -100..=100 {
            let x = f64::from(i) / 100.;
            for angle in [false, true] {
                let input = meteor_input([x, 0., x, -x], 0.2, 2, [false; 4], 0.3, 0.5, angle);
                let expected =
                    |v, progressive| meteor_axis(lateral_response(v, 0.2, 0.5, 0.3, progressive));
                assert_eq!(input.roll, expected(x, angle));
                assert_eq!(input.pitch, expected(-x, angle));
                assert_eq!(input.yaw, expected(x, false));
                assert_eq!(input.throttle, 0.);
                let mode1 = meteor_input([x, -x, x, 0.], 0.2, 1, [true; 4], 0.3, 0.5, angle);
                assert_eq!(mode1.roll, expected(-x, angle));
                assert_eq!(mode1.pitch, expected(x, angle));
                assert_eq!(mode1.yaw, expected(-x, false));
                assert_eq!(mode1.throttle, 0.);
                if i == 50 && !angle {
                    let degrees = actual_rate_deg_s(input.roll, 5., 45., 72.) / 720. * 60.;
                    assert!((degrees - 1.16).abs() < 0.01, "{degrees}");
                }
            }
        }
    }

    #[test]
    fn meteor_manual_start_hold_cut_and_rearm_are_independent_of_refresh() {
        for hz in [30, 60, 120] {
            let mut sim = Sim::new(&landed());
            sim.set_profile(SimProfile::MeteorElrs);
            assert!(sim.command(Command::Takeoff, &cfg()).is_none());
            let neutral = SimInput::neutral();
            fly(&mut sim, 1., &neutral, &cfg());
            assert_eq!(sim.meteor_throttle(), Some(0));
            assert_eq!(sim.pos[2], sim.ground());
            let up = SimInput::from_axes([0., 0., 1., 0.], 0.);
            for _ in 0..hz {
                sim.step(1. / f64::from(hz), &up, &cfg());
            }
            assert_eq!(sim.meteor_throttle(), Some(20));
            fly(&mut sim, 0.5, &neutral, &cfg());
            assert_eq!(sim.meteor_throttle(), Some(20));
            fly(&mut sim, 1., &up, &cfg());
            let height = sim.pos[2];
            fly(&mut sim, 0.25, &neutral, &cfg());
            assert_eq!(sim.meteor_throttle(), Some(40));
            assert!(sim.pos[2] > height);
            let down = meteor_input([0., -0.95, 0., 0.], 0.2, 2, [false; 4], 0.3, 0.5, false);
            sim.step(0.01, &down, &cfg());
            fly(&mut sim, 0.2, &up, &cfg());
            assert_eq!(sim.meteor_throttle(), Some(0));
            fly(&mut sim, 3., &neutral, &cfg());
            assert_eq!(sim.phase(), Phase::Landed);
            sim.command(Command::Takeoff, &cfg());
            fly(&mut sim, 0.5, &up, &cfg());
            assert_eq!(sim.meteor_throttle(), Some(10));
        }
    }

    #[test]
    fn meteor_still_air_removes_wind_but_does_not_brake_drift() {
        let run = |wind, speed| {
            let mut sim = Sim::new(&demo_snapshot());
            sim.set_profile(SimProfile::MeteorElrs);
            sim.hover_at_home();
            sim.meteor_wind = wind;
            sim.engaged = true;
            sim.vel[0] = speed;
            fly(&mut sim, 5., &SimInput::neutral(), &cfg());
            sim.pos[0].hypot(sim.pos[1])
        };
        assert!(run(false, 0.) < 1e-6);
        assert!(run(false, 0.5) > 1.);
        assert!(run(true, 0.) > 3.);
    }

    #[test]
    fn whoop_profile_does_not_apply_expo_twice() {
        let raw = [0.5, 0.5, 0.5, 0.5];
        for profile in [SimProfile::WhoopAngle, SimProfile::WhoopAcro] {
            let a = sim_input_for_profile(profile, raw, 0.0, 0.0, 2, [false; 4], 0.0, 1.0);
            let b = sim_input_for_profile(profile, raw, 0.0, 0.0, 2, [false; 4], 0.8, 0.3);
            assert!((a.roll - 0.5).abs() < 1e-9);
            assert_eq!(
                (a.roll, a.pitch, a.throttle, a.yaw),
                (b.roll, b.pitch, b.throttle, b.yaw),
                "{profile:?} must bypass stage-2 expo and gain"
            );
        }
        // Assisted profile DOES apply stage-2 expo and gain.
        let lin =
            sim_input_for_profile(SimProfile::Assisted, raw, 0.0, 0.0, 2, [false; 4], 0.0, 1.0);
        let soft =
            sim_input_for_profile(SimProfile::Assisted, raw, 0.0, 0.0, 2, [false; 4], 0.6, 0.5);
        assert!(soft.roll < lin.roll * 0.5);
    }

    #[test]
    fn whoop_respects_mode1_inversion_angle_limit_and_fixed_camera() {
        // Mode 1: lx controls roll, ry controls throttle.
        let mut sim = Sim::with_world(&demo_snapshot(), heroes());
        sim.hover_at_home();
        sim.set_profile(SimProfile::WhoopAngle);
        let inp_m1 = sim_input_for_profile(
            SimProfile::WhoopAngle,
            [1.0, 0.0, 0.0, 0.0], // lx = +1 -> full right roll in Mode 1
            0.0,
            0.0,
            1,
            [false; 4],
            0.5,
            0.4,
        );
        fly(&mut sim, 0.8, &inp_m1, &cfg());
        let p = sim.pose();
        assert!(
            p.roll > 35.0 && p.roll <= WHOOP_ANGLE_LIMIT_DEG + 1.0,
            "Mode 1 lx banks right up to 60° limit, got {:.1}°",
            p.roll
        );
        // Fixed body camera tilts with the drone (no gimbal stabilisation).
        let v = View::new(&p);
        assert!(
            v.r[2] < -0.5,
            "body-fixed camera rolls with drone: {:?}",
            v.r
        );
        assert!(p.fov_h_deg >= 110.0, "wide FPV FOV: {}", p.fov_h_deg);

        // Inverted roll in Mode 1 banks left instead of right.
        let mut sim_inv = Sim::with_world(&demo_snapshot(), heroes());
        sim_inv.hover_at_home();
        sim_inv.set_profile(SimProfile::WhoopAngle);
        let inp_inv = sim_input_for_profile(
            SimProfile::WhoopAngle,
            [1.0, 0.0, 0.0, 0.0],
            0.0,
            0.0,
            1,
            [false, false, false, true], // invert roll
            0.5,
            0.4,
        );
        fly(&mut sim_inv, 0.8, &inp_inv, &cfg());
        assert!(
            sim_inv.pose().roll < -35.0,
            "inverted roll in Mode 1 banks left, got {:.1}°",
            sim_inv.pose().roll
        );

        // Acro mode holds roll angle after stick release (pure rate mode).
        let mut acro = Sim::with_world(&demo_snapshot(), heroes());
        acro.hover_at_home();
        acro.set_profile(SimProfile::WhoopAcro);
        let roll_cmd = sim_input_for_profile(
            SimProfile::WhoopAcro,
            [0.0, 0.0, 0.5, 0.0], // Mode 2 rx=0.5 -> ~121.8 °/s roll
            0.0,
            0.0,
            2,
            [false; 4],
            0.0,
            1.0,
        );
        fly(&mut acro, 0.25, &roll_cmd, &cfg());
        let bank_after_cmd = acro.pose().roll;
        assert!(
            bank_after_cmd > 20.0,
            "rolled in acro: {bank_after_cmd:.1}°"
        );
        fly(&mut acro, 0.3, &SimInput::neutral(), &cfg());
        assert!(
            (acro.pose().roll - bank_after_cmd).abs() < 8.0,
            "acro holds bank after stick release: {bank_after_cmd:.1}° -> {:.1}°",
            acro.pose().roll
        );
    }

    #[test]
    fn collision_and_return_to_clearing_restores_clean_hover() {
        let tree = heroes().trees()[0];
        let mut sim = hovering(heroes(), tree.e + 12.0, tree.n, 1.5, 270.0);
        sim.set_profile(SimProfile::WhoopAngle);
        let forward = sim_input_for_profile(
            SimProfile::WhoopAngle,
            [0.0, 0.0, 0.0, 0.9], // Mode 2 pitch forward
            0.0,
            0.0,
            2,
            [false; 4],
            0.0,
            1.0,
        );
        let mut notes = Vec::new();
        for _ in 0..80 {
            notes.extend(sim.step(0.05, &forward, &cfg()));
            if sim.collided_recently() {
                break;
            }
        }
        assert!(
            sim.collided_recently(),
            "should detect collision with hero oak"
        );
        assert!(notes.contains(&Note::warn("Contacto con un árbol")));

        sim.return_to_clearing();
        assert!(!sim.collided_recently());
        assert_eq!(sim.phase(), Phase::Flying);
        let p = sim.pose();
        assert!(p.e.abs() < 1e-9 && p.n.abs() < 1e-9);
        assert!((p.up - p.ground - START_AGL).abs() < 1e-9);
        assert!(p.pitch.abs() < 1e-9 && p.roll.abs() < 1e-9);
        assert!(heroes().collide([p.e, p.n, p.up], DRONE_R).is_none());
        assert_eq!(
            sim.profile(),
            SimProfile::WhoopAngle,
            "profile is preserved"
        );
    }
}
