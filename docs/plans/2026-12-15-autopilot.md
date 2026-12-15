# Autopilot Cometa — plan maestro para pilotar el dron (2026-12-15, rev. 2 con investigación ampliada)

> **Investigación de referencia.** Para el alcance y las decisiones actuales, consultar el [plan vigente de Cometa Autopilot](README.md).

> **Sustituido por el plan final:** [`2026-12-15-autopilot-final.md`](2026-12-15-autopilot-final.md)
> (rev. 3). Este documento se conserva como investigación de base (MAVLink, failsafes,
> regulación, anexos y fuentes).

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

### 3.5 Failsafes y parámetros concretos que Cometa debe leer y verificar

ArduPilot Copter (valores orientativos; se leen del FC, no se asumen):

| Grupo | Parámetros | Qué mirar | Fuente |
|---|---|---|---|
| GCS failsafe | `FS_GCS_ENABLE`, `FS_GCS_TIMEOUT` (def. 5 s) | Debe estar activado con acción RTL/Land/SmartRTL; timeout ≤ 5 s; bits 3/5 (continuar aterrizando / soltar garra) documentados | <https://ardupilot.org/copter/docs/gcs-failsafe.html> |
| Radio failsafe | `FS_THR_ENABLE`, `FS_THR_VALUE`, `RC_FS_TIMEOUT` | Enlace RC del piloto: si falla, RTL/Land; Cometa no debe depender de ello | <https://ardupilot.org/copter/docs/radio-failsafe.html> |
| Batería (dos capas) | `BATT_LOW_VOLT`, `BATT_CRT_VOLT`, `BATT_FS_LOW_ACT`, `BATT_FS_CRT_ACT`, `BATT_LOW_TIMER`, `BATT_FS_VOLTSRC`, `BATT_LOW_MAH`, `BATT_CRT_MAH` | Recomendado LOW=RTL (2) y CRT=Land (1); umbrales de voltaje y capacidad coherentes; aviso por 10 s | <https://ardupilot.org/copter/docs/failsafe-battery.html> |
| EKF | `FS_EKF_ACTION` (0-3), `FS_EKF_THRESH` | 1 s de varianza; acción Land/AltHold según entorno; `FS_EKF_THRESH=0` desactiva la comprobación (rechazar en preflight) | <https://ardupilot.org/copter/docs/common-ekf-inav-failsafe.html> |
| Geocerca | `FENCE_ENABLE`, `FENCE_TYPE`, `FENCE_ACTION`, `FENCE_ALT_MAX`, `FENCE_RADIUS`, `FENCE_MARGIN`, `FENCE_OPTIONS`, `FENCE_ALT_MIN` | Activa, radio/altura ≤ límites de sesión; `FENCE_OPTIONS` bit 0 (no cambiar de modo hasta volver dentro); polígono ≤ 70 vértices; tras breach, fence de respaldo 20 m fuera | <https://ardupilot.org/copter/docs/common-geofencing-landing-page.html> |
| Guided | `GUID_TIMEOUT` (def. 3 s), `GUID_OPTIONS` | Sin setpoints del companion: frena (velocidad) o mantiene hover (actitud) | <https://ardupilot.org/copter/docs/ac2_guidedmode.html> |
| RTL / misión | `RTL_ALT`, `RTL_SPEED`, `WP_SPD`, `WP_SPD_UP`, `WP_SPD_DN`, `WP_ACC`, `WP_ACC_Z` | Altura de retorno compatible con el techo de sesión; velocidades limitadas | <https://ardupilot.org/copter/docs/follow-mode.html> |
| Follow (opcional, solo informativo) | `FOLL_ENABLE`, `FOLL_SYSID` (0 = inactivo), `FOLL_DIST_MAX`, `FOLL_OFS_X/Y/Z`, `FOLL_OFS_TYPE`, `FOLL_YAW_BEHAVE`, `FOLL_TIMEOUT`, `FOLL_ALT_TYPE` | Si el FC tiene Follow configurado se documenta; Cometa no depende de él | <https://ardupilot.org/copter/docs/follow-mode.html> |

