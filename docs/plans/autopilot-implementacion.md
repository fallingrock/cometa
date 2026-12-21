# Autopilot IA Universal — Implementación (fases 0–1 y diseño fase 2)

> **Borrador técnico archivado.** El [plan vigente de Cometa Autopilot](README.md) fija las fases y exige separar la simulación de cualquier salida de vuelo.

> Base: [`2026-12-15-autopilot-final.md`](2026-12-15-autopilot-final.md). Capas:
> **IA → Piloto virtual → Supervisor**, con un **árbitro** como único punto de
> inyección en `Shared`.
> **Nota (plan perfecto):** donde este mapa difiera de
> [`2026-12-15-autopilot-plan-perfecto.md`](2026-12-15-autopilot-plan-perfecto.md)
> manda el plan perfecto, en particular: `MANUAL_CONTROL` corregido (`x=pitch,
> y=roll, z=0..1000, r=yaw`, `target=sysid`), activación con baseline y takeover
> inmediato con histéresis, postura segura por `StickSemantics`, config 2 MSP
> OVERRIDE (sin ARM por MSP) y `RC_CHANNELS` para el takeover físico. Convenciones fijadas:
> - **Marco canónico del piloto:** `axes = [roll, pitch, throttle, yaw]` en
>   `[-1,1]`; `roll+` derecha, `pitch+` adelante, `yaw+` derecha. `throttle` es eje
>   de stick: `0` = centro; fracción de gas `h∈[0,1]` → `throttle_axis(h)=2h−1`.
>   `hover_throttle=0.5` → eje `0` (hover natural Neo/multirrotor).
> - `gimbal` siempre del mando. La IA nunca toca armado, despegue, neutral gate,
>   botones, SEGURO (`dry`), `land_hold`, failsafe de enlace ni `stop()`.
## 1. Árbitro de ejes (Fase 0)
### 1.1 Módulo y `Shared`
Crear `crates/core/src/pilot/{mod.rs,arbiter.rs}` y añadir `pub mod pilot;` en
`crates/core/src/lib.rs`. `Shared` (`drivers/neo.rs:416`) gana:
```rust
pub pilot: crate::pilot::arbiter::PilotArbiter,
```
Los 7 literales de `Shared` se inicializan con `PilotArbiter::default()` o
`PilotArbiter::new(cfg.settings.ai.arbiter_cfg())`: `neo.rs:506` y tests
`4049/4126/4241`, `crsf.rs:167`, `betaflight.rs:402`, `mavlink.rs:330`.
### 1.2 Tipos
```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickFrame { pub axes: [f64;4], pub gimbal: f64, pub at: Instant, pub generation: u64 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source { Manual, Ai, SafePosture, Neutral }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiState { Idle, Active, Takeover, Fault }
#[derive(Clone, Copy, Debug)]
pub struct ManualInput { pub axes: [f64;4], pub gimbal: f64, pub present: bool, pub panic: bool }
#[derive(Clone, Debug)]
pub struct ArbiterConfig {
    pub takeover_stick: f64, pub takeover_hold: Duration, // 0.15; 150 ms
    pub stale_ai: Duration, pub grace: Duration,           // 250 ms; 300 ms
    pub hover_throttle: f64,                               // 0.25..0.75
}
pub struct PilotArbiter { inner: Mutex<ArbiterState>, cfg: RwLock<ArbiterConfig> }
struct ArbiterState {
    state: AiState, ai: Option<StickFrame>, generation: u64,
    stale_since: Option<Instant>, anchor: [f64;4],
    takeover_since: Option<Instant>, last_source: Source,
}
```
`Default`: `Idle`, `takeover_stick=0.15`, `takeover_hold=150 ms`, `stale_ai=250 ms`, `grace=300 ms`, `hover_throttle=0.5`.
### 1.3 API y resolución
```rust
impl PilotArbiter {
    pub fn new(cfg: ArbiterConfig) -> Self;
    pub fn set_config(&self, cfg: ArbiterConfig);
    pub fn state(&self) -> AiState;
    pub fn last_source(&self) -> Source;
    pub fn activate(&self, now: Instant, manual_anchor: [f64;4]); // solo supervisor
    pub fn deactivate(&self, reason: TakeoverReason);
    pub fn force_fault(&self, reason: TakeoverReason);
    pub fn publish_ai(&self, now: Instant, axes: [f64;4], gimbal: f64) -> bool;
    pub fn frame(&self, manual: ManualInput, now: Instant) -> (StickFrame, Source);
}
```
`frame()` bajo el mutex:
1. `Takeover | Fault`: devuelve `Manual` (o `Neutral` si `!present`); no vuelve a
   `Active` sin `activate()` explícito.
