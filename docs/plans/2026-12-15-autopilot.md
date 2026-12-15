# Autopilot Cometa — plan maestro para pilotar el dron (2026-12-15)

> **Estado:** plan de ingeniería. No hay todavía código de vuelo autónomo en Cometa.
> **Objetivo:** convertir Autopilot en la joya de la corona: modos de vuelo reales
> (seguir, vigilar, buscar, inspeccionar, ir a, volver, aterrizar) sobre autopilotos
> MAVLink, con **seguridad como requisito número uno**: activación explícita,
> desactivación inmediata, límites redundantes en Cometa y en el FC, y ninguna
> decisión autónoma sin salida segura.

---

## 1. Resumen ejecutivo

Hoy **Autopilot es una maqueta local** de 5 pestañas (Misión, Voz y lenguaje, Visión y
seguimiento, Memoria, Límites) que solo edita preferencias de ejemplo
(`crates/cometa/src/autopilot.rs:1-2`: *«Interactive, session-only preview. No driver,
speech input, model, persistence or flight-control interface is available to this
module.»*). El piloto conserva siempre el control manual y la documentación lo dice
explícitamente (`docs/DRIVERS.md:7`, `docs/SITL.md:7-9`, `docs/grafito-salida.md`).

Lo que sí existe y sirve de cimiento:

- Driver **MAVLink** (ArduPilot/PX4, UDP): telemetría, `MANUAL_CONTROL`, ARM/DISARM,
  `NAV_LAND` y subida de misión en tierra (`crates/core/src/drivers/mavlink.rs`).
- **Plan de misión** con rejilla de cobertura boustrophedon, perfil de despeje contra el
  DEM local, exportación/importación GPX y KML (`crates/core/src/mission_plan.rs`).
- **Ajustes de seguridad** (batería de aterrizaje, geocerca, gate GPS de despegue) y
  motor del DJI Neo con failsafes de enlace, batería y geocerca, probados en banco
  simulado (`--firefight`), no en vuelo.
- **Simulador de demo** (`crates/core/src/demo_sim.rs`) con batería, geocerca, RTH y
  techo de 120 m: banco ideal para ensayar el Autopilot sin dron.
- Pruebas con **vehículo MAVLink simulado por UDP** (`mavlink.rs:1020-1271`) que ya
  cubren telemetría, ACK de comandos, modo SEGURO y subida de misión.

La propuesta es construir tres capas nuevas y conectarlas con cuidado:

1. **`AutopilotSupervisor`** (puro, determinista, en `cometa-core`): la única pieza que
   autoriza o veta cualquier setpoint. Máquina de estados + compuertas de seguridad +
   registro de decisiones. Sin IO, 100 % testeable.
2. **Controladores de modo** (puros): `Goto`, `Follow`, `Watch` (órbita/ROI), `Search`
   (patrón + pausa al detectar), `Mission` (misión extendida), `Rtl`/`Land`. Cada uno
   produce setpoints o comandos; nunca habla MAVLink directamente.
3. **Ejecutor MAVLink en el driver**: `SET_MODE`, `SET_POSITION_TARGET_GLOBAL_INT` /
   `DO_REPOSITION` / `DO_ORBIT` / `DO_SET_ROI`, misión extendida con acciones,
   `MISSION_START`, `PARAM_*` para verificar la geocerca y failsafes del FC,
   `EKF_STATUS_REPORT`, `MISSION_CURRENT`. Implementa defensa en profundidad: si
   Cometa deja de latir, calla y el FC hace su failsafe; si el FC cambia de modo o
   se pierde el enlace, Cometa se retira y no «pelea».

**Aclaración imprescindible:** el DJI Neo 1 no expone control autónomo (solo BLE para
Wi-Fi y DUML/SWUDP propietario; RTH/geocerca propios del dron). Autopilot solo podrá
pilotar vehículos con autopiloto real vía **MAVLink** (ArduPilot/PX4). La pestaña debe
mostrar «No disponible con DJI Neo» con el motivo, nunca simular que pilota.

---

## 2. Estado actual (evidencia)

### 2.1 UI de Autopilot (`crates/cometa/src/autopilot.rs`)

- 693 líneas, 5 páginas (`Page` 10-26), `show()` 128-214, «Simulación local» 159,
  revisión de ejemplo `evidence()` 233-305, tests 650-693.
- Los campos son contadores de selección (`Mission`, `Voice`, `Vision`, `Memory`,
  `Limits`): no existe `AutopilotMode`, ni setpoints, ni comando alguno hacia el dron.
- El flujo de formulario compartido vive en `crates/cometa/src/studio.rs`
  (`heading`, `columns`, `panel`, `select`, `segments`, `switch`, `actions`).

### 2.2 Driver MAVLink (`crates/core/src/drivers/mavlink.rs`, 1484 líneas)

Lo que ya hace:

| Pieza | Dónde | Nota |
|---|---|---|
| Capacidades | 221-229 | `telemetry, sticks, commands, mission_upload`; sin `rth`, sin gimbal, sin vídeo |
| Modos ArduPilot (etiquetas) | 44-71 | `STABILIZE..AUTO_RTL` solo para mostrar; no hay código que cambie de modo |
| Telemetría | 74-190 | HEARTBEAT, ATTITUDE, GLOBAL_POSITION_INT, SYS_STATUS, GPS_RAW_INT, HOME_POSITION |
| Snapshot | 905-973 | `authority = Granted` en cuanto `live` (952) |
| Lazo del engine | 571-731 | RX, HB GCS 1 Hz, `MANUAL_CONTROL` 20 Hz, cola de comandos, snapshot |
| SEGURO | 644-672, 677-680 | `dry` bloquea sticks y Arm |
| Despegue | 440-475 | gates: dry, `control_ready`, batería, sats GPS |
| Comandos | 523-568, 675-714 | `COMMAND_LONG` + espera `COMMAND_ACK` (ARM/DISARM, NAV_LAND) |
| Subida de misión | 793-869, 871-902 | solo en tierra desarmado (803-807); todos los ítems = `NAV_WAYPOINT`, `GLOBAL_RELATIVE_ALT`, `autocontinue=1` |
| Mock de vehículo | 1020-1271 | responde HEARTBEAT/telemetría/ACK y protocolo de misión; sin fallos inyectados |
| Tests | 1274-1484 | telemetría, SEGURO, ACK, stop, etiquetas, subida en tierra |

Lo que **falta** (grep confirmado: no hay ninguna aparición en todo el repo):

- `SET_MODE` / `MAV_CMD_DO_SET_MODE` (cambiar a GUIDED/AUTO/RTL/LAND/LOITER).
- `SET_POSITION_TARGET_GLOBAL_INT`, `MAV_CMD_DO_REPOSITION`, `MAV_CMD_DO_ORBIT`,
  `MAV_CMD_DO_SET_ROI`, `MAV_CMD_DO_PAUSE_CONTINUE`, `MAV_CMD_DO_CHANGE_SPEED`.
- `MISSION_START`, `MISSION_CURRENT` (seguir el progreso de misión) y **lectura de
  vuelta** de misión (`MISSION_REQUEST_LIST` → `MISSION_ITEM_INT`) para verificar lo
  subido.
- `PARAM_REQUEST_READ` / `PARAM_SET` / `PARAM_VALUE` para leer y verificar geocerca y
  failsafes del FC.
- `EKF_STATUS_REPORT` / salud de sensores de `SYS_STATUS` (EKF variance, GPS glitch).
- Commandos `MAV_CMD_NAV_TAKEOFF`, `NAV_RETURN_TO_LAUNCH`, items con acciones por
  waypoint (hold, ROI, foto, velocidad).
- Watchdog de setpoints: hoy el engine siempre manda `MANUAL_CONTROL` si no está
  `dry`; no hay noción de «latido del Autopilot» ni de «parar de mandar».