PX4 (equivalencias):

| Grupo | Parámetros | Qué mirar | Fuente |
|---|---|---|---|
| Failsafe de posición | pérdida de posición → Return → Land → Descend | Política de Cometa: no activar sin posición local/global sana | <https://docs.px4.io/main/en/config/safety> |
| Offboard loss | `COM_OF_LOSS_T`, `COM_OBL_RC_ACT` | Prueba de vida ≥ 2 Hz; acción Return/Land | <https://docs.px4.io/main/en/flight_modes/offboard> |
| Geocerca | GF_* (cilindro alrededor de home) | Radio/altura compatibles | <https://docs.px4.io/main/en/flying/geofence> |
| Follow-Me | `FLW_TGT_HT` (mín. 8 m), `FLW_TGT_DST`, `FLW_TGT_ALT_M` (2D/3D), `FLW_TGT_FA`, `FLW_APPROACH_ANG` | `FOLLOW_TARGET.alt` es AMSL: no usar 3D sin comprobar datum | <https://docs.px4.io/main/en/flight_modes_mc/follow_me> |

**Regla:** si alguno de los parámetros obligatorios (GCS/battery/EKF/fence) no está
activo o es más permisivo que `SafetyLimits`, Autopilot queda «no disponible» y la
UI lista exactamente qué falta. «Preparar FC» (acción explícita del piloto) escribe
los valores que falten con `PARAM_SET` y los vuelve a leer; nunca se cambia nada
en silencio.

### 3.6 Seguridad del enlace MAVLink (anti-suplantación)