2. `Idle`: `Manual`/`Neutral`; sin IA el comportamiento es el actual.
3. `Active`:
   - **Takeover:** `manual.panic` o `|axes[i]−anchor[i]| > takeover_stick`
     sostenido `takeover_hold` → `Takeover`, `ai=None`, devuelve `Manual`. El
     `anchor` (capturado en `activate`) evita que el gas sostenido al activar
     dispare falso takeover.
   - **IA fresca** (`ai.is_some()` y `now−ai.at ≤ stale_ai`): devuelve
     `(frame, Source::Ai)`, ejes clampados a `[-1,1]`; `NaN/inf` → `SafePosture`.
   - **IA caducada:** marca `stale_since`, devuelve `SafePosture`
     (`axes=[0,0,throttle_axis(hover_throttle),0]`, `gimbal=0`). Pasado `grace`
     el supervisor debe salir de `Active`; el árbitro sigue en `SafePosture`
     hasta `deactivate`/`activate` (Betaflight no debe quedarse callado).
4. Actualiza `last_source` y devuelve `StickFrame { at: now, generation }`.
Un solo `Mutex` para estado/frame y `RwLock` solo para config; usar
`crate::sync::lock` para no envenenar si muere un hilo. El driver adquiere el lock
una vez por tick; nunca se retiene mientras se llama al driver.
### 1.4 Tests del árbitro (`pilot::arbiter::tests`)
`manual_wins_when_idle`, `ai_fresh_returns_ai_axes_and_generation`,
`ai_stale_returns_safe_posture_after_250ms` (gas=hover, no −1),
`takeover_by_stick_threshold_and_hold`, `takeover_is_latched`,
`panic_takes_over_immediately`, `anchor_ignores_throttle_held_at_activation`,
`activate_requires_explicit_call_after_stale`, `nan_axes_fall_back_to_safe_posture`,
`grace_does_not_change_source_without_supervisor`.
## 2. Cambios por driver (Fase 0)
Regla común: cada driver mantiene la lectura manual para botones, neutral,
armado, gimbal y takeover; solo sustituye los ejes de vuelo cuando el árbitro
devuelve `Ai` o `SafePosture`. `Manual` ejecuta la rama actual sin cambios. La
salida IA usa ejes canónicos **sin** deadzone, expo, modo ni inversiones del
mando (los límites son del piloto virtual/supervisor). `dry` y failsafes mandan
antes.
### 2.1 Neo (`drivers/neo.rs`)
En `compute_controls` (`~2608`), tras el failsafe de enlace y justo antes de
`pilot_channels([lx,ly,rx,ry],...)` (`~2838`):
```rust
let manual = ManualInput { axes: [rx, ry, ly, lx], gimbal: gimbal_v, panic: false,
    present: pad.is_some() || self.sh.keyboard.read() != [0.0;5] };
let (frame, src) = self.sh.pilot.frame(manual, now);
let chans = match src {
    Source::Ai | Source::SafePosture => flight::ai_axes_to_channels(frame.axes),
    _ => pilot_channels([lx,ly,rx,ry], deadzone, control_mode, invert, expo, gain),
};
(chans, gimbal_v)
```
En `flight.rs` añadir `pub fn ai_axes_to_channels(axes:[f64;4])->[u16;4]` =
`[axis(a[0]),axis(a[1]),axis(a[2]),axis(a[3])]` (364..1684). Se preservan:
`MAIN_PANICKED` (neutros=hover), neutral gate, flancos Start/Y/B/Back,
`landing_active` (`THROTTLE_MIN_STICKS`), gimbal del mando, `dry`, failsafe de
enlace, `stop()`/shutdown. IA caducada → `SafePosture` (roll/pitch/yaw centro,
gas hover) con keepalive del motor.
### 2.2 CRSF / ELRS (`drivers/crsf.rs`)
`build_channels` (`~201`) sigue exigiendo `pad` con `slot` activo y
`confirmed`/`ready_to_arm`; añadir parámetro `now: Instant` (bucle `~553` pasa
`now`; tests pasan `Instant::now()`). Tras `*active_slot=Some(pad.slot)` y con
`(throttle,pitch)` ya resueltos por `control_mode`:
```rust
let manual = ManualInput { axes: [pad.rx, pitch, throttle, pad.lx], gimbal: 0.0, present: true, panic: false };
let (frame, src) = shared.pilot.frame(manual, now);
let axes = match src {
    Source::Ai | Source::SafePosture => {
        let mut a = frame.axes; if land_hold { a[2] = -1.0; } a
    }
    _ => {
        let shape = |v:f64| apply_expo(apply_deadzone(v, deadzone)*g, expo);
        let orient = |x:f64,i:usize| if invert[i] {-x} else {x};
        [orient(shape(pad.rx),3), orient(shape(pitch),2),
         if land_hold {-1.0} else {orient(apply_deadzone(throttle,deadzone),0)},
         orient(shape(pad.lx),1)]
    }
};
for (i,a) in axes.iter().enumerate() { ch[i]=crsf::axis_to_channel(*a); }
ch[arm_channel]=crsf::axis_to_channel(1.0);
```
La rama IA no aplica `orient`/`shape`; `land_hold` fuerza gas mínimo; `safe_channels`
(dry, sin pad, slot perdido, salida) y ARM abajo no cambian. IA caducada no
resetea `active_slot` mientras haya pad; si desaparece, se mantiene `dry=true`
actual. `stop()` sigue enviando `safe_channels` una vez.
### 2.3 Betaflight / MSP (`drivers/betaflight.rs`)
En el tick (`~688`), leer pad/teclado igual y sustituir solo el cálculo:
```rust
let manual = ManualInput { axes: [rx_ax, ry, ly, lx], gimbal: 0.0, present: pad.is_some(), panic: false };
let (frame, src) = shared.pilot.frame(manual, now);
let chans = if matches!(src, Source::Ai | Source::SafePosture) && !c.dry && !land_hold {
    ai_stick_channels(frame.axes, armed)
} else {
    stick_channels(lx, ly, rx_ax, ry, c.base_gain, c.sport_mode, c.deadzone, c.invert, land_hold, c.dry, armed)
};
```
Junto a `stick_channels` (`~770`), nueva función sin shaping:
```rust
fn ai_stick_channels(axes: [f64;4], armed_aux: bool) -> [u16;5] {
    let a = axes.map(|v| v.clamp(-1.0, 1.0));
    [msp::us_axis(a[0]), msp::us_axis(a[1]), msp::us_axis(a[2]),
     msp::us_axis(a[3]), if armed_aux {ARM_US_ON} else {ARM_US_OFF}]
}
```
`msp::us_axis` da 1000..2000 con centro 1500 (gas canónico 0 → 1500 hover, no
1000). Se preservan `dry` (neutros+ARM abajo), `land_hold` (`US_MIN`), AUX ARM
del receptor, envío continuo a ritmo fijo **aunque la IA caduque** (firmware
4.5/2025.12 congela el último MSP si se calla), watchdog y `stop()` (solo desarma
en tierra). La postura segura se emite continuamente hasta que el piloto quite
MSP OVERRIDE o aterrice.
### 2.4 MAVLink (`drivers/mavlink.rs`)
> **Corrección del plan perfecto (§3.2):** el mapeo actual del código
> (`x=roll, y=-pitch`) está mal según la especificación MAVLink/ArduPilot:
> `x=pitch` (-1000 atrás..+1000 delante), `y=roll` (-1000 izq..+1000 dcha),
> `z=thrust` 0..1000, `r=yaw` (-1000 antihorario..+1000 horario), y `target`
> debe ser `tele.sysid` (no 1 fijo). Se corrige en Fase 0 con test de campos y SITL,
> y se aplica igual al camino manual existente. `RC_CHANNELS` se ingiere para el
> takeover físico y el cambio de `custom_mode`. Ver
> [`2026-12-15-autopilot-plan-perfecto.md`](2026-12-15-autopilot-plan-perfecto.md) §3.2.
En `want_sticks` (`~646`) se mantiene `live && !dry && tick 20 Hz`; sustituir ejes
con el `StickFrame` canónico `[roll, pitch, yaw, thrust]`:
```rust
// x=pitch, y=roll, z=0..1000, r=yaw; target dinámico
let target = tele.sysid.max(1);
let mc = apm::MavMessage::MANUAL_CONTROL(apm::MANUAL_CONTROL_DATA {
    x: (pitch.clamp(-1.0, 1.0) * MC_AXIS_MAX) as i16,
    y: (roll.clamp(-1.0, 1.0) * MC_AXIS_MAX) as i16,
    z: ((thr.clamp(-1.0, 1.0) + 1.0) * (MC_AXIS_MAX / 2.0)) as i16,
    r: (yaw.clamp(-1.0, 1.0) * MC_AXIS_MAX) as i16,
    buttons: 0,
    target,
});
```
Sin tocar modo/AUX y nada con `dry`. En fase 2 cerrar `ingest` (`~737`): fijar
`tele.sysid` con el primer HEARTBEAT de autopiloto y descartar paquetes de otro
`header.system_id` (salvo `GCS_SYSID`), marcando `foreign_sysid` para que el
supervisor pase a `Fallo`; un segundo GCS o cambio de sysid no altera `TeleState`.
Con el supervisor en `Fallo`, no seguir emitiendo el HEARTBEAT GCS sano.
## 3. Capacidades, `DriverSession`, `Settings` y nivel IA
### 3.1 `Capabilities` (`driver.rs`)
Añadir flags `false` por defecto; se conservan `sticks`, `rth`, `telemetry`:
```rust
pub sticks_tx: bool, pub telemetry_position: bool, pub telemetry_attitude: bool,
pub telemetry_altitude: bool, pub telemetry_battery: bool,
pub native_rth: bool, pub native_fence: bool,
```
| Driver | sticks_tx | pos | att | alt | batt | native_rth | native_fence |
|---|---|---|---|---|---|---|---|
| Neo | sí | sí | sí | sí | sí | sí | sí |
| CRSF | sí | sí | sí | sí | sí | no | no |
| Betaflight | sí | sí | sí | sí | sí | no | no |
| MAVLink | sí | sí | sí | sí | sí | sí | sí |
La disponibilidad real se comprueba en runtime con el `Snapshot` (CRSF/BF/
MAVLink dependen de configuración del FC). Ampliar
`capabilities_default_is_all_off` con los 7 `assert!(!...)`.
### 3.2 `DriverSession` (`driver.rs`)
Métodos con default (stubs/fakes siguen compilando); los 4 drivers reales
delegan:
```rust
fn capabilities(&self) -> Capabilities { Capabilities::default() }
fn pilot_profile_key(&self) -> String { "default".into() }
```
Keys: Neo `neo:{ip}`; CRSF `crsf:{port}`; Betaflight
`betaflight:{serial|autodetectado}`; MAVLink `mavlink:{endpoint}:{sysid}`. El
controlador pasa `capabilities()` + `pilot_profile_key()` al runtime; la UI
explica por qué no hay IA si `!sticks_tx`.
### 3.3 `Settings` (`settings.rs`)
Añadir `pub ai: AiSettings` con `#[serde(default)]`; `Settings::default()` usa:
```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub max_alt_m: f64, pub max_dist_m: f64, pub max_speed_ms: f64, pub vz_max_ms: f64, // 60/200/4/1.5
    pub max_time_s: f64, pub rtl_batt_pct: u8, pub land_batt_pct: u8, pub min_sats: u8, // 180/25/15/12
    pub takeover_stick: f64, pub takeover_hold_ms: u64,   // 0.15; 150
    pub target_timeout_s: f64, pub link_timeout_s: f64,   // 2.0; 4.0
    pub osd_stale_s: f64, pub reply_timeout_s: f64,       // 0.25; 1.5
    pub blackbox: bool,                                   // true
    pub profiles: BTreeMap<String, AiProfile>,           // key = pilot_profile_key
}
```
`AiProfile`: `k_tilt=0.4*9.81`, `tau_s=0.15`, `k_v=1.2`, `k_p=0.35`, `k_z=0.6`,
`k_thr=0.35`, `k_yaw=0.8`, `hover_throttle=0.5`, `max_tilt_deg=30`,
`max_stick_tilt=0.6`, `yaw_rate_max=0.6`, `plant=PlantModel::TiltAccel`,
`calibrated=false`. Validación `AiSettings::sanitize()` (en `load` tras parsear
`obj["ai"]` con `serde_json::from_value`, y al aplicar settings): rangos de
arriba, `land_batt_pct < rtl_batt_pct`, perfiles finitos con `hover` 0.25..0.75,
`tau_s` 0.02..1.5, `max_tilt_deg` 5..45, `max_stick_tilt` 0.1..1.0, ganancias
positivas. `save()` ya serializa el campo nuevo; `FlightFields` no cambia.
### 3.4 Nivel IA (`pilot/capabilities.rs`, puro)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiLevel { None, Assist, Full }
pub struct AiReadiness { pub level: AiLevel, pub missing: Vec<&'static str> }
pub fn ai_readiness(cap: &Capabilities, snap: &Snapshot, now: Instant,
                    cfg: &AiSettings) -> AiReadiness;
```
Reglas: `None` si `!sticks_tx`, `stage != Live`, enlace/OSD caducados
(`link_age_s > link_timeout_s`, `osd_age_s > osd_stale_s`) o falta actitud/
altura/batería. `Assist` = `sticks_tx + attitude + altitude + battery` frescos,
sin posición (no ofrece `Goto/Hold`). `Full` = `Assist + position +
sats>=min_sats + home + yaw/altura válidos`; en Betaflight exige además checklist
MSP OVERRIDE confirmada. `missing` lleva motivos para el panel (i18n).
## 4. Piloto virtual puro (`pilot/control.rs`, Fase 1)
Sin I/O ni relojes globales (edades como `f64`), testeable con plantas
sintéticas y `demo_sim::Sim`.
### 4.1 Tipos
```rust
pub struct FlightIntent {
    pub velocity_ned: [f64;3], pub yaw_target_rad: Option<f64>, // NED; None=mantener
    pub yaw_rate_rad_s: f64, pub altitude_target_m: Option<f64>,
    pub max_speed_scale: f64, pub position_enu: Option<[f64;2]>, // Goto/Hold
}
pub struct FlightTelemetry {
    pub pos_enu: [f64;3], pub vel_enu: [f64;3], pub yaw_rad: f64, pub vz_up_ms: f64,
    pub pitch_rad: f64, pub roll_rad: f64, pub age_s: f64, pub in_air: bool, pub home_ok: bool,
}
pub struct ControlOutput { pub axes: [f64;4], pub saturated: [bool;4], pub coherence: Coherence }
impl PilotController {
    pub fn step(&mut self, tel: &FlightTelemetry, intent: &FlightIntent, dt_s: f64, p: &AiProfile) -> ControlOutput;
    pub fn reset(&mut self);
}
```
`FlightTelemetry` se construye desde `Snapshot` + `home` + `osd` (lat/lon→ENU
local con `cos(lat)`; OSD ya NED: `east=vgy, north=vgx, up=-vgz`). `age_s >
osd_stale_s` congela la salida previa; `>1 s` devuelve `Coherence::Stale`.
### 4.2 Lazos (ENU, rotados a cuerpo por yaw)
```text
if !tel.in_air || tel.age_s > cfg.osd_stale_s { return hold_or_stale }
v_max = cfg.max_speed_ms * intent.max_speed_scale
// 1) Posición → velocidad
if let Some(p_d) = intent.position_enu {
    v_d = clamp(p.k_p*(p_d - tel.pos_enu[..2]) + ff, ±v_max)
} else { v_d = clamp(intent.vel_enu[..2], ±v_max) }
// 2) Velocidad → tilt/stick según planta
match p.plant {
  TiltAccel { k_tilt, tau } => {
      a_d = p.k_v*(v_d - tel.vel_enu[..2]) + i_v (anti-windup)
      a_body = world_to_body_enu(a_d, tel.yaw)
      roll  = atan2(a_body.right, G) / p.max_tilt_rad
      pitch = -atan2(a_body.forward, G) / p.max_tilt_rad // compensar tau calibrada
  }
  VelocityCommand { stick_to_v_ms, tau } => {
      // demo_sim Assisted: stick ≈ velocidad objetivo (MAX_SPEED=14 m/s)
      roll  = (v_d_body.right - v_m_body.right) / stick_to_v_ms
      pitch = (v_d_body.forward - v_m_body.forward) / stick_to_v_ms
  }
}
roll/pitch = clamp(±p.max_stick_tilt)
// 3) Altura → vz → throttle
alt_d = intent.altitude_target_m.unwrap_or(tel.pos_enu[2])
vz_d = clamp(p.k_z*(alt_d - tel.pos_enu[2]), ±cfg.vz_max_ms)
thr_frac = clamp(self.hover + p.k_thr*(vz_d - tel.vz_up_ms) + i_thr, self.hover-0.35, self.hover+0.35)
thr_axis = clamp(throttle_axis(thr_frac), -1, 1)
// 4) Yaw
e_yaw = wrap_pi(yaw_d - tel.yaw_rad)
rate_d = clamp(p.k_yaw*e_yaw + intent.yaw_rate_rad_s, ±p.yaw_rate_max)
yaw = clamp(rate_d / p.yaw_rate_max_stick, -1, 1)
// 5) Rampas y salida
axes = slew(prev, [roll,pitch,thr_axis,yaw], step=p.stick_rate_per_tick) // 0.15 actitud / 0.05 gas a 20 Hz
if !finite(axes) { return safe_posture }
coherence.update(tel, intent, axes, dt_s)
```
Signos fijados con `world_to_body_enu` y test contra `demo_sim` Assisted
(`roll+` este, `pitch+` norte con yaw 0); en plantas de actitud el signo de
pitch se calibra en `AxisResponse.sign`. `hover_throttle` se aprende en vuelo
manual: media de `thr_frac` con `in_air && |vz|<0.3` durante ≥5 s, inicial 0.5,
clamp 0.25..0.75, persistido por perfil.
### 4.3 `AxisResponse`, planta y calibración
```rust
pub enum PlantModel {
    TiltAccel { k_tilt: f64, tau_s: f64 },             // físico
    VelocityCommand { stick_to_v_ms: f64, tau_s: f64 },// demo_sim Assisted
}
pub struct AxisResponse {
    pub plant: PlantModel, pub k_v: f64, pub k_p: f64, pub k_z: f64,
    pub k_thr: f64, pub k_yaw: f64, pub hover_throttle: f64,
    pub max_tilt_deg: f64, pub max_stick_tilt: f64, pub sign: [f64;4],
}
```
Defaults en §3.3. `demo_sim` Assisted calibra
`VelocityCommand{stick_to_v_ms:14.0,tau_s:0.6}` y `hover=0.5` (constantes
`MAX_SPEED`, `LAG_S`); `WhoopAngle` usa `TiltAccel`. Calibración
(`pilot/calibrate.rs`, puro) consume escalones suaves de banco/atado o de `Sim`
y ajusta por mínimos cuadrados/filtro de primer orden: `hover_throttle`
(tramo estable), `k_tilt`/`tau` (escalón pitch/roll, `atan(a/g)` vs stick, o
`stick_to_v_ms` si mide velocidad), `k_thr`, `k_yaw`; rechaza R² bajo/excitación
insuficiente (`calibrated=false`, defaults). El wizard UI guarda tras confirmar;
en `demo_sim` se valida con el modelo de la demo.
### 4.4 Monitor de coherencia
`CoherenceMonitor`: error de velocidad `|v_actual-v_d|>1.5 m/s` o posición
`>3 m`; altura `>1.5 m`; yaw `>30°`, persistiendo `reply_timeout_s=1.5 s`;
stick saturado `≥0.95` durante 1 s con error creciente → `StickSaturated`; sin
respuesta medida → `NoResponse`; telemetría vieja → `StaleTelemetry`.
`Coherence { abort: Option<AbortReason>, worst_error: f64 }` viaja en
`ControlOutput` y el supervisor lo convierte en `SafePosture`/aborto. Tests:
`hover_holds_under_wind_lt_3m_60s`, `altitude_step`, `yaw_step`,
`saturated_stick_aborts_after_1_5s`, `stale_telemetry_freezes_then_aborts`.
## 5. Supervisor, UI y caja negra (diseño Fase 2)
### 5.1 Supervisor puro (`pilot/supervisor.rs`)
```rust
pub enum Behavior { Hover, Goto, Follow, Watch, Search, Return, Land }
pub enum SupState { Unavailable, OnGround, Ready, Active(Behavior), Paused, Aborting, Fault }
pub struct SupervisorInput<'a> {
    pub now: Instant, pub snap: &'a Snapshot, pub cap: &'a Capabilities,
    pub arbiter_state: AiState, pub readiness: &'a AiReadiness, pub manual_panic: bool,
    pub command: Option<ControlCommand>, pub fc_fence: Option<SafetyLimits>, pub sysid_fault: bool,
}
pub enum SupervisorDecision {
    Stay, Publish(StickFrame), SafePosture(Reason), Request(ControlCommand),
    Takeover(Reason), Fault(Reason),
}
impl Supervisor {
    pub fn evaluate(&mut self, i: &SupervisorInput, intent: Option<&FlightIntent>) -> SupervisorDecision;
}
```
Estados: `Unavailable→OnGround→Ready→Active(mode)→Paused/Aborting→Fault→OnGround`;
solo `Active` permite `activate()` en el árbitro. Compuertas visibles: `sticks_tx`;
vuelo/armado con altura segura; frescura enlace/OSD; GPS sats≥12+HDOP+home;
batería ≥`rtl_batt_pct+10%`; perfil o defaults aceptados; límites configurados;
modo manual compatible (Neo/CRSF/BF: stabilizado/alt-hold; MAVLink:
ALT_HOLD/LOITER/POSHOLD/STABILIZE); sin pánico/aterrizaje en curso/`foreign_sysid`.
Abortos (plan §7.3): takeover → `Manual`+`Paused`; IA caducada → `SafePosture` y
tras 300 ms `Paused`; batería → `Return`/`Land`; geocerca virtual
(`pilot/fence.rs`, aviso 80 %, borde → `Return`/`Land`); techo/velocidad/tiempo →
limitar y abortar si persiste; coherencia → `Abortar`; modo/armado inesperado →
salir de `Active`; cierre de app/hilo → `SafePosture` continua del driver o
failsafe nativo; pánico/TOMAR CONTROL → `Manual` + `Land`/RTH. `Land/Return`
reutilizan la cola de comandos del driver (`controls.pending`/`Command`), nunca
escriben sticks a mano. Límites = min(`AiSettings`, fences del FC si existen).
Runtime en `crates/cometa/src/controller.rs` (hilo 20–30 Hz con `Arc<Shared>` +
`Capabilities` + `Snapshot` del driver): construye `FlightTelemetry`, pide
intención (fase 1 solo `Hover`), ejecuta `PilotController`, pasa por `Supervisor`
y publica `shared.pilot.publish_ai(now, axes, 0.0)`. Se para al desconectar/`stop()`;
si muere, el árbitro degrada a `SafePosture` por `stale_ai`. El takeover por
botón UI usa un flag atómico en `Shared` que alimenta `ManualInput.panic`.
### 5.2 UI (`autopilot.rs`, `app.rs`, `studio.rs`, `i18n`)
`autopilot.rs` actual es solo preview de ensayo (`Page::{Mission,Voice,Vision,
Memory,Limits}`, `preview("ap-*")`) sin interfaz de vuelo. En fase 2 añadir
`Page::Pilot` con el layout de `studio.rs` (`panel`, `columns`, `copy`,
`actions`) sin romper previews `ap-*` (mantener rama demo/desconectado o adaptar
capturas). F10 ya abre `Tab::Autopilot` (`app.rs:2850`). Panel real: estado
grande (`NO DISPONIBLE · motivo`, `EN TIERRA`, `LISTO`, `ACTIVO · modo`,
`PAUSA`, `FALLO`), compuertas ✔/✘, selector de comportamiento, **ACTIVAR**
(mantener 1,2 s; no reutilizar Y de despegue sin desambiguar), **TOMAR CONTROL**
(un toque), **RTH** y **ATERRIZAR** siempre visibles. `Controller` expone
`pilot_readiness()`, `activate_pilot()`, `takeover_pilot()`,
`set_pilot_behavior()`. HUD: banner `AI PILOT · modo`, vector velocidad/objetivo
en mapa/minimapa, aviso pausa/fallo; textos en `ui.tsv` (7 idiomas) y pruebas
960×600/1280×800. Wizard de calibración y perfil por `pilot_profile_key`.
### 5.3 Caja negra (`pilot/blackbox.rs`)
JSONL por sesión en carpeta de vuelos:
`{"v":1,"t_ms":..,"ev":"gate|transition|intent|frame|telemetry|target|abort",
"state":..,"behavior":..,"intent":{..},"axes":[..],"tel":{..},"reason":..}`.
Anillo de ~600 frames (20–50 Hz) + todos los eventos de transición/compuerta/
aborto; sin claves, tokens ni datos privados; buffered, flush al cerrar o cada
1 s; exportable desde UI y reproducible en `demo_sim`. Tests: roundtrip JSONL,
límite del anillo, ausencia de secretos, replay determinista `Hover`+`Goto`.
## 6. Tests y comandos
1. **Unitarios puros:** `pilot::{arbiter,control,calibrate,capabilities,supervisor,fence,blackbox}` con plantas de 1.º/2.º orden; NaN, dt variable, telemetría vieja, saturación y takeover en el umbral.
2. **Integración por driver con transportes simulados:** Neo (`Shared`/tests de `neo.rs`; `dry`, neutral gate, botones y `landing_active` intactos); CRSF (`crates/core/tests/crsf_sim.rs` y tests de `build_channels`: `Ai`, takeover, caducidad, slot perdido, `land_hold`); Betaflight (`betaflight_mock.rs` y `ai_stick_channels`: AUX ARM, `dry`, `land_hold`, envío continuo con IA caducada); MAVLink (mock de `mavlink.rs:1020`: ejes, takeover, `dry`, z 0..1000, `buttons/target`, `foreign_sysid` en `ingest`).
3. **`demo_sim` en lazo cerrado:** `Sim::new(&demo_snapshot())`, `hover_at_home()`, `step(dt,&SimInput,&SimConfig)`, `write`: `Hover` <3 m en 60 s con viento real; escalones de altitud/yaw; `VelocityCommand` para `SimProfile::Assisted` y `TiltAccel` para `WhoopAngle`; sabotajes (viento, telemetría congelada, objetivo que salta) → acción segura <1,5 s.
4. **SITL (fase 2/3):** `scripts/autopilot-sitl.sh` con `sim_vehicle.py -v ArduCopter --out=udp:127.0.0.1:14550` y Cometa con `mavlink_endpoint=udpin:127.0.0.1:14550` (validar puerto en el guion): HEARTBEAT/telemetría, `MANUAL_CONTROL` en ALT_HOLD/LOITER, takeover por modo, batería/geocerca; PX4 SITL opcional; Betaflight banco con hélices fuera y readback `MSP_RC`.
Comandos exactos (desde `crates/cometa-rs`):
```bash
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p cometa-core pilot:: -- --nocapture
cargo test -p cometa-core drivers::neo::tests -- --nocapture
cargo test -p cometa-core --test integration crsf_sim:: -- --nocapture
cargo test -p cometa-core drivers::betaflight -- --nocapture
cargo test -p cometa-core drivers::mavlink -- --nocapture
cargo test -p cometa-core demo_sim::tests::pilot_ -- --nocapture
```
## 7. Orden de PRs y riesgos
### 7.1 PRs (tests verdes; ninguna fase sin la anterior)
1. **PR-1 (0a):** `pilot/{mod,arbiter}.rs` + campo `pilot` en `Shared` y sus 7 literales + tests unitarios. Sin tocar drivers (comportamiento idéntico).
2. **PR-2 (0b):** wiring de Neo/CRSF/Betaflight/MAVLink + helpers de canales + tests de integración con mocks/transportes existentes: sin IA idéntico, con IA de prueba emiten ejes del árbitro, takeover y `dry` intactos.
3. **PR-3 (0c):** `Capabilities` nuevas, `DriverSession::{capabilities, pilot_profile_key}`, `AiSettings/AiProfile` con carga/validación saneada y `ai_readiness`; UI muestra nivel/motivo.
4. **PR-4 (1a):** `pilot/control.rs` + `pilot/calibrate.rs` puros y tests sintéticos; sin runtime ni vuelo.
5. **PR-5 (1b):** integración con `demo_sim` (`VelocityCommand`/`WhoopAngle`) y calibración de demo; `Hover` <3 m/60 s y sabotajes.
6. **PR-6 (fase 2):** supervisor + runtime + panel/HUD + caja negra + sysid MAVLink + posturas seguras + checklist Betaflight. Después fase 3 (`Goto/Return/Land`); no mezclar con PR-4/5.
### 7.2 Riesgos de regresión
- **Literales `Shared`:** los tests de los 4 drivers construyen `Shared` a mano; actualizar todos y no cambiar defaults de test.
- **Neo:** respetar orden de `compute_controls` (neutral gate, `prev_buttons`, `landing_active`, failsafe 8 s) y `gimbal_v`; inyectar antes desactivaría botones/aterrizaje. `ai_axes_to_channels` no aplica deadzone/expo/modo.
- **CRSF:** `build_channels` muta `active_slot` y `controls.dry=true`; no impedir el reset por pérdida de mando; `land_hold` y `arm_channel` mandan. Tests actuales llaman con 5 argumentos: actualizar todos al añadir `now`.
- **Betaflight:** AUX ARM/canal 5 intacto; `dry`/`land_hold` mandan antes que la IA; nunca saltar el tick de envío por IA caducada (firmware congela el último MSP); `stop()` no desarma en vuelo.
- **MAVLink:** corregir en Fase 0 el mapeo a `x=pitch` (-1000 atrás..+1000 delante), `y=roll` (-1000 izq..+1000 dcha), `z=thrust` 0..1000, `r=yaw` (-antihorario..+horario) y `target=tele.sysid`; test de campos y SITL. No tocar canal de modo/AUX, no latir el HEARTBEAT GCS cuando el supervisor está en `Fallo` y cerrar `ingest` (hoy acepta cualquier sysid: riesgo real) en PR-6 con test dual-GCS.
- **Signos y gas:** un signo invertido o confundir fracción 0.5 con eje 0.5 es el fallo más probable; test de signo contra `demo_sim` y banco.
- **`demo_sim`:** Assisted es planta de velocidad (stick≈velocidad objetivo), no de actitud; usar `VelocityCommand` calibrado; Whoop es 6DOF con tasas ACTUAL. No cambiar física de la demo para hacer pasar tests.
- **UI/Settings:** no romper capturas `ap-*` ni atajos Y/B/Vista/F10; `load` ignora claves desconocidas y sanitiza sin perder perfiles antiguos.
- **No verificado:** documento de solo lectura/análisis; no se ha compilado ni ejecutado nada. Líneas orientativas; validar CRSF/Betaflight/MAVLink/Neo y SITL en banco/SITL antes de volar.