El dialecto generado (`ardupilotmega.rs` de `mavlink 0.21`) **sí** tiene todos esos
mensajes y comandos (`DO_SET_MODE`, `MISSION_START`, `NAV_RETURN_TO_LAUNCH`, `DO_ORBIT`,
`DO_REPOSITION`, `DO_SET_ROI`, `DO_PAUSE_CONTINUE`, `DO_CHANGE_SPEED`,
`NAV_TAKEOFF`, `NAV_LAND`, `SET_POSITION_TARGET_GLOBAL_INT`, `PARAM_SET`,
`PARAM_VALUE`, `EKF_STATUS_REPORT`, `MISSION_CURRENT`, `NAV_FENCE_POLYGON_VERTEX_INCLUSION`):
no hace falta dependencia nueva.

### 2.3 Misión, seguridad y sesión

- `MissionPlan` (`mission_plan.rs:7, 12-30, 116-132, 158-203, 384-492`):
  `Waypoint { lat, lon, alt_m, hold_s, photo }`, `cruise_speed_ms`, `rth_alt_m`;
  límite `MAX_WAYPOINTS = 5000`; rejilla de cobertura; avisos de despeje con DEM;
  validación al guardar/cargar y exportar.
- `Settings` (`settings.rs:42-60`): `batt_land_soc`, `geofence_alt_m`,
  `geofence_dist_m`, `geofence_land`, `gps_takeoff_min`, `gps_stable_s`,
  `allow_no_gps_flight` (solo sesión), `mavlink_endpoint`.
- `Snapshot` (`neo.rs:104-160`): `osd`, `batt`, `home`, `authority`, `dry`,
  `link_age_s`, `osd_age_s`, `fc_ack`…; `control_ready()` 221-230.
- `Capabilities`/`DriverSession` (`driver.rs:22-39, 43-63, 68-162`);
  `ConnectKind::{Ble,Wifi,Udp,Crsf,Mavlink}` (`controller.rs:30-47`).
- Subida MAVLink en la UI: `map_studio.rs:2648-2677` («Subir a MAVLink» →
  «Confirmar subida MAVLink», solo con sesión MAVLink en tierra y desarmado).
- `demo_sim.rs`: motor de demo con batería (614, 1033-1036), geocerca
  (641, 1039-1052), RTH y techo de 120 m; tests 2603-2740.
- `drivers/neo.rs`: failsafes del Neo (batería 732, geocerca 853-874, RTH/ACK
  1726, 2036) — simulados, no volados.

### 2.4 Honestidad de la documentación (mantener)

- `docs/DRIVERS.md:7`: «Los ensayos de Autopilot y emisión no controlan aeronaves».
- `docs/SITL.md:7-9`: las pruebas MAVLink no validan ArduPilot SITL, PX4 ni hardware.
- Cualquier fase que añada pilotaje debe actualizar estos textos **y** el CHANGELOG con
  la versión en que deja de ser cierto.

---

## 3. Investigación: qué han hecho y qué exige la industria

### 3.1 ArduPilot Copter