- MAVLink 2 tiene **firma de paquetes** (message signing) con clave compartida: evita
  que otra GCS o un atacante en la red inyecte comandos o cambie parámetros; no es
  cifrado, y por defecto está apagada. ArduPilot y Mission Planner la soportan
  (<https://mavlink.io/en/guide/message_signing.html>,
  <https://ardupilot.org/copter/docs/common-MAVLink2-signing.html>).
- El estudio MAVSec describe los ataques clásicos a MAVLink sin firma: suplantación de
  identidad, mensajes forjados y denegación de servicio
  (<https://arxiv.org/html/1905.00265v2>).
- Implicaciones para el plan:
  - El driver acepta solo mensajes de `target_system == tele.sysid` y componente 1 del
    autopiloto (hoy `ingest` solo valida el HEARTBEAT contra `GCS_SYSID` y no filtra
    `header.system_id` en el resto: `mavlink.rs:737-788`; es un hueco de seguridad
    que se cierra en la fase 1).
  - La detección de un segundo GCS (`HEARTBEAT` de otro sysid con `MAV_TYPE_GCS` o
    cambios de `sysid` en mitad de sesión) fuerza `Fallo` y nueva activación.
  - Firma MAVLink opcional por sesión (clave en el fichero de configuración, nunca en
    logs ni en la caja negra). Se diseña el punto de enganche en Fase 2 y se valida
    con SITL; no es requisito de vuelo hasta que el FC lo soporte con la clave
    configurada.
  - Los puestos de Cometa que comparten endpoint (SITL, MAVProxy) deben ser
    explícitos: el plan no asume un enlace dedicado.

### 3.7 Lecciones de pérdidas reales de dron (por qué insistimos en esto)

- **GPS glitch / interferencia**: el EKF puede tardar ~1 s en detectar varianza y
  disparar failsafe; el artículo del EKF failsafe de ArduPilot cita un incidente real
  con interferencia de una torre de radio
  (<https://ardupilot.org/copter/docs/common-ekf-inav-failsafe.html>). Por eso Cometa
  usa `EKF_STATUS_REPORT` como señal temprana y ante la duda `Hold/Land`.
- **GPS jamming/spoofing**: en un dron multirotor con ArduPilot, al perderse el GPS el
  EKF failsafe manda Land por defecto; conviene elegir a conciencia el
  `FS_EKF_ACTION` y saber qué modos no necesitan GPS (Stabilize/AltHold)
  (<https://ardudeck.com/blog/gps-jamming-spoofing-drone-what-to-do/>).
- **Setpoint erróneo en Follow-Me**: el issue real de PX4 `#22374` documenta un
  fly-off mientras estaba en Follow-Me; hay que validar unidades, saltos de objetivo
  y antigüedad antes de enviar cualquier setpoint.
- **Altura mal referenciada en Follow**: ArduPilot advierte que confundir
  `FOLL_ALT_TYPE` (relativa al home del líder vs absoluta vs terreno) hace que el
  seguidor vuele a una altura inesperada, y `FOLL_SYSID=0` significaba «sin líder»
  (antes «sigue al primero»): la configuración importa y debe verificarse.
- **Pérdida de enlace del GCS en GUIDED**: ArduPilot no mantiene el Guided
  indefinidamente sin setpoints (`GUID_TIMEOUT`); si el companion muere, el dron
  frena/queda en hover, y el GCS failsafe puede además mandar RTL. Cometa debe dejar
  de emitir y dejar que el FC actúe, no «reintentar a ciegas».
- **Falsos positivos de visión**: una detección errónea no debe mover el dron. La
  posición del objetivo pasa por umbral de confianza, coherencia temporal (N
  fotogramas), límite de salto y control de incertidumbre; si no, se trata como
  «objetivo perdido».

### 3.8 Qué hacen otros GCS y proyectos (qué copiamos y qué no)

| Sistema | Enfoque | Qué copiamos |
|---|---|---|
| ArduPilot Lua (`follow-target-send.lua`) | Publica `FOLLOW_TARGET` desde un líder | Referencia para alternativas de Follow, no dependencia |
| ArduPilot Follow mode | Líder por `FOLLOW_TARGET`/`GLOBAL_POSITION_INT`, offset 3D, `FOLL_DIST_MAX` → Hold | `DIST_MAX` y timeout → Hold; offsets en marco NED o heading |
| PX4 Follow-Me | `FOLLOW_TARGET` + `FLW_*`; **sin evitación de obstáculos** | Altura mínima, límite de aproximación, advertencia al piloto |
| QGroundControl / Mission Planner | Guided actions, planificación de misiones, panel de failsafes | Estructura de compuertas visibles y readback de misión |
| MAVSDK Offboard | Reenvío de setpoints a 20 Hz; prueba de vida ≥2 Hz | Latido de intención y watchdog |
| DroneKit Guided examples | `goto`, velocidad, yaw en Guided | Semántica de setpoints y ack |
| `gps` SAR (Teoría de la Búsqueda, Coast Guard) | Camino paralelo, expansión cuadrada, sector; factor de cobertura `W/S` | Patrones de `Search` y estimación de cobertura |

### 3.9 Seguimiento visual: qué es realista y con qué error

- Geolocalización monocular desde un UAV con cámara/gimbal: la intersección del rayo
  con el suelo (pinhole + actitud + gimbal) da metros de precisión si se conoce la
  altura; la literatura reporta errores de ~2-5 m con ruido de píxel de ~5-12 px,
  mejorando con filtro EKF/UKF y fusión temporal
  (<https://www.mdpi.com/2072-4292/18/23/4221>,
  <https://www.researchgate.net/publication/398145927_Vision-Based_Geolocation_of_Moving_Ground_Targets_Using_Kalman_Filtering_with_a_Gimbal_Camera_on_Board_a_UAV>).
- Implicaciones: el seguimiento visual **no** sirve como posición precisa para `Watch`
  a mucha distancia; usar la posición visual como **dirección/bearing** para mandar
  velocidad de persecución y como pista de posición con incertidumbre alta (filtro
  suave, velocidad limitada, `max_jump_m`). Para `Watch`/`Orbit`, preferir GNSS del
  objetivo (si lo hay) o la posición filtrada con radio de seguridad.
- La altura relativa `alt_m` del plan puede venir del DEM local: usar el mismo
  `DemStore` (`mission_plan::terrain_profile`) para pasar altura relativa a altura
  sobre terreno al intersectar el rayo; sin DEM, asumir altura `0` pero marcar
  incertidumbre.

### 3.10 Patrones de búsqueda y teoría de búsqueda

- Patrones estándar SAR: **parallel sweep (peine)** para áreas generales (ya existe
  `generate_survey_grid` en `mission_plan.rs:384-492`), **expanding square** desde un
  datum (para objeto reciente), **sector** con vértice en el datum
  (<https://www.gocivilairpatrol.com/media/cms/Simplified_Visual_Search_2013_FC4A2E0D1CFB4.pdf>,
  <https://www.mdpi.com/2504-446x/8/4/132>).
- **Factor de cobertura** = ancho de barrido / separación (`W/S`); con FOV de cámara
  y altura se estima el ancho de barrido en el suelo y se fija la separación con
  solape (p. ej. 70 % en sentido transversal) para no dejar huecos.
- La separación por defecto del `Search` debe derivarse de la altura + FOV + solape
  pedido (no un número mágico); el operador puede ajustarla, pero el plan avisa si
  `W/S < 1` (cobertura incompleta).

### 3.11 Marco regulatorio (EASA / AESA)

- Categoría abierta: VLOS obligatorio, altura máxima **120 m** sobre el terreno, no
  sobre aglomeraciones de personas; clases C0-C4 y subcategorías A1-A3
  (<https://www.easa.europa.eu/en/domains/drones-air-mobility/operating-drone/open-category-low-risk-civil-drones>,
  <https://www.easa.europa.eu/en/the-agency/faqs/drones-uas>).
- El modo autónomo **no** exime de nada: el piloto remoto mantiene la responsabilidad
  y debe poder retomar el control (nuestro takeover). No se ofrece BVLOS; las
  misiones quedan limitadas a VLOS y a los límites de sesión, con el techo de sesión
  acotado a 120 m y geocerca dentro de zonas permitidas (comprobar mapa AESA antes de
  volar en España).

### 3.12 Simulación: cómo se prueba de verdad

- **ArduPilot SITL** (`sim_vehicle.py`): arranca un Copter simulado y MAVProxy expone
  MAVLink por UDP (14550 por defecto); se puede conectar otra GCS con
  `--serial0=udpclient:<ip>:14550`. Existe imagen Docker con SITL precompilado que
  publica 14550 (<https://ardupilot.org/dev/docs/using-sitl-for-ardupilot-testing.html>,
  <https://discuss.ardupilot.org/t/run-simulator-sitl-using-pre-built-docker-image-with-your-gcs-macos-xquartz-tutorial/38688>).
- **PX4 SITL** + MAVSDK: para validar el mapeo OFFBOARD (prueba de vida 2 Hz,
  `COM_OF_LOSS_T`) y Return/Land. Requiere su propio perfil y no se mezcla con el
  SITL de ArduPilot.
- **MockVehicle** (ya en `mavlink.rs:1020-1271`): la primera línea de pruebas; rápido,
  determinista y sin dependencias externas. Se amplía para todos los fallos de la
  matriz (sección 8) y para medir tiempos (takeover, cese de setpoints).
- **HITL / banco**: primero hélices quitadas, luego dron atado o jaula, después vuelo
  VLOS cronometrado en zona despejada. La checklist se firma por sesión.

### 3.13 DJI Neo: por qué no entra en el Autopilot

- El enlace del Neo en Cometa es BLE (QuickConnect, servicio 0xFFF0) + Wi-Fi/DUML +
  vídeo HEVC; no hay MAVLink ni API pública de misión/waypoints usada por la app
  (`docs/DRIVERS.md`, `drivers/neo.rs`).
- El DJI Mobile SDK documenta misiones de waypoints e `IntelligentFlightManager` para
  modelos concretos, pero no consta el Neo 1 entre los modelos soportados para esas
  funciones (<https://developer.dji.com/doc/mobile-sdk-tutorial/en/>). Cometa es Rust
  de escritorio, no Android/iOS; añadir SDK móvil queda fuera de alcance.
- Por tanto, con el Neo el Autopilot **no** se ofrece: el panel muestra el motivo y
  se mantiene el control manual + RTH/geocerca del dron.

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
- ArduPilot Copter — Guided mode (`GUID_TIMEOUT`, `GUID_OPTIONS`):
  <https://ardupilot.org/copter/docs/ac2_guidedmode.html>
- ArduPilot Copter — Radio failsafe:
  <https://ardupilot.org/copter/docs/radio-failsafe.html>
- ArduPilot Copter — Battery failsafe (dos capas, `BATT_*_ACT`):
  <https://ardupilot.org/copter/docs/failsafe-battery.html>
- ArduPilot — Failsafe landing page (permanencia del modo tras failsafe):
  <https://ardupilot.org/copter/docs/failsafe-landing-page.html>
- MAVLink 2 — Message signing:
  <https://mavlink.io/en/guide/message_signing.html> ·
  <https://ardupilot.org/copter/docs/common-MAVLink2-signing.html>
- MAVSec (arXiv 1905.00265): riesgos de MAVLink sin autenticación:
  <https://arxiv.org/html/1905.00265v2>
- ArduPilot — SITL (`sim_vehicle.py`, UDP 14550, MAVProxy):
  <https://ardupilot.org/dev/docs/using-sitl-for-ardupilot-testing.html>
- ArduPilot SITL en Docker (imagen precompilada):
  <https://discuss.ardupilot.org/t/run-simulator-sitl-using-pre-built-docker-image-with-your-gcs-macos-xquartz-tutorial/38688>
- PX4 — Geofence:
  <https://docs.px4.io/main/en/flying/geofence>
- EASA — Categoría abierta (VLOS, 120 m) y FAQ UAS:
  <https://www.easa.europa.eu/en/domains/drones-air-mobility/operating-drone/open-category-low-risk-civil-drones> ·
  <https://www.easa.europa.eu/en/the-agency/faqs/drones-uas>
- DJI Mobile SDK — modelo de tutorial/aviones soportados:
  <https://developer.dji.com/doc/mobile-sdk-tutorial/en/>
- GPS jamming/spoofing y `FS_EKF_ACTION`:
  <https://ardudeck.com/blog/gps-jamming-spoofing-drone-what-to-do/>
- Geolocalización visual de objetivos con gimbal (precisión y filtros):
  <https://www.mdpi.com/2072-4292/18/23/4221>
- Patrones SAR (parallel, expanding square, sector) y cobertura `W/S`:
  <https://www.gocivilairpatrol.com/media/cms/Simplified_Visual_Search_2013_FC4A2E0D1CFB4.pdf> ·
  <https://www.mdpi.com/2504-446x/8/4/132>

---

## 16. Anexo A — Especificación matemática (para implementar sin ambigüedad)

Convenciones: distancias en metros, ángulos en radianes internos y grados solo en UI.
Para distancias < 5 km se usa un plano local ENU calculado con `atlas::project` /
`atlas::unproject` (o `Haversine` con `atlas::distance`, ya presente). El altitud de
los setpoints `GLOBAL_RELATIVE_ALT_INT` es relativa al home; la del plan es relativa
al origen del plan. Conversión explícita con la elevación del origen (DEM) y, si no
hay DEM, la del home.

### A.1 `Follow` (seguidor de un objetivo con posición)

- Entrada: `P_t` (lat/lon del objetivo), `V_t` (velocidad estimada por diferencias
  entre muestras), edad `age_t`, confianza `q_t`.
- Punto de escolta: si el objetivo tiene rumbo y `offset_mode = Heading`,
  `P_s = P_t + R(ψ_t) · (ofs_x, ofs_y)`; si no, `ofs` fijo en NED. Altura objetivo:
  `alt_s = clamp(alt_t + ofs_z, alt_min, max_alt)`; al ser `GLOBAL_RELATIVE_ALT`,
  convertir desde AMSL con la elevación del home.
- Error `e = P_s − P_d`; velocidad deseada
  `v_d = clamp(k_p · e + V_t_ff, −v_max, +v_max)` con `k_p = 0.6 s⁻¹`, `v_max =
  max_speed_ms` (por defecto 4 m/s), zona muerta 1.5 m, y rampa de aceleración
  `|Δv| ≤ 2 m/s²` por tick.
- Yaw: apuntar al objetivo si `look_at = true` (`atan2(E, N)`), con `max_yaw_rate`
  (p. ej. 0.6 rad/s).
- Puertas de objetivo: `age_t ≤ target_timeout_s` (p. ej. 2.0 s); `q_t ≥ 0.5`;
  detecciones coherentes en ≥ 3 fotogramas; salto `|P_t(k) − P_t(k−1)| ≤
  max_target_jump_m + v_max · Δt` (p. ej. 10 m) → si falla, se ignora la muestra y
  tras `target_timeout_s` → `Hold`.
- Proyección a geocerca: si `P_s` cae fuera, se proyecta a la frontera interior
  (margen 10 m) y se limita `v_d` para no cruzar; nunca se sigue al objetivo fuera de
  la geocerca.
- Pérdida: `Hold` + aviso; `Hold` mantiene altitud y posición actuales hasta que el
  piloto decida (`Goto`/`Watch`/`Rtl`/`Land`/desactivar).

### A.2 `Watch` (órbita/ROI)

- Centro `C` dentro de geocerca con margen ≥ `r + 20 m`; radio
  `r ∈ [r_min = 30 m, r_max = min(200 m, dist_to_fence(C) − 10 m)]`.
- Velocidad angular `ω = clamp(v_orb / r, −ω_max, ω_max)` con `v_orb = 3 m/s`,
  `ω_max = 0.5 rad/s`; velocidad tangencial `v_t = ω·r` en la dirección elegida;
  corrección radial `v_r = k_r (r − r_actual)` con `k_r = 0.4 s⁻¹`, saturada.
- Setpoint de posición/velocidad a 5-10 Hz; ROI = `C` (`DO_SET_ROI_LOCATION`) para
  que la cámara apunte al centro; yaw tangente salvo que el FC deba apuntar al ROI.
- Fallback: `DO_ORBIT` si el FC lo acepta; si no, misión `NAV_LOITER_TURNS` +
  `DO_SET_ROI_LOCATION`; si no, lazo de velocidad anterior.
- Si el centro se mueve (objetivo móvil), `ΔC ≤ 1 m/s` suavizado y `r` se recalcula
  sin saltos; si se pierde el objetivo → `Hold` con ROI en la última posición válida.

### A.3 `Search` (patrón + detección)

- Ancho de barrido `W = 2 · alt_agl · tan(FOV_horizontal / 2)`; solape por defecto
  `0.3` → separación entre líneas `S = W · (1 − 0.3)`. El operador puede ajustar `S`;
  si `W / S < 1` se muestra «cobertura incompleta» y se exige confirmación.
- Patrones: `parallel` (usa `generate_survey_grid` existente, ángulo configurable);
  `expanding_square` (desde un datum: tramos que crecen en un radio de paso `S`/2 cada
  dos giros, alternando 90°); `sector` (tramos radiales desde el datum separados por
  `S` a distancia `d`). Todos limitados por `MAX_WAYPOINTS`, geocerca y presupuesto de
  tiempo/batería.
- Presupuesto antes de empezar: longitud total `L = Σ tramos + retorno a home`;
  `t = L / v_cruise`; se rechaza si `t > max_mission_time_s` o si
  `soc_estimado_final < land_batt_pct + 5 %`. Estimación de batería conservadora:
  `necesario_pct = t · drenaje_ema`, con `drenaje_ema` medido en vuelo (media móvil
  de `−d(soc)/dt`); sin historial, valor por defecto pesimista y se avisa.
- Detección durante la misión: si el detector activo supera `conf ≥ umbral` en ≥ 3
  fotogramas y la proyección cae en la zona → `PauseMission`, evento `target` en caja
  negra y aviso; el piloto elige `Reanudar`, `Goto`/`Watch` al punto o `Rtl`.
- Reanudar: `DO_PAUSE_CONTINUE(1)` si el FC lo soporta; si no, `MISSION_SET_CURRENT`
  al siguiente waypoint; nunca se reinicia la misión desde cero sin avisar.

### A.4 Geocerca virtual (`fence.rs`)

- Cilindro: `d(C, home) ≤ R_max − margin_distance` y `alt ≤ alt_max −
  margin_alt`; **margen de aviso** al 80 % del radio y del techo (aviso, no aborto).
- Polígono (si se configura): punto dentro del anillo + distancia mínima a cada arista;
  predicción a 2 s con la velocidad actual (`p + v·2 s`) para detectar una salida
  inminente aun sin salir todavía; en el dateline se trabaja en coordenadas
  proyectadas del atlas o en ENU local, nunca con `lon` cruda.
- Límites de sesión por defecto (conservadores): `max_alt_m = 60`,
  `max_dist_m = 200`, `max_speed_ms = 4`, `max_mission_time_s = 180`,
  `rtl_batt_pct = 25`, `land_batt_pct = 15`, `target_timeout_s = 2.0`,
  `link_timeout_s = 4.0`, `takeover_stick = 0.15`.
- Regla de compatibilidad con el FC: `max_dist_m + 20 ≤ FENCE_RADIUS` y
  `max_alt_m + 10 ≤ FENCE_ALT_MAX`; si no se cumple, Autopilot no se activa.

### A.5 Batería y retorno

- `t_rtl = dist_home / v_cruise + max(0, alt_actual) / v_climb + 8 s de margen`;
  `necesario_pct = t_rtl · drenaje_ema`; si `soc − necesario_pct ≤ land_batt_pct + 5`
  → `Rtl`; si `soc ≤ land_batt_pct` → `Land`. Histéresis de 2 % y 3 s de persistencia.
- Sin home válido: nunca `Rtl`; `Hold` + aviso o `Land` según altitud y batería.

### A.6 Watchdogs

| Watchdog | Umbral | Acción |
|---|---|---|
| Intención del supervisor fresca | 300 ms | Ejecutor deja de emitir setpoints |
| Setpoint nuevo del controlador | 500 ms | Repetir el último válido (máx. 1 s) y luego `Hold`/asumir FC |
| Latido UI ↔ supervisor | 1 s | Supervisor se considera perdido; `stop` del driver pide modo manual |
| Confirmación `SetMode` | 1 s | `Fallo`; no se envía ni un setpoint |
| Confirmación de misión / ACK | 10 s (subida), 3 s (comandos) | `Fallo` + aviso; nunca `MISSION_START` si falla |

---

## 17. Anexo B — Escenarios de prueba concretos

Todos con tiempos acelerados cuando aplique; SITL salvo indicación.

| ID | Preparación | Acción | Resultado esperado |
|---|---|---|---|
| S1 | SITL armado y volando a 20 m, en zona libre | Activar `Goto` a 100 m y 25 m de altura | Converge a ≤3 m en el tiempo esperado, pasa a `Hold`, geocerca intacta |
| S2 | Punto a 400 m con `max_dist_m=200` | Pedir `Goto` ahí | Rechazado en la UI con motivo; cero setpoints enviados |
| S3 | En `Goto` | Cortar UDP 5 s | Cometa deja de emitir; GCS failsafe del SITL → RTL; al reconectar exige nueva activación |
| S4 | En `Goto` | Inyectar `EKF_STATUS_REPORT` con varianza alta | `Fallo` → `Hold`/`Land` según config; evento en caja negra |
| S5 | En vuelo | Forzar `soc` a 26 % y luego 15 % | `Rtl` al cruzar reserva; `Land` al cruzar umbral crítico |
| S6 | En `Goto` | Deflexión de stick 30 % durante 200 ms | Cese de setpoints ≤200 ms y petición de modo manual; `Fallo` |
| S7 | En `Goto` | Cambiar modo desde RC/SITL a RTL | Supervisor detecta modo inesperado, sale de `Activo`, registra motivo |
| S8 | Subida de misión a mock que altera un `x` | `upload_mission` + `MISSION_START` | Readback detecta la diferencia; la misión no arranca |
| S9 | Misión en vuelo | Subir otra misión | Rechazada (`mavlink.rs:499-504` ya lo hace; test permanente) |
| S10 | Misión de búsqueda con `photo=true` | Inyectar detección en wp 5 | Pausa, `Hold`, aviso; reanudar continúa y termina |
| S11 | `Follow` con objetivo a 2 m/s en recta | 60 s de seguimiento | Distancia dentro de [mín, máx], sin sobrepaso > 5 m, altitud en rango |
| S12 | `Follow` | Objetivo salta 100 m un fotograma y luego desaparece | Salto ignorado; al pasar `target_timeout_s` → `Hold` + aviso |
| S13 | `Watch` radio 40 m a 25 m | 3 órbitas | Radio real 40 ± 3 m, yaw/ROI estables, sin salir de geocerca |
| S14 | Centro dentro de geocerca pero órbita cruza el borde | Iniciar `Watch` | Radio reducido automáticamente o `Hold`; nunca cruza |
| S15 | Sesión adicional con otro sysid / segunda GCS | Inyectar HEARTBEAT ajeno y cambio de sysid | `Fallo`, sin setpoints, nueva activación necesaria |
| S16 | `Mission` con trayectoria sobre una loma del DEM | Validar plan | Aviso de margen de despeje; no arranca sin confirmación explícita |
| S17 | `Search` sobre 300×300 m con detección desactivada | Completar patrón | Cobertura completa; retorno a home con batería de margen |
| S18 | Cierre de la app en mitad de `Goto` | `stop()` | Deja de emitir y pide modo manual; SITL entra en failsafe si no llega |

---

## 18. Anexo C — Checklist de banco y vuelo inicial (manual)

1. **Estático (hélices fuera)**: `SetMode` GUIDED/AUTO ↔ vuelta a manual; leer y
   verificar parámetros del FC; comprobar que `dry` bloquea todo y que el panel
   muestra el motivo correcto con Neo/CRSF/Betaflight.
2. **Banco con hélice de prueba / dron atado**: `Goto` a 2 m de altura y 5 m de
   distancia; `TOMAR CONTROL` con stick; aterrizar con `Land` y con RTL; revisar la
   caja negra de la sesión (todas las transiciones con motivo).
3. **Vuelo VLOS cronometrado** (zona despejada, <60 m de radio, <120 m de altura,
   piloto listo para tomar el control, batería >60 %): `Goto`, `Follow` a paso lento,
   `Watch` de 2 órbitas, `Rtl` final; comprobar altura/velocidad reales contra límites.
4. **Antes de cada vuelo**: comprobar zona permitida (AESA), viento, personas, seguro,
   registro de operador, batería, home y geocerca; anotar versión y hash del exe.
5. **Después**: copiar caja negra y telemetría, revisar avisos, apuntar lo que falló y
   abrir incidencia con el evento exacto del JSONL.