- **Guided mode** acepta `SET_POSITION_TARGET_GLOBAL_INT` (posición/velocidad/yaw a
  ~10 Hz) y `MAV_CMD_DO_REPOSITION`; es el modo de trabajo de companion computers
  («Copter Commands in Guided Mode», <https://ardupilot.org/dev/docs/copter-commands-in-guided-mode.html>).
- **AUTO** ejecuta la misión subida (`MISSION_ITEM_INT`): `NAV_WAYPOINT`,
  `NAV_LOITER_TIME/TURNS`, `NAV_RETURN_TO_LAUNCH`, `DO_SET_ROI_LOCATION`,
  `DO_CHANGE_SPEED`, `DO_ORBIT`, `IMAGE_START_CAPTURE`… (`MAV_CMD`:
  <https://ardupilot.org/copter/docs/common-mavlink-mission-command-messages-mav_cmd.html>).
- **Follow mode** sigue a otro vehículo por `FOLLOW_TARGET` (o `GLOBAL_POSITION_INT`)
  con `FOLL_SYSID` explícito, offset 3D, `FOLL_DIST_MAX` (si el líder se aleja más,
  **se queda en Hold**), `FOLL_TIMEOUT` y límites `WP_SPD/WP_ACC`
  (<https://ardupilot.org/copter/docs/follow-mode.html>). Elegir mal `FOLL_ALT_TYPE`
  (relativa vs absoluta vs terreno) es causa típica de altura inesperada.
- **Failsafes propios**: GCS failsafe (sin telemetría de GCS → RTL/Land,
  <https://ardupilot.org/copter/docs/gcs-failsafe.html>), radio failsafe, EKF failsafe
  (variance/innovaciones; `FS_EKF_ACTION` 0-3; 1 s de varianza; «evitar flyaways»,
  <https://ardupilot.org/copter/docs/common-ekf-inav-failsafe.html>), battery failsafe.
- **Geocerca en el FC**: `FENCE_ENABLE=1`, `FENCE_TYPE` (altitud máxima, cilindro
  centrado en home, polígono), `FENCE_ACTION` (RTL/Land…), `FENCE_ALT_MAX`,
  `FENCE_RADIUS`, `FENCE_MARGIN`, `FENCE_OPTIONS` (bit 0 impide cambiar de modo hasta
  volver dentro). Hasta 70 vértices de polígono; tras un breach hay una fence de
  respaldo 20 m fuera (<https://ardupilot.org/copter/docs/common-geofencing-landing-page.html>,
  <https://ardupilot.org/copter/docs/common-polygon-fence.html>).

### 3.2 PX4

- **Follow-Me**: el dron mantiene posición/altura relativas a un objetivo que publica
  `FOLLOW_TARGET`; **no implementa evitación de obstáculos**; por defecto 8 m detrás y
  8 m sobre home; `FLW_TGT_HT` mínimo 8 m; aviso explícito de que `FOLLOW_TARGET.alt`
  es AMSL (<https://docs.px4.io/main/en/flight_modes_mc/follow_me>).
- **Offboard**: exige **prueba de vida continua a ≥2 Hz** (`COM_OF_LOSS_T`), y al
  perderla dispara el failsafe `COM_OBL_RC_ACT`; los setpoints saturados deben
  reenviarse continuamente (<https://docs.px4.io/main/en/flight_modes/offboard>).
- **Failsafe state machine** y simulación de la misma; pérdida de posición →
  Return → Land → Descend según disponibilidad de posición
  (<https://docs.px4.io/main/en/config/safety>, <https://docs.px4.io/main/en/config/safety_simulation>).
- Lección real: issue `PX4/PX4-Autopilot#22374` («setpoint in followme mode causing a
  fly-off»): un setpoint mal formado en Follow-Me puede causar pérdida del dron. Hay
  que validar unidades, saltos de objetivo y antigüedad.

### 3.3 MAVLink y companion computers

- `MAV_CMD_DO_ORBIT` (34): radio, dirección, `ORBIT_YAW_BEHAVIOUR`, radianes (0 =
  infinito). `MAV_CMD_DO_REPOSITION` (192): lat/lon/alt + yaw.
  `SET_POSITION_TARGET_GLOBAL_INT`: `type_mask` por dimensiones, lat/lon int32 1e7,
  yaw en rad.
- `SET_POSITION_TARGET_LOCAL_NED` / velocidad son la vía típica de seguimiento visual
  con controlador PID y companion computer (discusión ArduPilot «Target Tracking w
  Companion Computer Image Processing» y GSoC24 «Visual Follow-me using AI»:
  detección → PID de yaw/pitch/velocidad → comandos de velocidad a GUIDED;
  <https://discuss.ardupilot.org/t/gsoc24-visual-follow-me-using-ai/119527>).
- `EKF_STATUS_REPORT` (flags de varianza alta / innovación de posición, velocidad,
  brújula) y `SYS_STATUS` (salud de sensores) permiten a la estación detectar los
  primeros síntomas de flyaway antes de que el FC decida.
- **Flight termination** y **pilot-in-the-loop** (hombre muerto, takeover): la
  industria asume que la autonomía puede perderse; la salida seguro debe ser silencio
  del GCS y acción propia del FC, no una secuencia dependiente del enlace.

### 3.4 Qué cambia esto en el diseño

- El FC ya tiene **sus** failsafes y su geocerca: Cometa no debe duplicarlos con
  valores más permisivos; debe usarlos como última línea y añadir una capa de
  supervisión **más estricta** y **verificada** antes de activar.
- La autonomía de Cometa debe ser **supervisada y reversible** (hombre muerto,
  takeover por stick, botón de un toque, silencio al fallar), no un piloto
  autónomo sin frenos.
- El seguimiento visual es la parte más arriesgada (estimación de posición, saltos de
  objetivo, pérdida de objetivo): va al final, con límites de velocidad y altitud y
  tras validar todo lo demás en simulación.

---

## 4. Principios de seguridad (invariantes no negociables)

1. **Piloto en el bucle.** Cometa no arma solo, no despega solo y no desbloquea
   autonomía sin una acción explícita del piloto. El piloto siempre puede retomar el
   control en un gesto.
2. **Una sola fuente de verdad en tierra.** Solo `AutopilotSupervisor` puede emitir
   `Action`s de vuelo; los controladores de modo proponen setpoints, el supervisor los
   veta o los autoriza. Ningún componente de UI ni de visión envía MAVLink directo.
3. **Falla callando.** Si el supervisor o el hilo del ejecutor dejan de latir, Cometa
   deja de enviar setpoints y vuelve a un modo manual seguro. El FC, con su GCS
   failsafe / offboard-loss, hace el resto. Nunca se envían setpoints «por si acaso»
   con datos viejos.
4. **Defensa en profundidad.** Límites en Cometa **más estrictos** que los del FC
   (geocerca virtual 10-20 % menor, altitud máxima de sesión, tiempo máximo de
   misión), verificados por lectura de parámetros del FC antes de activar. Si el FC
   no tiene fences/failsafes configurados, Autopilot no se activa (o lo dice y pide
   configuración explícita).
5. **El FC manda de vuelta.** Si el FC cambia de modo por su cuenta (EKF failsafe,
   RC, radio fallida), el supervisor lo detecta y sale de `Active` a `Idle/Fault`,
   registra el motivo y no intenta volver a imponer su modo.
6. **Takeover inmediato.** Deflexión de stick del mando o del teclado por encima del
   umbral (p. ej. 15 %) + tiempo, o pulsación del botón de un toque, cancelan el modo
   activo en la misma iteración: se dejan de mandar setpoints y se pide el modo manual
   seguro (LOITER/ALT_HOLD/STABILIZE según el modo previo del piloto).
7. **Tiempo e histeresis.** Todo umbral lleva histéresis (p. ej. batería RTL y Land con
   margen; geocerca con margen de aviso) para que un glitch de un paquete no dispare
   abortos en cascada, y todo timeout se declara en segundos.
8. **Objetivo perdido ≠ perseguir a ciegas.** En `Follow`/`Watch`, perder el objetivo
   durante `target_timeout_ms` → `Hold` en la posición actual + aviso; nunca extrapolar
   más de 2-3 s ni aceptar saltos de objetivo > umbral (un fallo de detección no mueve
   el dron).
9. **Cada decisión se explica.** Transiciones, vetos, abortos y motivos van a la caja
   negra (JSONL) con marca de tiempo y valores medidos. «¿Por qué hizo eso?» debe
   responderse desde el archivo, no desde la suposición.
10. **Se ensaya antes de volar.** Simulador de demo → mock MAVLink con inyección de
    fallos → ArduPilot SITL → banco con hélices quitadas → vuelo cronometrado en
    VLOS con zona despejada y sin personas. Ninguna fase pasa a la siguiente sin sus
    pruebas en verde y la checklist firmada.
11. **Límites legales y operativos.** VLOS, ≤120 m sobre el terreno, no sobre
    personas, zona despejada, operador registrado y seguro: el modo autónomo no cambia
    la responsabilidad del piloto ni autoriza BVLOS.
12. **Lo que no se puede asegurar, no se ofrece.** DJI Neo (sin autopiloto
    programable) y Betaflight (sin navegación) muestran su motivo. No hay «auto»
    falso: o el dron puede y las compuertas están verdes, o el botón está bloqueado.

---

## 5. Arquitectura propuesta

### 5.1 Capas (de fuera hacia dentro)

```
   Piloto (UI, mando, teclado)        Percepción (ONNX: persona, animal, vehículo)
        │  intención, botones                │  detecciones + tiempo + confianza
        ▼                                   ▼
   ┌────────────────────────── PilotIntent / TargetTracker ───────────────────────┐
   │          (posiciones, velocidad, edad, confianza, id de objetivo)           │
   └──────────────────────────────────┬───────────────────────────────────────────┘
                                      ▼
   ┌────────────────────── Controladores de modo (puros) ────────────────────────┐
   │  Goto · Follow · Watch · Search · Mission · Rtl · Land                       │
   │  salida: ModeOutput { setpoint posición/vel/yaw | comando de fase }          │
   └──────────────────────────────────┬───────────────────────────────────────────┘
                                      ▼
   ┌──────────────── AutopilotSupervisor (puro, determinista) ────────────────────┐
   │  step(now, Observation) -> (State, Vec<Action>)                              │
   │  gates de preflight · histeresis · takeover · watchdog · abortos             │
   │  BlackBox (JSONL)                                                            │
   └──────────────────────────────────┬───────────────────────────────────────────┘
                                      ▼
   ┌──────────────── Ejecutor MAVLink (driver, hilo propio) ─────────────────────┐
   │  SET_MODE · SET_POSITION_TARGET_GLOBAL_INT · DO_REPOSITION · DO_ORBIT ·        │
   │  DO_SET_ROI · MISSION_* · MISSION_START · PARAM_* · EKF_STATUS_REPORT          │
   │  latido de salida 10-20 Hz · watchdog de intención · sesión y reintentos      │
   └──────────────────────────────────┬───────────────────────────────────────────┘
                                      ▼
                    FC ArduPilot / PX4 (fences y failsafes propios activos)
```

### 5.2 Máquina de estados del supervisor

```
NoDisponible ──(capability falsa / sin enlace)──► …
        │
        ▼
    EnTierra ──(gate preflight OK)──► Listo ──(mantener 1,2 s)──► Activo(modo)
        ▲                                 │                          │
        │                                 │ pedir armado             │ takeover / stop
        │                                 ▼                          ▼
        └────────────── Desactivando ◄── Armado ◄── Pausa ◄──── (un toque / stick)
                                 │                                    
                                 └──► Abortando(motivo) ──► Rtl / Land ──► Fin
```

- `EnTierra` → `Listo` exige: sesión viva, `dry == false`, GPS/fix y EKF sanos, home
  presente, batería sobre reserva, geocerca del FC leída y compatible, sin misión en
  vuelo, firmware identificado.
- `Activo { mode }` publica en el Snapshot: modo, objetivo, tiempo en modo, motivo del
  último veto para el HUD.
- Transiciones siempre con motivo tipado (`AbortReason`), no con strings sueltos.

### 5.3 Contratos Rust propuestos (puros en `cometa-core`)

```rust
// crates/core/src/autopilot/mod.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutopilotMode { Goto, Follow, Watch, Search, Mission, Rtl, Land }

#[derive(Clone, Debug, PartialEq)]
pub enum AutopilotAction {
    SetMode(FlightMode),                    // GUIDED / AUTO / RTL / LOITER / LAND
    SendPositionTarget { lat: f64, lon: f64, alt_rel_m: f32, yaw: Option<f32> },
    SendVelocity { vn: f32, ve: f32, vd: f32, yaw_rate: f32 },
    Orbit { center: [f64; 2], radius_m: f32, alt_m: f32, cw: bool },
    SetRoi([f64; 2]),
    StartMission, PauseMission, ResumeMission,
    Land, Rtl, DisarmIfLanded,
    Notify { level: Level, code: Reason, text: String },
}

pub struct SafetyLimits {
    pub max_alt_m: f64, pub max_dist_m: f64, pub max_speed_ms: f64,
    pub max_mission_time_s: f64, pub rtl_batt_pct: u8, pub land_batt_pct: u8,
    pub link_timeout_s: f64, pub target_timeout_s: f64,
    pub takeover_stick: f64, pub min_sats: u8, pub min_fix: FixType,
}

pub struct Observation {
    pub now: std::time::Duration, pub dry: bool, pub stage: Stage,
    pub osd: Option<Osd>, pub batt: Option<Battery>, pub home: Option<HomePoint>,
    pub mode: FlightMode, pub armed: bool, pub in_air: bool,
    pub link_age_s: Option<f64>, pub ekf_healthy: bool, pub sats: u8, pub fix_ok: bool,
    pub stick: [f64; 4], pub fence_margin_m: Option<f64>,
    pub target: Option<TargetObservation>, pub mission_current: Option<u16>,
}
```

`supervisor::step` es una función total: dado el estado, la observación y el tiempo,
devuelve nuevo estado y acciones. Todo IO (CAJA NEGRA, canal al driver) queda fuera.

### 5.4 Módulos y archivos

Nuevos (en `crates/core/src/autopilot/`):

| Fichero | Contenido | Tests |
|---|---|---|
| `mod.rs` | Tipos públicos, reexportaciones, `AutopilotMode`/`Action`/`Observation` | invariantes de tipos |
| `supervisor.rs` | Máquina de estados, gates, vetos, histéresis, takeover, abortos | tabla de transiciones y fallos |
| `gates.rs` | Preflight como lista de comprobaciones con motivo | 1 test por gate |
| `follow.rs` | Estimador de objetivo (GNSS del piloto o detección), controlador líder-seguidor con offset, pérdida de objetivo | lazo cerrado y pérdidas |
| `search.rs` | Patrones de búsqueda (peine, espiral, sector), reutiliza `generate_survey_grid`; gestión de pausa al detectar | geometría y cobertura |
| `watch.rs` | Órbita/ROI sobre punto, radio y velocidad angular limitados | límites y yaw |
| `fence.rs` | Cilindro + polígono (distancia a arista, margen, predicción de salida) | geometría y bordes |
| `blackbox.rs` | JSONL con rotación, marcas, reproducción offline | formato y recuperación |

Modificados:

- `crates/core/src/drivers/mavlink.rs`: firmware (ArduPilot/PX4), `set_mode`, setpoints
  GUIDED/OFFBOARD con watchdog, misión extendida + readback + `MISSION_START`,
  `PARAM_*`, `EKF_STATUS_REPORT`, `MISSION_CURRENT`, flags de `capabilities().auto` y
  pruebas de vehículo simulado ampliadas.
- `crates/core/src/drivers/neo.rs`: `Capabilities` explícitas y test de que el
  Autopilot no se ofrece; sin cambios en el vuelo del Neo.
- `crates/core/src/driver.rs`: flags nuevos en `Capabilities`
  (`autopilot: bool`, `rtl: bool`, `ekf_status: bool`, `params: bool`) y métodos
  opcionales del `DriverSession` (`autopilot_action`, `set_autopilot_config`).
- `crates/core/src/settings.rs`: bloque `AutopilotSettings` (límites por sesión, no
  persistir armado), validación y defaults conservadores.
- `crates/cometa/src/autopilot.rs` + `studio.rs`: páginas reales de vuelo, seguridad,
  misión y registro; la maqueta actual se retira o pasa a «Laboratorio de ejemplo» en
  modo demo. `controller.rs`/`app.rs`: banner de estado, botón «TOMAR CONTROL»,
  integración de mando (Y/Back), `F10` abre Autopilot.
- `crates/cometa/assets/i18n/ui.tsv`: 7 idiomas; la guardia exige fila para cada
  `t("...")`.
- `docs/` (`DRIVERS.md`, `SITL.md`, `uso.md`, `en/use.md`, `CHANGELOG.md`, README).

### 5.5 El ejecutor MAVLink: reglas de oro

- **Firmware primero.** Del HEARTBEAT se guarda `Firmware::{ArduPilot, Px4, Other}`.
  El mapeo de modos y los comandos disponibles dependen de él; con `Other` se ofrece
  solo telemetría y ARM/LAND actuales.
- **Latido de intención.** El supervisor publica un contador/bitset y el timestamp del
  último `Action`; el ejecutor solo envía setpoints si la intención es fresca
  (< 300 ms). El hilo del driver no espera a la UI: si no hay intención fresca, no
  emite setpoints y, si estaba en modo autónomo, pide `LOITER/ALT_HOLD` una sola vez.
- **Anti-repetición y orden.** Un único lugar envía; se descartan setpoints con marca
  de tiempo anterior a la última emitida; nunca se reemiten acciones `Land`/`Rtl` en
  bucle (una vez y con ACK).
- **Modo de vuelo explícito.** `SetMode` espera `HEARTBEAT` con el `custom_mode`
  esperado (ArduPilot: `MAV_CMD_DO_SET_MODE` param1=`MAV_MODE_FLAG_CUSTOM_MODE_ENABLED`
  y param2=modo; PX4: nibbles main/sub). Si no llega en 1 s → abortar y notificar.
- **ArduPilot Guided:** `SET_POSITION_TARGET_GLOBAL_INT` con
  `MAV_FRAME_GLOBAL_RELATIVE_ALT_INT`, `type_mask` de posición (ignorar velocidad,
  aceleración, yaw_rate), lat/lon int32 1e7, alt relativa al home, `yaw` rad; a 10 Hz
  mientras dure el modo. Velocidad solo si el modo lo necesita (Follow/Search).
- **Orbitar:** `MAV_CMD_DO_ORBIT` (radio, altitud, comportamiento de yaw) o, si el FC
  no lo acepta, misión `NAV_LOITER_TURNS` + `DO_SET_ROI_LOCATION`; fallback a
  setpoints de velocidad tangencial con lazo de radio (misma lógica ya validada en
  `watch.rs`). Nunca radio por debajo de `radio_min` ni altitud fuera de límites.
- **PX4:** GUIDED ≈ OFFBOARD con setpoints a ≥10 Hz y `SET_MODE`; al salir, pedir
  `Return`/`Land` y dejar de mandar. Los failsafes propios (`COM_OF_LOSS_T`,
  `COM_OBL_RC_ACT`) deben estar verificados.
- **Misión:** `MISSION_ITEM_INT` con `command` por tipo de waypoint; tras `MISSION_ACK`
  aceptado, **leer de vuelta** `MISSION_REQUEST_LIST` → `MISSION_COUNT` →
  `MISSION_REQUEST_INT` y comparar `seq`, `command`, lat/lon/alt con lo enviado antes
  de permitir `MISSION_START`; arrancar en AUTO solo si la comparación es exacta
  (tolerancia de 1e-7 grados / 0,01 m).
- **Parámetros:** leer `FENCE_ENABLE`, `FENCE_TYPE`, `FENCE_ALT_MAX`, `FENCE_RADIUS`,
  `FENCE_ACTION`, `FENCE_MARGIN`, `FENCE_OPTIONS`, `FS_GCS_ENABLE`, `FS_EKF_ACTION`,
  `FS_THR_ENABLE`, `RTL_ALT`, `WP_SPD`, `WP_ACC` y (PX4) `COM_OF_LOSS_T`,
  `COM_OBL_RC_ACT`, `FLW_*`. Cachear por sesión y re-leer si el FC cambia de sysid o
  reinicia. El botón «Preparar FC» (fase 2) aplica con `PARAM_SET` lo que falte y
  vuelve a leer para confirmar; nunca se cambian parámetros a espaldas del piloto.
- **Cierre seguro:** si la sesión se para, `stop()` deja de transmitir primero y luego
  espera; si hay modo autónomo activo, antes del cierre se pide `LOITER/ALT_HOLD` y se
  registra. No se deja el dron en GUIDED «huérfano» con la app cerrada.

---

## 6. Modos de vuelo (la joya de la corona)

Todos comparten: límites de `SafetyLimits`, supervisor, caja negra, takeover
inmediato y un botón grande de «TOMAR CONTROL». Ninguno se activa en tierra con el
dron desarmado salvo `Mission`/`Search` (preparación), que exigen armado y despegue
manual o asistido por el piloto.

### 6.1 Ir a un punto (`Goto`)

- **Qué hace:** el dron vuela a un punto elegido en el mapa (clic largo o «ir aquí») a
  una altitud relativa fijada (por defecto la actual, tope de sesión), lo mantiene y
  espera.
- **Cómo:** modo GUIDED (ArduPilot) / OFFBOARD (PX4) + `SET_POSITION_TARGET_GLOBAL_INT`
  a 10 Hz; salida en 1 s si el FC no acepta el modo o no llega setpoint.
- **Seguridad:** el punto debe caer dentro de la geocerca virtual con margen; la
  altitud se acota a `[alt_min, max_alt]`; velocidad limitada por
  `max_speed_ms` (descenso suave); si la distancia > `max_dist_m` se rechaza antes de
  enviar; al llegar (radio de 2 m) pasa a `Hold` y avisa.
- **Pruebas:** mock que acepta/rechaza modo, que congela ACK, que cambia de modo a
  mitad de camino; SITL; comprobación de que un objetivo fuera de geocerca nunca
  genera setpoint.

### 6.2 Seguir (`Follow`)

- **Qué hace:** el dron sigue al piloto (GNSS del teléfono/GPS USB,
  `position.rs`/`settings.pilot_gnss_port`) o a un objetivo de visión, con un
  desplazamiento (detrás a `follow_dist`, altura relativa `follow_alt`), a velocidad
  limitada y sin acercarse a menos de `follow_min_dist`.
- **Decisión de diseño:** el seguidor se implementa **en Cometa** (controlador puro
  `follow.rs` → setpoints a GUIDED/OFFBOARD), no delegando en el modo Follow/Follow-Me
  del FC. Motivos: es agnóstico ArduPilot/PX4, permite un único supervisor de
  seguridad, límites de velocidad/altura y reglas de pérdida de objetivo idénticas, y
  no depende de `FOLL_SYSID`/`FLW_*` distintos en cada firmware. Si el FC ya tiene su
  Follow configurado, se documenta como alternativa avanzada, nunca como camino
  principal.
- **Lazo:** posición objetivo → vector al punto de escolta → velocidad deseada
  (P con saturación a `max_speed_ms`, sin sobrepaso en el eje Z) → `SET_POSITION_TARGET`
  o velocidad; yaw hacia el objetivo si `look_at_target`. `Follow` usa GNSS del piloto
  con su antigüedad: si el piloto no actualiza > `pilot_timeout_s`, Hold. El
  `FOLLOW_TARGET`/`GLOBAL_POSITION_INT` del FC solo se usa si el piloto no tiene GNSS
  propio y se declara explícitamente.
- **Seguridad:** el dron nunca vuela fuera de la geocerca aunque el piloto salga de
  ella (se queda en el borde interior + Hold y avisa); si el objetivo desaparece
  (`target_timeout_s`) o salta más de `max_target_jump_m`, Hold + aviso; el piloto
  puede pausar el seguimiento sin aterrizar; vel/alt siempre acotadas; el despegue es
  manual/asistido.
- **Pruebas:** simulador de objetivo con saltos, pérdida, ruido y latencia; lazo
  cerrado que converge sin oscilación; límites respetados; mock que rechaza setpoints
  fuera de modo GUIDED.

### 6.3 Vigilar (`Watch`)

- **Qué hace:** el dron orbita o se mantiene sobre un punto (persona, vehículo,
  incendio, un sitio) con la cámara apuntándolo; radio y altura configurables;
  opcionalmente avisa si hay movimiento/detecciones.
- **Cómo:** `Watch` envía órbita (`DO_ORBIT` o misión `NAV_LOITER_TURNS` +
  `DO_SET_ROI_LOCATION`) o velocidad tangencial limitada; el ROI se actualiza si el
  objetivo se mueve (óptica + GNSS); si no hay órbita disponible, `Hold` +
  `DO_SET_ROI`.
- **Seguridad:** radio mínimo (p. ej. 30 m), altura [min,max], velocidad angular
  limitada (`max_yaw_rate`), el centro debe estar dentro de la geocerca; si la órbita
  sale de límites, se reduce/cierra; al perder el objetivo visual, Hold y aviso (no
  órbita a ciegas).
- **Pruebas:** geometría de órbita, radio/límites, cambio de centro suave, pérdida de
  ROI, mock con `DO_ORBIT` rechazado.

### 6.4 Buscar (`Search`)

- **Qué hace:** barre una zona (polígono) con un patrón (peine boustrophedon ya
  existente, espiral o sector) a altura y separación dadas, aplicando el detector
  activo (persona/vehículo/animal/fuego). Cuando una detección supera el umbral,
  pausa la misión, marca el punto, avisa al piloto y espera confirmación: reanudar,
  ir al objetivo (`Goto`/`Watch`) o volver (`Rtl`).
- **Cómo:** `Search` genera la misión con `generate_survey_grid` (o añade
  `NAV_LOITER_TIME` en cada punto de detección) y la ejecuta con `Mission`; las
  detecciones llegan al supervisor como `Observation.target` con posición estimada
  (proyección rayo-suelo con altura y FOV) e incertidumbre. Alternativa: si no se
  quiere subir misión, `Goto` secuencial desde Cometa (más lento, pero útil para
  zonas pequeñas).
- **Seguridad:** la zona debe caber en geocerca y altitud; número máximo de waypoints
  (`MAX_WAYPOINTS` ya limita a 5000); presupuesto de tiempo/batería: la búsqueda no
  empieza si la estimación de batería para cubrirla y volver no deja margen
  (`batt_reserve`); al agotar tiempo/batería → RTL automático; no se activa con
  detecciones por debajo del umbral de confianza; pausa al detectar (no sigue volando
  mientras el piloto revisa).
- **Pruebas:** cobertura geométrica del patrón, camino con obstáculos simulados,
  pausa/reanudación, presupuesto de batería, zonas fuera de geocerca rechazadas.

### 6.5 Inspeccionar / misión (`Mission`)

- **Qué hace:** ejecuta el `MissionPlan` existente enriquecido con acciones por
  waypoint: espera (`hold_s`), foto (`photo`), cambio de velocidad
  (`DO_CHANGE_SPEED`), ROI (`DO_SET_ROI_LOCATION`), loiter (`NAV_LOITER_TIME`),
  y `NAV_WAYPOINT`/`NAV_TAKEOFF`/`NAV_RETURN_TO_LAUNCH`.
- **Cómo:** subida (`MISSION_COUNT`/`MISSION_REQUEST_INT`/`MISSION_ITEM_INT`/`ACK`) +
  **readback y comparación**; `MISSION_START` con modo AUTO; seguimiento con
  `MISSION_CURRENT`; pausa/reanudación con `DO_PAUSE_CONTINUE`.
- **Seguridad:** subida solo en tierra y desarmado (ya se hace, `mavlink.rs:499-504,
  803-807`); validación previa: `terrain_profile` con margen mínimo `min_margin_m`
  (si falta DEM, aviso explícito y no se permite forzar sin confirmación), todos los
  puntos dentro de la geocerca, altitudes en rango, longitud ≤ `MAX_WAYPOINTS`,
  despegue/aterrizaje explícitos; si el FC rechaza un ítem o el readback no coincide,
  no se arranca la misión; si el FC sale de AUTO sin orden, se aborta y avisa.
- **Pruebas:** readback con diferencias, rechazo de `MISSION_ACK`, ítem fuera de
  límites, pérdida de enlace a mitad, aterrizaje de emergencia.

### 6.6 Volver (`Rtl`) y Aterrizar (`Land`)

- Independientes de que el Autopilot esté activo: el piloto siempre puede pedir
  **RTL** (si el FC lo soporta) y **ATERRIZAR** (ya existe `NAV_LAND`).
- `Rtl` pide el modo RETURN/RTL del FC (ArduPilot mode 6, PX4 Return) y espera
  confirmación por HEARTBEAT; si no se acepta, `Land` en la posición actual. Altura de
  retorno `rth_alt_m` del plan, acotada al techo de sesión. La geocerca virtual nunca
  impide volver: RTL está siempre permitido y se registra como salida segura.
- `Land`: `MAV_CMD_NAV_LAND` actual, con comprobación de descenso (vz, altura) y aviso
  si no baja en X s (fallback: repetir comando una vez, luego aviso al piloto).

---

## 7. Activación y desactivación («que se pueda activar y desactivar bien»)

### 7.1 En la UI

- **Panel Autopilot (F10)**: pestaña **Vuelo** con: chip de estado grande
  (`NO DISPONIBLE · motivo` / `EN TIERRA` / `LISTO` / `ACTIVO · SEGUIR`) + botón
  principal **«ACTIVAR»** (mantener 1,2 s, válido también con mando: mantener Y 1,2 s)
  + botón **«TOMAR CONTROL»** siempre visible cuando está activo + botones **RTL** y
  **ATERRIZAR** siempre accesibles.
- **Lista de compuertas visible**: enlace, latido, GPS/fix/sats, EKF, home, batería,
  geocerca del FC verificada, modo del FC, misión válida. Cada línea verde o roja con
  el motivo; «ACTIVAR» solo se habilita con todas en verde.
- **Estado en el HUD** (siempre, aunque el panel esté cerrado): banner compacto
  `AUTOPILOT · SEGUIR · 12 s` con color; `TOMAR CONTROL` aparece como chip pulsable
  (en táctil y con mando). Un pitido distinto al activar y al desactivar (si las
  alertas sonoras están activas).
- **Ajustes de seguridad** de la sesión: techo, radio, velocidad máxima, tiempo
  máximo, altura de retorno, radio/altura/distancia de seguimiento; defaults
  conservadores (p. ej. techo 60 m, radio 200 m, vel 5 m/s, tiempo 180 s), siempre
  menores que los límites del FC verificados.

### 7.2 Activación (secuencia)

1. El piloto conecta el dron, ve la telemetría y (si hace falta) despega y sube a
   altura segura a mano.
2. Pulsa «ACTIVAR» y mantiene 1,2 s (ratón, táctil o Y del mando).
3. El supervisor verifica las 8 compuertas; si falla alguna, no pasa nada y se muestra
   el motivo. Si pasa: pide `SetMode(GUIDED/OFFBOARD)`, espera HEARTBEAT con el modo,
   y solo entonces emite el primer setpoint. El estado pasa a `ACTIVO`.
4. El piloto puede cambiar de modo activo (seguir/vigilar/buscar/goto) sin desactivar,
   con la misma comprobación de compuertas.

### 7.3 Desactivación (siempre en un gesto)

- Botón **«TOMAR CONTROL»** / tecla `Supr` o `Backspace` / mando `Y` (una pulsación,
  sin mantener) → el supervisor sale de `Activo`, deja de mandar setpoints en el mismo
  tick y pide `LOITER` (ArduPilot) / `HOLD` (PX4); si el piloto venía volando en
  STABILIZE/AltHold, pide ese modo.
- **Takeover por stick**: cualquier eje de mando/teclado por encima de 15 % durante
  150 ms desactiva igual que el botón (se registra como `Takeover::Stick`). No se
  requiere pulsar nada más.
- **Cierre de la app / pérdida de foco del driver**: `stop()` deja de emitir y pide
  modo manual; si ni siquiera llega a pedirlo, el FC lo hace por GCS failsafe.
- **Pérdida de enlace**: deja de emitir; el FC (GCS failsafe / offboard loss) actúa.
  Al reconectar, Autopilot queda en `EnTierra`/`Idle` y exige nueva activación: no se
  reanuda solo.
- Cualquier aborto del supervisor (`Abortando(motivo)`) ejecuta la acción segura
  (Hold/Loiter, Rtl o Land según la matriz) y deja el estado `Fallo` hasta que el
  piloto lo reconozca.

### 7.4 Botón de pánico

- **Aterrizar ya** (existente en el mando del Neo) y **RTL** son siempre la salida
  de emergencia, incluso con Autopilot activo: toman prioridad sobre cualquier
  setpoint del supervisor.

---

## 8. Matriz de fallos y abortos

| # | Fallo / condición | Detección | Acción del supervisor | Última red (FC) | Test |
|---|---|---|---|---|---|
| 1 | Enlace perdido > 4 s | `link_age_s` | Dejar de emitir; estado `Fallo`; no reanudar | GCS failsafe → RTL/Land | Mock corta envío |
| 2 | Sin HEARTBEAT / sysid cambia / reinicio FC | `autopilot_seen`, `sysid`, `stage` | `Abortar` → `Hold`/`Land`; exigir re-verificación | Failsafe propio | Mock cambia sysid |
| 3 | EKF variance / GPS glitch | `EKF_STATUS_REPORT` + `SYS_STATUS` | `Land` (si `FS_EKF_ACTION` lo haría) o `Hold` según configuración; aviso | EKF failsafe | Mock envía flags |
| 4 | GPS/Fix degradado | `sats`, `fix_type`, `hdop` | `Abortar` → `Hold`/`Land`; nunca RTL sin home válido | EKF/GPS failsafe | Mock baja sats |
| 5 | Batería ≤ `rtl_batt_pct` | `battery.soc` (histéresis) | `Rtl` (si home) o `Hold`+aviso | Battery failsafe | Mock baja soc |
| 6 | Batería ≤ `land_batt_pct` | `soc` | `Land` inmediato | Battery failsafe | Mock baja soc |
| 7 | Geocerca (margen 20 %) | `fence::distance` + posición | `Rtl`; si cruza el borde real → `Land`/`Hold` dentro | FENCE_ACTION | Mock mueve posición |
| 8 | Altitud > techo / < mínimo | OSD `height_m` | Reducir a setpoint limitado; si persiste, `Land` | FENCE_ALT_MAX | Mock sube altitud |
| 9 | Velocidad > límite | `vx,vy,vz` | Corregir setpoint; si persiste 2 s, `Hold` | WP_SPD/vel | Mock acelera |
| 10 | Objetivo perdido (Follow/Watch) | `target.age > timeout` | `Hold` en posición actual + aviso | — | Mock quita objetivo |
| 11 | Salto de objetivo (follow) | distancia > `max_jump` | Ignorar salto; si persiste, `Hold` | — | Mock salta 200 m |
| 12 | Piloto toma los sticks | `stick` > 15 % 150 ms | `Takeover` → modo manual seguro | RC activo | Mock stick |
| 13 | El FC cambia de modo por su cuenta | `heartbeat.custom_mode` | Salir de `Activo` a `Fallo`; registrar | — | Mock cambia modo |
| 14 | `SetMode` rechazado / sin ACK | HEARTBEAT/ACK en 1 s | No enviar setpoints; `Fallo`; aviso | — | Mock deniega |
| 15 | Misión rechazada / readback distinto | `MISSION_ACK`, comparación | No `MISSION_START`; `Fallo`; aviso | — | Mock corrompe ítem |
| 16 | `MISSION_START` falla | HEARTBEAT sin AUTO en 2 s | Quedarse en tierra/`Hold`; `Fallo` | — | Mock no cambia modo |
| 17 | Tiempo máximo de modo/misión | reloj del supervisor | `Rtl` (o `Hold` si sin home) | — | Reloj acelerado |
| 18 | Misión completa | `MISSION_CURRENT` / último wp | `Hold` y aviso «misión terminada» | AUTO termina | Mock avanza |
| 19 | Hilo del ejecutor muere | heartbeat de intención | El watchdog del driver deja de emitir; el FC entra en failsafe | GCS/offboard failsafe | Matar hilo en test |
| 20 | App cerrada / bloqueada | sin latido | Igual que 19 | GCS failsafe | `stop()` en test |

Cada fila es un test de integración con el mock (y en SITL donde aplique).

---

## 9. Compatibilidad por dron y enlace

| Driver / dron | ¿Autopilot? | Motivo |
|---|---|---|
| DJI Neo 1 (BLE/Wi-Fi/UDP, DUML) | **No** | API propietaria: solo sticks, RTH, aterrizaje y geocerca propios. El panel lo dice y remite al modo manual. |
| ELRS / CRSF | **No** | Enlace RC; sin GPS/posición ni autopiloto programable. |
| Betaflight (MSP) | **No** | Solo banco USB de solo lectura; sin navegación. |
| MAVLink ArduPilot Copter | **Sí (fases 1-4)** | GUIDED/AUTO, misiones, fences, failsafes, parámetros. |
| MAVLink PX4 | **Sí (fases 1-2; 3-4 tras SITL PX4)** | OFFBOARD/Return/Land, Follow-Me; mapeo de modos propio. |
| Demo (`demo_sim`) | **Sí (simulado)** | Ejecuta el mismo supervisor y controladores; no toca hardware. |

`Capabilities` añade `autopilot`, y la UI muestra el motivo exacto cuando es `false`.

---

## 10. Interfaz (resumen de cambio)

- Pestañas de Autopilot: **Vuelo** (estado, compuertas, modos, activar/tomar control,
  RTL/Land), **Misión** (plan existente + acciones), **Seguimiento** (objetivo,
  distancia/altura/velocidad, timeout), **Seguridad** (límites de sesión, geocerca
  virtual, estado del FC), **Registro** (caja negra, últimos eventos).
- El laboratorio de ejemplo actual (voz/visión/memoria con datos fijos) se conserva
  solo como demo etiquetada; no se mezcla con el vuelo real. En modo demo se puede
  ensayar el supervisor con `demo_sim`.
- Todo texto nuevo va a `ui.tsv` en 7 idiomas; los tests `i18n_coverage` y de diseño
  (960×600 y 1280×800) son obligatorios.
- Mando: `Y` mantener 1,2 s = activar; `Y` = tomar control; `B` = cancelar/volver;
  los mismos gestos que `pad_nav` ya usa para el Estudio, con leyenda en pantalla.

---

## 11. Caja negra y trazabilidad

- `blackbox.rs`: un JSONL por sesión en la carpeta de vuelos
  (`autopilot-<fecha>-<id>.jsonl`), rotación por tamaño, escritura síncrona en las
  transiciones (no se pierde un aborto por buffer).
- Eventos: `gate` (todas las compuertas y resultado), `state` (transición + motivo),
  `action` (qué se envió y cuándo), `abort` (motivo + observaciones clave), `target`
  (posición/edad/confianza del objetivo), `fc` (modo, armado, batería, EKF),
  `replay` (reproducción del archivo en el simulador).
- Formato versionado (`"v":1`) y test de compatibilidad hacia delante.
- Reutiliza la fila del log (`LogSink`) y la telemetría CSV/registro existentes; no
  inventa un segundo sistema de logs de vuelo.

---

## 12. Verificación: simulador, SITL, hardware

### 12.1 Lo que ya existe y no se rompe

- Suite actual del workspace (incluye `mavlink` mock, `mission_plan`, `i18n_coverage`,
  diseño, estabilidad, `demo_sim`).
- El modo SEGURO del Neo y del MAVLink (sin sticks ni armado con `dry`) debe seguir
  siendo el default en todas las sesiones; los tests existentes de `mavlink.rs`
  (1274-1484) son la red de seguridad de la Fase 1.

### 12.2 Pruebas a añadir

1. **Unitarias puras** (sin red ni hilos): supervisor y su tabla de transiciones,
   cada gate, histéresis, takeover, watchdog, `fence` cilindro/polígono (bordes,
   dateline, antimeridiano), `follow` con trayectorias sintéticas (recta, giro, salto,
   pérdida), `watch` (radio/altura), `search` (longitud de patrón y cobertura),
   `blackbox` (formato, rotación, lectura).
2. **MockVehicle extendido** (`mavlink.rs`): parsear `SET_MODE`, `DO_SET_MODE`,
   `SET_POSITION_TARGET_GLOBAL_INT`, `DO_REPOSITION`, `DO_ORBIT`, `DO_SET_ROI`,
   `MISSION_START`, `MISSION_REQUEST_LIST`, `PARAM_REQUEST_READ`, `PARAM_SET`;
   responder `PARAM_VALUE`, `MISSION_ITEM_INT`, `MISSION_CURRENT`,
   `EKF_STATUS_REPORT`; modos de fallo (denegar, no responder, retrasar, cambiar
   sysid, cambiar modo solo, bajar batería, sacar de geocerca, congelar telemetría).
3. **Integración**: cada fila de la matriz de fallos (sección 8) con tiempo
   acelerado/inyectado, sin esperas reales largas; prueba de que `dry` sigue vetando
   todo; prueba de que nunca se emite setpoint sin intención fresca.
4. **`demo_sim`**: ejecutar el mismo supervisor y controladores sobre el motor de demo,
   con pruebas visuales del panel (capturas 960×600 y 1280×800, 7 idiomas).
5. **ArduPilot SITL** (local/CI opcional, `scripts/autopilot-sitl.sh`): bajar/ejecutar
   Copter SITL (sin red en CI si no está instalado se marca omitido explícitamente),
   conectar por UDP con `mavlink_endpoint`, y repetir los escenarios: Goto, misión con
   hold/foto, RTL por batería/geocerca simuladas, pérdida de enlace, takeover.
   Documentar en `docs/SITL.md` qué cubre SITL y qué no.
6. **Banco HITL** (checklist manual): hélices quitadas → comprobar ARM/DISARM y
   `SetMode`/ACK; hélice de prueba o dron atado → primero `Hold`, luego `Goto` a 2 m y
   radio de 3 m; después vuelo VLOS con piloto listo para tomar control, zona
   despejada, batería de sobra y `AUTOPILOT` registrado.
7. **Criterios de salida por fase** (visibles en el PR): tests nuevos pasando,
   `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace`,
   capturas de la UI y actualización de `CHANGELOG.md` + `ui.tsv`.

### 12.3 Métricas de éxito

- Cero setpoints con datos caducados o fuera de límites en los tests de inyección.
- 100 % de las transiciones de la máquina de estados cubiertas por tests.
- Tiempo de takeover < 200 ms desde el stick al cese de setpoints (medido en mock).
- En SITL: `Goto` converge y mantiene posición; 8 h virtuales sin salirse de la
  geocerca ni un solo tick (salvo fallos inyectados que terminan en la acción segura).
- Revisión humana del `blackbox` de cada escenario: toda transición tiene motivo.

---

## 13. Hoja de ruta por fases

Cada fase es un PR independiente con sus tests y su versión; nada de pilotaje real
entra hasta que las anteriores estén en verde.

### Fase 0 — Honestidad y cimientos (1–2 días)

- Revisar textos de la UI de Autopilot: separar «Laboratorio de ejemplo» de lo que
  será el panel real; añadir `Capabilities.autopilot` y el motivo visible por driver
  (Neo/CRSF/Betaflight/MAVLink).
- Crear `crates/core/src/autopilot/` con tipos, `fence`, `gates`, `blackbox` y
  `supervisor` puro, con su batería de tests. Sin envío de un solo mensaje nuevo.
- Actualizar `docs/` y `CHANGELOG` con el diseño y los límites.
- **Aceptación:** tests verdes; cero cambios en `run_engine`; `dry` intacto; revisión
  del diff sin comandos nuevos al FC.

### Fase 1 — Primitivas de control MAVLink (3–5 días)

- Firmware detectado (`ArduPilot`/`PX4`), `SetMode` con espera de HEARTBEAT,
  `Goto` (GUIDED/OFFBOARD), `Rtl`, `Land`, watchdog de intención y cierre seguro.
- `MockVehicle` con los nuevos mensajes y fallos; SITL de humo.
- UI mínima: botón «Ir a este punto» en modo MAVLink con límites y «RTL» fix.
- **Aceptación:** mock acepta/rechaza modo; `Goto` converge en mock; ningún setpoint
  si la intención está caducada; `dry` vetado; SITL básico documentado.

### Fase 2 — Supervisor conectado y activación/desactivación (3–5 días)

- Conexión supervisor ↔ driver ↔ UI: gates reales (enlace, GPS, EKF, home, batería,
  geocerca), `PARAM_REQUEST_READ` de fences/failsafes, lista de compuertas visible,
  activar manteniendo 1,2 s, «TOMAR CONTROL», takeover por stick/mando, botón de
  pánico, caja negra.
- Matriz de fallos (sección 8) implementada como tests de integración con fallos
  inyectados.
- **Aceptación:** todas las filas de la matriz pasan; takeover < 200 ms; un cambio de
  modo inesperado del FC deja `Fallo`; reenganche exige nueva activación.

### Fase 3 — Seguir y Vigilar (4–6 días)

- `follow.rs` (objetivo GNSS del piloto; controlador con offset/velocidad), `watch.rs`
  (órbita/ROI), modos en UI y mando; implementación en `demo_sim` para ensayo visual.
- SITL (ArduPilot): seguimiento de un objetivo simulado (posiciones sintéticas por
  GNSS o `FOLLOW_TARGET`) y órbita con ROI; PX4 en SITL si está disponible.
- **Aceptación:** lazo cerrado converge sin sobrepaso; límites de geocerca/velocidad
  respetados; pérdida de objetivo → Hold; órbita con radio/altura mínimos.

### Fase 4 — Buscar, Misión extendida y readback (5–8 días)

- `MissionPlan` con acciones por waypoint y codificación MAVLink; `MISSION_START`,
  `MISSION_CURRENT`, pausa/reanudación; readback y comparación exacta; `Search`
  (patrón + detección → pausa/aviso/reanudar) con presupuesto de batería y tiempo;
  validación de despeje con DEM.
- **Aceptación:** misión con 2 acciones viaja y se verifica ítem a ítem; rechazo o
  readback malo no arranca; búsqueda cubre el polígono y pausa al detectar; batería
  insuficiente la rechaza antes de empezar.

### Fase 5 — Visión y seguimiento visual (5–10 días, solo tras 0–4 en verde)

- `TargetTracker`: caja de detección → dirección/velocidad angular → estimación de
  posición (intersección rayo-suelo con altura/FOV, incertidumbre), o seguimiento en
  velocidad con PID; fusión GNSS + visión; reidentificación opcional.
- Follow visual con velocidad limitada, pérdida de objetivo → Hold, rechazo de saltos;
  Watch sobre objetivo móvil.
- **Aceptación:** en simulador, seguimiento estable sin saltos; un falso positivo no
  mueve el dron; pérdida de objetivo termina en Hold; nunca se supera
  `max_speed_ms`/geocerca aunque el objetivo se aleje.

### Fase 6 — Pulido y publicación

- `docs/` ES/EN, manual, capturas, GIF del panel y del mapa; CHANGELOG; verificación
  completa (fmt/clippy/tests/guards); release con su tag y web actualizada, como los
  ciclos anteriores. La documentación debe decir exactamente qué se ha probado en SITL
  y qué queda pendiente de hardware.

---

## 14. Riesgos, no-objetivos y límites

**Riesgos y mitigaciones**

- *Flyaway por estimación o enlace*: geocerca redundante (FC + virtual), failsafes del
  FC verificados, Hold/Land por defecto ante duda, EKF/GPS como señales de primer
  nivel, caja negra para post-mortem.
- *Falsa confianza en el simulador*: racks de pruebas con fallos inyectados y SITL
  real; nunca prometer «validado en vuelo» sin HITL firmado.
- *Objetivo visual inestable*: fase 5 tardía, velocidad/altura acotadas, pérdida →
  Hold, rechazo de saltos, posposición si los tests no son concluyentes.
- *Diferencias ArduPilot/PX4*: capa de firmware en el driver, pruebas separadas y
  PX4 solo donde se haya verificado.
- *Regresión del vuelo manual*: SEGURO (`dry`) es intocable; cualquier camino nuevo
  pasa por el mismo gate y se prueba que con `dry` no sale ni un byte de mando.

**No-objetivos**

- DJI Neo no tendrá pilotaje autónomo: su enlace es propietario y no expone esa API.
- No se promete evitación de obstáculos ni BVLOS; PX4 documenta que Follow-Me no la
  implementa y ArduPilot depende de sensores que estos drones no tienen.
- No se toca el motor de vuelo manual ni los failsafes del Neo; no se cambian
  parámetros del FC sin acción explícita del piloto.
- No se guardan credenciales ni claves; la caja negra no contiene secretos.

**Límites legales** (España/EASA): VLOS, ≤120 m sobre el terreno, no sobre personas,
zona despejada, operador registrado y seguro; el modo autónomo no altera la
responsabilidad del piloto ni el espacio aéreo.

---

## 15. Fuentes consultadas

- ArduPilot Copter — Guided mode commands:
  <https://ardupilot.org/dev/docs/copter-commands-in-guided-mode.html>
- ArduPilot Copter — Mission commands (`MAV_CMD`):
  <https://ardupilot.org/copter/docs/common-mavlink-mission-command-messages-mav_cmd.html>
- ArduPilot Copter — Follow mode:
  <https://ardupilot.org/copter/docs/follow-mode.html>
- ArduPilot Copter — GCS failsafe:
  <https://ardupilot.org/copter/docs/gcs-failsafe.html>
- ArduPilot Copter — EKF failsafe:
  <https://ardupilot.org/copter/docs/common-ekf-inav-failsafe.html>
- ArduPilot Copter — Fences:
  <https://ardupilot.org/copter/docs/common-geofencing-landing-page.html> y
  <https://ardupilot.org/copter/docs/common-polygon-fence.html>
- PX4 — Follow-Me (MC):
  <https://docs.px4.io/main/en/flight_modes_mc/follow_me>
- PX4 — Offboard mode (prueba de vida ≥2 Hz, `COM_OF_LOSS_T`):
  <https://docs.px4.io/main/en/flight_modes/offboard>
- PX4 — Safety (failsafes) y simulación de la máquina de estados:
  <https://docs.px4.io/main/en/config/safety> ·
  <https://docs.px4.io/main/en/config/safety_simulation>
- PX4 issue #22374 (fly-off en Follow-Me por setpoint):
  <https://github.com/PX4/PX4-Autopilot/issues/22374>
- MAVLink — mensajes y comandos (DO_ORBIT, DO_REPOSITION, SET_POSITION_TARGET_GLOBAL_INT,
  MISSION_*):
  <https://mavlink.io/en/messages/common.html>
- ArduPilot — seguimiento visual con companion computer (GSoC24):
  <https://discuss.ardupilot.org/t/gsoc24-visual-follow-me-using-ai/119527>



