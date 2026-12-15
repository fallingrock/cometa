# Autopilot IA Universal — PLAN FINAL (rev. 3)

> **Propuesta histórica.** El [plan vigente de Cometa Autopilot](README.md) sustituye la premisa de control universal por una evaluación por maniobra y equipo.

> **Sustituido por el plan perfecto (rev. 4):**
> [`2026-12-15-autopilot-plan-perfecto.md`](2026-12-15-autopilot-plan-perfecto.md).
> Este documento se conserva como borrador de arquitectura; el plan perfecto
> incorpora las correcciones de la revisión hostil y la guía de montaje.

> **Decisión de José:** el Autopilot tiene que servir para **cualquier dron enchufado** y
> al final **suplanta los controles a mano por IA**, sí o sí.
> Este documento sustituye a [`2026-12-15-autopilot.md`](2026-12-15-autopilot.md)
> (rev. 2, investigación previa); conserva su análisis de MAVLink/failsafes y lo
> replantea sobre una base más universal y segura.

---

## 0. Resumen ejecutivo

**Qué se construye:** un **Piloto IA** dentro de Cometa que vuela *cualquier* dron que
Cometa pueda controlar a mano. No depende de que el dron tenga modos autónomos
(ArduPilot GUIDED/AUTO, DJI Fly, etc.): la IA **ocupa el lugar de los sticks**. Calcula
lo que haría un piloto (roll, pitch, throttle, yaw) y los drivers lo envían por el
mismo canal por el que hoy salen el gamepad y el teclado:

| Driver | Canal de sticks que ya existe | Frecuencia | Telemetría que ya hay |
|---|---|---|---|
| DJI Neo (DUML/SWUDP) | Canales 11 bits 364–1684 (`neo.rs:2608` `compute_controls`, `flight.rs:102` `mode2_to_channels`) | 20 Hz | OSD GPS/altura/rumbo/velocidad/batería/sats/home, `gohome_state` |
| ELRS / CRSF | Canales CRSF (AETR 16 ch) (`crsf.rs:201` `build_channels`, 100 Hz) | 100 Hz | Telemetría CRSF (attitude/GPS/batería) hacia el módulo |
| Betaflight (MSP) | `MSP_SET_RAW_RC` en µs AETR (`betaflight.rs:688-721`, `stick_channels:770`) | 25–50 Hz | `MSP_ATTITUDE`, `MSP_RAW_GPS`, `MSP_ALTITUDE`, `MSP_ANALOG`, `MSP_STATUS` |
| MAVLink (ArduPilot/PX4) | `MANUAL_CONTROL` (`mavlink.rs:646-672`, 20 Hz) | 20 Hz | HEARTBEAT, ATTITUDE, GLOBAL_POSITION_INT, SYS_STATUS, GPS_RAW_INT, HOME_POSITION |
| Futuros drivers | Si aceptan sticks y publican `Snapshot` | — | — |

**Tres capas con responsabilidades separadas:**

1. **IA (percibe y decide)** — detección ONNX ya existente (persona, vehículo, animal,
   fuego/humo, copas…), seguimiento de objetivos, GNSS del piloto, y un **motor de
   comportamientos** determinista: `Hover`, `Goto`, `Follow`, `Watch`, `Search`,
   `Return`, `Land`. La IA produce una **intención de vuelo** (velocidad deseada
   NED + rumbo + altitud), nunca canales ni setpoints crudos.
2. **Piloto virtual / Fly-by-Wire (control clásico, puro)** — convierte la intención
   en **sticks normalizados** (`roll, pitch, throttle, yaw`) mediante lazos PID en
   cascada sobre la telemetría, con un modelo de respuesta por dron calibrable.
3. **Supervisor de seguridad (fuera de la IA, puro)** — autoriza o veta cada envío,
   impone límites duros (geocerca virtual, techo, velocidad, batería, tiempo, enlace,
   objetivo perdido, coherencia de respuesta), y **devuelve el control al piloto en
   un gesto**. Ni la IA ni un modelo de lenguaje pueden saltárselo.

**Cómo se "suplanta" el control manual:** se añade un **árbitro** en el punto por donde
todos los drivers leen los ejes (`Shared`, `neo.rs:416`; hoy cada driver llama a
`shared.gamepad.read_full()` y `shared.keyboard.read()` por su cuenta:
`neo.rs:2612,2637`, `mavlink.rs:651,655`, `crsf.rs:227`, `betaflight.rs:690-691`).
Con el Piloto IA activo, esa lectura devuelve los ejes de la IA; cualquier desviación
del piloto por encima del 15 % o el botón «TOMAR CONTROL» devuelve la lectura manual en
el mismo tick. El piloto conserva el mando físico y el botón de pánico.

**Seguridad primero (resumen):** la IA **nunca arma ni despega** (eso es del piloto);
el supervisor vuela con límites más estrictos que los del dron; si Cometa o la IA
fallan, cada driver entra en una **postura segura por driver** (no simplemente
silencio) y se apoya en los failsafes nativos cuando existen; todo se registra en una
caja negra reproducible. El detalle por driver (Betaflight MSP OVERRIDE, CRSF, Neo,
MAVLink) está en la sección 4.

**Qué NO se hace:** no se confía el control a un modelo VLA/LLM de extremo a extremo
(la investigación 2026 demuestra capacidades, pero no garantías de seguridad); no se
vuela sobre personas, BVLOS ni por encima de 120 m; no se promete evitación de
obstáculos sin sensores; no se toca el vuelo manual ni los failsafes del Neo.

---

## 1. Por qué sticks y no modos nativos (universalidad)

- Los modos autónomos nativos solo existen en algunos: ArduPilot/PX4 los tienen; el
  DJI Neo 1 no expone misión/waypoints (su enlace es BLE + Wi-Fi/DUML propietario y
  Cometa solo lo vuela a sticks), y Betaflight solo obedece RC/MSP.
- El **stick es el único idioma común** de todos los drivers que Cometa ya maneja
  (`driver.rs:68-162`, `DriverSession`): si un dron se puede volar a mano desde Cometa,
  la IA puede volarlo con el mismo canal.
- Los modos nativos siguen siendo valiosos como **capa de seguridad** (RTH del Neo,
  GCS failsafe / EKF failsafe / geocerca de ArduPilot/PX4, GPS Rescue de Betaflight si
  está configurado). Se verifican si existen y se usan como respaldo; no son requisito.
- En MAVLink se puede, más adelante, usar un **backend nativo opcional** (GUIDED/AUTO)
  para movimientos más precisos (sin la dinámica del stick), compartiendo la misma
  intención y el mismo supervisor. La ruta universal (sticks) es la primaria.

---

## 2. Punto único de inyección: el árbitro de ejes (`Shared`)

### 2.1 Estado actual (evidencia)

- `Shared` (`crates/core/src/drivers/neo.rs:416`) guarda `gamepad: Arc<dyn
  GamepadProvider>` (`sticks.rs:127`), `keyboard: Keyboard` (`neo.rs:387`) y
  `controls`/`snapshot`.
- Los drivers leen el mando directamente:
  - Neo: `compute_controls` (`neo.rs:2608-2680`) lee pad/teclado y luego aplica gates
    de neutral, botones, aterrizaje, `pilot_axes` y `mode2_to_channels`.
  - CRSF: `build_channels` (`crsf.rs:201-260`) exige `pad` presente con `slot` activo
    y `ready_to_arm`; si no, pone `dry=true` y canales seguros.
  - Betaflight: bucle MSP (`betaflight.rs:688-721`) lee pad/teclado y envía
    `MSP_SET_RAW_RC`.
  - MAVLink: `want_sticks` (`mavlink.rs:646-672`) lee pad/teclado y envía
    `MANUAL_CONTROL` 20 Hz si `!dry`.
- No existe hoy ningún punto intermedio: cada driver decide por su cuenta.

### 2.2 Diseño: `PilotInput` + `PilotArbiter` en `Shared`

Nuevo módulo `crates/core/src/pilot/` (o dentro de `autopilot::input`):

```rust
pub struct StickFrame {
    /// Ejes normalizados [-1,1] en marco del piloto: roll, pitch, throttle, yaw.
    pub axes: [f64; 4],
    pub gimbal: f64,
    /// Instante de emisión (monotónico del proceso).
    pub at: Instant,
    pub generation: u64,
}

pub enum Source { Manual, Ai, SafePosture, Neutral }

pub struct PilotInputs {
    /// Ejes que escribe la IA (solo si el supervisor está en `Activo`).
    ai: Mutex<Option<StickFrame>>,
    /// Última postura segura por driver (para fallos internos).
    safe: Mutex<StickFrame>,
    pub takeover_axes: f64,      // 0.15 por defecto
    pub stale_ai: Duration,      // 250 ms: la IA dejó de latir
    pub stale_manual: Duration,  // 250 ms: teclado
}
```

`Shared::pilot_frame(now) -> (StickFrame, Source)`:

1. Lee el mando/teclado manual (sin cambiarlo). Si algún eje manual supera
   `takeover_axes` (o hay botón de pánico/tomar control) → **cancelar IA** (marcar
   `AiState::Takeover`), devolver `Manual`.
2. Si la IA está habilitada por el supervisor y `at` es fresco (`≤ stale_ai`) →
   devolver `Ai`.
3. Si la IA estaba activa pero su frame caducó → **postura segura** (sección 4):
   roll/pitch/yaw a centro, throttle a `hover_throttle` (no a cero) durante
   `grace` (300 ms) y aviso al piloto; después, lo que decida el supervisor
   (`Hold`/`Return`/`Land`) o el fallback del driver.
4. Si no hay mando ni IA → `Manual` (que ya es neutro).

Cada driver sustituye sus lecturas directas por este método. **No se toca** la lógica
de armado/desarmado, la puerta de neutral, el `dry` de SEGURO ni los botones: siguen
siendo del piloto físico. La IA solo puede escribir la **postura de vuelo** cuando el
dron ya está armado/en vuelo y el supervisor está en `Activo`.

### 2.3 Cambios por driver (concretos)

| Driver | Cambio mínimo | Seguridad específica |
|---|---|---|
| **Neo** (`neo.rs:2608`) | En `compute_controls`, si el árbitro devuelve `Ai`, usar esos ejes cuando `!dry` y la puerta de neutral esté abierta. Sin IA: idéntico a hoy. | Botones (despegue, aterrizaje, gimbal) siempre del mando. Si la IA caduca, postura segura → el motor sigue mandando keepalive y el Neo no entra en error; el supervisor decide `Hold`/`RTH`. |
| **CRSF** (`crsf.rs:201`) | Refactorizar `build_channels` para recibir los ejes del árbitro cuando `active_slot` ya está confirmado; el armado/neutral/`ready_to_arm` sigue mirando solo el mando físico. | Cometa **es** el mando (módulo ELRS). Si la IA caduca o la app muere, el módulo deja de recibir canales → failsafe del receptor del dron (configurar en el FC). Mientras Cometa viva, la IA solo actúa con `active_slot` del piloto. |
| **Betaflight** (`betaflight.rs:688`) | Leer del árbitro; seguir enviando `MSP_SET_RAW_RC` continuamente. Nunca usar el modo «MSP como único receptor»: solo **MSP OVERRIDE** con el receptor real y los AUX de ARM y kill en switches físicos. | Ver 4.3: en 4.5.x/2025.12.x si el companion deja de enviar se **congelan los últimos valores**; la postura segura debe emitirse de forma continua, y el piloto tiene un switch físico de MSP OVERRIDE para recuperar el control al instante. |
| **MAVLink** (`mavlink.rs:646`) | `MANUAL_CONTROL` con los ejes del árbitro; seguir sin tocar el canal de modo. | El piloto físico puede recuperar el control con el interruptor de modo de su RC; el supervisor detecta el cambio de modo y sale de `Activo`. En ArduPilot se trata como entrada de piloto; el mapeo de `MANUAL_CONTROL` en PX4 se valida en SITL (si no responde en manual/ALTCTL, se usa `RC_CHANNELS_OVERRIDE`). El backend nativo OFFBOARD llega después. |
| **Futuro** | `driver.rs` añade a `Capabilities` los flags `sticks_tx`, `telemetry_position`, `telemetry_attitude`, `telemetry_altitude`, `telemetry_battery`, `native_rth`, `native_fence`. Un test de contrato obliga a pedir los ejes a `Shared::pilot_frame`. | Sin posición ni rumbo no hay autonomía de posición: se limitará a un modo `Assist` o se dirá que no. |

### 2.4 Invariante de universalidad

> **Si un driver puede mandar sticks y publicar posición + altura + rumbo, el Piloto IA
> puede volarlo.** Todo lo demás son límites/calidad (sección 6) que se anuncian en la UI.

---

## 3. Piloto virtual universal (Fly-By-Wire)

### 3.1 Intención de vuelo (salida de la IA, entrada del control)

```rust
/// Todo en NED local (metros) relativo al home, o en lat/lon cuando aplique.
pub struct FlightIntent {
    pub velocity_ned: [f64; 3],     // deseado en m/s (tierra: 0)
    pub yaw_rate_rad_s: f64,        // o rumbo objetivo; -1 = mantener
    pub altitude_target_m: Option<f64>, // altura relativa al home
    pub max_speed_scale: f64,       // 0..1 factor del techo de velocidad
}
```

Los comportamientos producen velocidad deseada y rumbo; el supervisor filtra y limita
antes de que el piloto virtual la convierta en sticks.

### 3.2 Lazos de control (en `pilot/control.rs`, puro y determinista)

Se ejecuta en el hilo del driver a la frecuencia de envío (20–100 Hz), con la última
telemetría fresca (`osd_age_s ≤ 250 ms`):

1. **Horizontal (posición → velocidad → inclinación):**
   - Entrada de `Goto`/`Follow`/`Hold`: posición deseada `p_d` (lat/lon).
     `e_pos = p_d − p_actual` (ENU local); `v_d = clamp(k_p · e_pos + v_ff,
     −v_max, v_max)` (feed-forward = velocidad del objetivo en Follow).
   - `Hold`/`Watch`: `v_d` viene directo de la intención.
   - Velocidad medida `v_actual` (OSD `vgx, vgy`, ya en m/s). Error de velocidad →
     `a_d = k_v · (v_d − v_actual)` con PI (anti-windup, saturación).
   - **Tilt deseado** → `a_d` ≈ `g · tan(tilt)` por eje: `tilt_roll = atan(a_y/g)`,
     `tilt_pitch = atan(a_x/g)` (marco cuerpo tras rotar por yaw).
   - Stick = `tilt / max_tilt_deg` escalado por `gain_tilt`, acotado a
     `max_stick_tilt` (p. ej. 0.6) para no saturar el FC ni pedir actitudes agresivas.
   - `AxisResponse` (por dron, calibrable): `k_tilt` real (aceleración por unidad de
     stick) y `tau` (retardo). Defaults conservadores: `k_tilt = 0.4·g` por stick
     completo, `k_v = 1.2 s⁻¹`, `k_p = 0.35 s⁻¹`. El lazo produce sticks suaves con
     rampa (`|Δstick| ≤ 0.15` por tick a 20 Hz).
2. **Altura (altitud → velocidad vertical → throttle):**
   - `e_z = alt_target − alt_actual`; `vz_d = clamp(k_z · e_z, ±vz_max)` con
     `vz_max = 1.5 m/s` (descenso suave).
   - `throttle = hover_throttle + k_thr · (vz_d − vz_actual)` + integral pequeña; la
     salida se acota a `[hover − 0.35, hover + 0.35]` y la velocidad de giro del
     throttle a `0.05/tick`.
   - `hover_throttle` se **aprende** en vuelo manual (media de throttle cuando
     `|vz| < 0.3 m/s` y `in_air`) con valor inicial 0.5 y límites 0.25–0.75. Se
     persiste por perfil de dron en `settings.json` (clave `ai_profiles`).
3. **Rumbo (yaw):**
   - `e_yaw = wrap(ψ_d − ψ_actual)`; `yaw_stick = clamp(k_yaw · e_yaw + ff, ±1)`
     con `k_yaw = 0.8 s⁻¹` y `yaw_rate_max = 0.6 rad/s`. En `Follow`/`Watch`, `ψ_d`
     apunta al objetivo si `look_at_target`.
4. **Salida:** `StickFrame` normalizado en el marco del piloto (los mismos ejes que
   escribe el mando; el mapeo de modo/inversiones/gain/expo de cada driver no se toca
   porque el frame ya va en ejes canónicos antes de ese proceso). La IA usa su propio
   perfil de ganancia (sin deadzone ni expo del mando) y los límites del supervisor.

### 3.3 Respuesta y seguridad de lazo cerrado

- **Monitor de coherencia:** cada tick se compara lo pedido con lo medido
  (`v_actual` vs `v_d`, `alt` vs `alt_target`, `ψ` vs `ψ_d`). Si el error persiste
  por encima de umbrales (p. ej. 3 m o 1.5 m/s durante 1.5 s) → `Abortar` con motivo
  (stick saturado, viento, FC no responde). Esto detecta desde un canal mal mapeado
  hasta una hélice perdida.
- **Calibración por dron (wizard en banco/atado):** con el piloto al mando, pequeños
  escalones de pitch/roll/yaw/throttle a altura segura; mide `k_tilt`, `k_thr`,
  `k_yaw`, `tau` y `hover_throttle`; guarda un `AiProfile` por (driver, vehicle_id).
  Sin perfil, se usan los defaults conservadores y el supervisor limita a `v_max`
  menor. En `demo_sim` la calibración se valida con el modelo de la demo.
- **Frecuencia y latencia:** intención 10–30 Hz; lazo interior a la frecuencia de envío
  del driver. La telemetría más vieja que 250 ms congela la salida; > 1 s → postura
  segura/aborto.
- **Nada de saltos:** toda salida pasa por rampas (`slew`), saturación por eje, y
  `Hold` cuando la intención es cero.

---

## 4. Seguridad por driver (lo que cada enlace exige de verdad)

### 4.1 Matriz de postura segura y failsafe nativo

| Driver | Si la IA/Cometa falla | Failsafe nativo del dron | Acción segura de Cometa |
|---|---|---|---|
| Neo | Se dejan de mandar sticks; el keepalive/presencia sigue mientras el proceso viva | RTH/geocerca/batería del Neo (`gohome_state`, `GOHOME` en `flight.rs:19`), probados en banco (`--firefight`) | Postura `Hold` (roll/pitch/yaw centro, throttle = hover) y aviso; si no hay recuperación, `RTH` nativo si el dron está sano, o `ATERRIZAR` con throttle mínimo |
| CRSF | El módulo ELRS deja de recibir canales de Cometa | Failsafe del receptor/FC configurado por el piloto (no pulses → RTL/Land; verificar en bench) | Mientras viva, la IA sigue enviando postura segura; si muere el proceso, el receptor entra en failsafe |
| Betaflight | **Cuidado:** en 4.5.x y 2025.12.x el FC **retiene indefinidamente** los últimos valores MSP si el companion calla; en 2026.6+ vuelve al receptor a los 300 ms (`RX_MSP_RC_FRAME_FRESH_MS`) | MSP OVERRIDE con switch físico del piloto + ARM/kill en canales del receptor; `msp_override_failsafe = OFF` | **Nunca callar en caliente:** ante fallo interno, emitir de forma continua postura segura (actitud neutra + throttle reducido) hasta que el piloto quite MSP OVERRIDE o aterrice; el piloto recupera con el switch físico |
| MAVLink | Se dejan de mandar `MANUAL_CONTROL`; el FC hace GCS failsafe (`FS_GCS_ENABLE`/`FS_GCS_TIMEOUT`) o EKF/batería/geocerca si están configurados | Failsafes ArduPilot/PX4 y fences (verificar `PARAM_*` si el driver los soporta) | Postura `Hold`; si el enlace/modo cambia, el supervisor sale de `Activo`; el piloto físico recupera con su interruptor de modo |

### 4.2 Betaflight: la configuración que hace segura la suplantación

Fuente: Betaflight, *Controlling Betaflight From a Companion Computer Over MSP*
(<https://betaflight.com/docs/wiki/guides/current/MSP-Companion-Computer-Control>).
Conclusiones que el plan **exige** y la UI verificará (lectura de configuración si es
posible y checklist guiada):

- Configuración **2 (MSP override)**, nunca 1 (`RX_MSP` como único receptor): un
  receptor real sigue aportando todos los canales; solo roll/pitch/throttle/yaw (máscara
  `msp_override_channels_mask = 15`) pasan por MSP.
- **ARM y kill switch en canales del receptor** (AUX reales, fuera de la máscara):
  la IA no puede armar ni desarmar. ARM nunca en un canal controlado por MSP.
- `msp_override_failsafe = OFF` (por defecto): perder el RC del piloto sigue
  disparando el failsafe normal.
- El piloto enciende **MSP OVERRIDE** con un switch físico: al apagarlo recupera sus
  canales al instante. Es el «TOMAR CONTROL» físico, además del de Cometa.
- La máscara del FC y la que asume Cometa deben coincidir; la UI lo comprueba en
  preflight (si no puede leerla, checklist obligatoria con `MSP_RC` de vuelta, hélices
  quitadas).
- En firmware 4.5.x/2025.12.x **no se puede dejar de emitir** (congela el último
  comando): postura segura continua; en 2026.6+ hay caída al receptor a 300 ms.
- Frecuencia continua de 25–50 Hz (el driver ya envía `MSP_SET_RAW_RC` a intervalo
  fijo; revisar el bucle `betaflight.rs` y hacer que el envío sea a ritmo constante).
- GPS/altitud: solo hay posición si hay GPS y barómetro; si faltan, la IA no ofrece
  `Goto`/`Hold` posicional (como mucho `Assist` de actitud) y la UI lo dice.

### 4.3 CRSF / ELRS

- `build_channels` (`crsf.rs:201-260`) exige mando presente y `ready_to_arm` para
  activar el envío; el `active_slot` y la confirmación de neutral son del **piloto
  físico**. La IA se engancha solo cuando `active_slot` ya está confirmado (dron
  armado/en vuelo) y el supervisor está `Activo`.
- Al ser Cometa la emisora, el takeover manual es el stick del mando de Cometa
  (>15 %), el botón «TOMAR CONTROL» y el pánico. La telemetría del módulo ELRS
  (GPS/actitud/batería) llega por CRSF según el firmware del FC; sin ella no hay
  modos posicionales.
- Configurar en el FC del dron el failsafe del receptor (sin pulsos → RTL/Land) y
  probarlo con hélices quitadas antes de volar con IA.

### 4.4 DJI Neo

- Es el driver verificado en hardware. La IA escribe los mismos canales 11-bit
  (`mode2_to_channels`, `flight.rs:102`) que el mando; los botones y flujos de
  despegue/aterrizaje/`ATERRIZAR YA` siguen siendo del piloto.
- No hay aterrizaje automático fiable: `ATERRIZAR` se implementa con throttle mínimo
  sostenido como ya hace el piloto manual (`flight.rs:13-14`, `THROTTLE_MIN_STICKS`).
- Failsafes propios del dron (batería, geocerca, RTH) y virtuales de Cometa se suman:
  la IA nunca manda sticks fuera de la geocerca virtual aunque el objetivo esté fuera.

### 4.5 MAVLink

- `MANUAL_CONTROL` se convierte en RC override en ArduPilot; no se tocan canales de
  modo/AUX (ArduPilot advierte de no mezclar el canal de modo con el joystick,
  <https://github.com/ArduPilot/ardupilot/issues/33161>). El piloto físico conserva su
  RC: si cambia el modo con el interruptor, el supervisor detecta el modo inesperado y
  sale de `Activo`.
- Si existe `FS_GCS_*`, `FENCE_*`, `FS_EKF_*` o `BATTERY` configurados, se **leen y
  verifican** (`PARAM_REQUEST_READ`/`PARAM_VALUE`); si faltan, la UI lo advierte y los
  límites virtuales de Cometa pasan a ser más estrictos. Con firma MAVLink 2
  disponible, se ofrece por sesión (clave fuera de logs).
- Cerrar el hueco de `ingest` (`mavlink.rs:737-788`): toda telemetría debe venir del
  `sysid` del vehículo identificado o se descarta; un segundo GCS o cambio de sysid a
  mitad de sesión → `Fallo`.

---

## 5. La IA: percepción y decisión

### 5.1 Percepción (ya hay base en Cometa)

- **Detección ONNX** existente (`crates/core/src/detect.rs`, biblioteca y tienda de
  modelos): persona, vehículo, animal, fuego, humo, etc.; cajas + clase + confianza por
  fotograma.
- **Seguimiento** (`encounters.rs`, `EncounterTracker`) para identidad temporal y
  conteo; se añade `TargetTracker` con: bbox → dirección en cámara → posición estimada
  en tierra (intersección del rayo con el plano de altitud/DEM usando FOV y actitud/
  gimbal) + incertidumbre. La precisión realista documentada es de metros (±2–5 m con
  filtros; ver plan rev. 2, sección 3.9); por eso el seguimiento visual usa
  *bearing/velocidad* y el GNSS del objetivo cuando exista.
- **GNSS del piloto** (`position.rs`, `Fix` con precisión/HDOP) como objetivo de
  `Follow` cuando se elige «seguirme».
- **Fusión:** el objetivo se representa como `TargetObservation { lat, lon, age,
  confidence, uncertainty_m, class, id }`; si la incertidumbre o el salto superan
  umbrales, se rechaza la muestra y se cuenta como «objetivo perdido».
- No hace falta un modelo nuevo para el MVP: los modelos actuales cubren persona,
  vehículo y animal. Los modelos de la tienda se añaden sin tocar la arquitectura.

### 5.2 Motor de comportamientos (determinista)

| Comportamiento | Entrada IA | Intención de vuelo | Seguridad particular |
|---|---|---|---|
| `Hover` / `Hold` | ninguna | v = 0, altitud actual | posición sostenida; si la posición se degrada, `Land` suave |
| `Goto` | lat/lon + alt | velocidad hacia el punto, yaw opcional | punto dentro de geocerca; `v_max`; llega a 2 m y pasa a `Hover` |
| `Follow` | objetivo GNSS/detección | punto de escolta (detrás a `dist`, altura `alt`) | nunca seguir fuera de geocerca; pérdida > 2 s → `Hover`; salto > 10 m ignorado |
| `Watch` | centro (lat/lon) | órbita de radio fijo; yaw al centro | radio mínimo 30 m; centro dentro de geocerca con margen; pérdida → `Hover` |
| `Search` | polígono + patrón | waypoints de barrido (reutiliza `generate_survey_grid`, `mission_plan.rs:384-492`) | solape W/S ≥ 1; presupuesto de batería y tiempo; al detectar → `Hover` + aviso y decisión del piloto |
| `Return` | home | volver a home a `rth_alt` (o RTH nativo si está verificado) | siempre permitido; si no hay home, `Hover`/`Land` |
| `Land` | ninguna | descenso vertical controlado | throttle mínimo sostenido; aviso si no baja |

- Comportamientos = máquina de estados con prioridades: `pánico > supervisor >
  piloto > IA`. El piloto puede cambiar de comportamiento en caliente sin desactivar.
- **Comandos en lenguaje natural (opcional):** el chat/LLM existente (`chat.rs`,
  `llm.rs`) puede traducir una frase a una **propuesta estructurada** («sigue a ese
  coche», «vigila esa casa», «busca personas en esta zona» → `{behavior, params,
  target_class, area}`). El piloto la confirma; el supervisor valida límites. El LLM
  **nunca** escribe sticks ni elige ganancias.
- **VLA / aprendizaje (investigación 2026):** existen Vision-Language-Action para UAV
  (AutoFly ICLR 2026, AerialVLA, VLN-Pilot, RaceVLA, CognitiveDrone) y pilotos con RL
  campeones del mundo (Swift, *Nature* 2023, Kaufmann et al.). Son prometedores pero
  no dan garantías de seguridad en tiempo real ni sustituyen al límite duro; el plan
  los deja como **experimento opcional**, primero en `demo_sim`, siempre por debajo
  del supervisor. El control de vuelo real es clásico y verificable.

### 5.3 Qué significa «la IA suplanta los controles a mano»

- Mientras `AiPilot` está `Activo`, el piloto **no** conduce: sus ejes manuales no se
  envían; los ejes que van al dron son los del piloto virtual. El HUD lo muestra
  (`AI PILOT · SEGUIR`) y el mando queda armado para el takeover.
- Un gesto manual (stick > 15 %, `TOMAR CONTROL`, pánico o interruptor físico del
  piloto) **anula** la IA y devuelve el control sin pedir confirmación.
- La IA **no** arma, no despega y no cambia de modo de vuelo; el piloto prepara el
  dron (armado + despegue manuales o el asistente actual), activa la IA en vuelo y la
  desactiva cuando quiera.

---

## 6. Matriz de capacidades y límites por dron

| Capacidad requerida | Neo | CRSF | Betaflight | MAVLink |
|---|---|---|---|---|
| Sticks (canal de vuelo) | Sí | Sí | Sí (MSP override) | Sí (`MANUAL_CONTROL`) |
| Posición GNSS + altura + rumbo | Sí (OSD) | Según FC | Si hay GPS + baro | Sí |
| Batería | Sí | Según FC | Sí (MSP_ANALOG) | Sí |
| Failsafe nativo | RTH/geo/batería del Neo | El del FC (configurar) | MSP override switch + GPS Rescue opcional | Fences/FS del FC |
| Nivel IA máximo | `Full` (posicional) | `Full` si telemetría completa | `Full` con GPS; si no, `Assist`/`None` | `Full` |
| Pilotaje IA | Fases 1–5 | Fases 1–5 | Fases 1–5 con checklist MSP | Fases 1–5 (+ backend nativo opcional) |

Si una fila falta, la UI muestra el motivo y ofrece como máximo el nivel que sí se
puede garantizar. La matriz se calcula al conectar, no es estática.

---

## 7. Supervisor de seguridad universal

### 7.1 Estados

`NoDisponible → EnTierra → Listo → Activo(mode) → Pausa / Abortando → Fallo → EnTierra`.
Solo `Activo` permite que el árbitro devuelva `Source::Ai`. El resto devuelve `Manual`
o `SafePosture` (según driver y fallo).

### 7.2 Compuertas para activar (todas visibles y en verde)

1. Driver con `sticks_tx` y telemetría mínima: posición, altura, rumbo, batería
   (o el nivel lo permite).
2. En vuelo o en tierra armado con altura segura (no se activa con el dron desarmado).
3. Enlace y telemetría frescos (`osd_age_s ≤ 250 ms`, `link_age_s ≤ 1 s`).
4. GPS/fix sanos: sats ≥ `min_sats` (12 por defecto), HDOP aceptable, home presente.
5. Batería con margen (≥ `rtl_batt_pct` + 10 %) y un perfil de respuesta disponible
   (o defaults conservadores aceptados).
6. Límites de sesión configurados y compatibles con el FC (si el FC expone geocerca/
   fences se leen; si no, los virtuales son los únicos y se muestran así).
7. Modo del FC/dron en un modo manual compatible (Neo/CRSF/Betaflight: stabilizado/
   alt-hold; MAVLink: ALT_HOLD/LOITER/POSHOLD/STABILIZE; nunca un modo autónomo que
   pelee con nosotros).
8. Sin pánico activo, sin aterrizaje en curso, sin dual-GCS/sysid ajeno.

### 7.3 Abortos (matriz)

| Condición | Detección | Acción |
|---|---|---|
| Takeover manual | stick > 15 % 150 ms / botón | Salir de `Activo`, `Manual` inmediato, registro |
| Enlace/telemetría caducado | `link_age_s` / `osd_age_s` | `SafePosture`; si vuelve, exige nueva activación |
| IA sin frame fresco | `PilotInputs::stale_ai` | `SafePosture` 300 ms → `Hover` o lo que decida el supervisor; aviso |
| Batería ≤ reserva / crítica | `batt.soc`, voltaje | `Return` / `Land` (o nativo si verificado) |
| Geocerca virtual (80 % / borde) | cálculo en `pilot/fence.rs` | Corregir intención dentro; borde → `Return`; sin home → `Hover`/`Land` |
| Techo / velocidad / tiempo | OSD y reloj | Limitar intención; persistencia → `Abortar` |
| Objetivo perdido o salto | `TargetObservation.age/jump` | `Hover` + aviso; no perseguir a ciegas |
| Coherencia de respuesta | pedido vs medido 1.5 s | `Abortar` → `SafePosture` → `Land`/nativo |
| Modo/armado inesperado del FC | snapshot | Salir de `Activo`, registrar, no pelear |
| Cambio de sysid / segunda GCS / dual | ingesta MAVLink/telemetría | `Fallo`, sin sticks |
| Cierre de app o hilo muerto | watchdog de latido | Postura segura por driver (Betaflight seguirá enviándola) → failsafe nativo |
| Botón de pánico / «TOMAR CONTROL» | UI/mando | `Manual` inmediato; pánico además inicia `Land`/RTH del piloto |

### 7.4 Límites virtuales por defecto (sesión)

`max_alt_m = 60` (≤ 120 m, acotado a la ley), `max_dist_m = 200`,
`max_speed_ms = 4`, `vz_max = 1.5`, `max_time_s = 180`, `rtl_batt_pct = 25`,
`land_batt_pct = 15`, `takeover_stick = 0.15`, `target_timeout_s = 2`,
`link_timeout_s = 4`, `osd_stale_s = 0.25`, `reply_timeout_s = 1.5`.
Si el FC tiene fences/FS más permisivos, mandan los virtuales; si los tiene más
estrictos, también (se usa el mínimo).

### 7.5 Caja negra

JSONL por sesión con: compuertas, transiciones y motivo, intención IA, sticks emitidos
(20–50 Hz en anillo), telemetría resumida, eventos de objetivo y abortos; reproducible
en `demo_sim` y exportable. Sin secretos.

---

## 8. Interfaz de usuario

- **Panel Autopilot (F10)** real: estado grande (`NO DISPONIBLE · motivo` / `EN TIERRA`
  / `LISTO` / `ACTIVO · SEGUIR`), compuertas, selector de comportamiento
  (`Hover/Goto/Follow/Watch/Search/Return/Land`), botón **ACTIVAR** (mantener 1,2 s,
  también con Y del mando), **TOMAR CONTROL** (un toque), **RTH** y **ATERRIZAR**
  siempre presentes.
- **HUD:** banner `AI PILOT · modo` visible siempre que esté activo; vector de velocidad
  y objetivo dibujados en el mapa/minimapa; aviso si la IA está en `Pausa/Fallo`.
- **Perfil de respuesta:** wizard de calibración (banco/atado) y selección por dron.
- **Lenguaje natural:** caja «orden» opcional que produce una propuesta de
  comportamiento a confirmar (si el asistente LLM está configurado).
- Todo traducido a los 7 idiomas (`ui.tsv`); pruebas de diseño 960×600 y 1280×800.

---

## 9. Verificación (de lo puro a lo físico)

1. **Unitarias puras:** árbitro (manual gana, IA fresca, caducidad, postura segura),
   lazos de control con planta sintética (primer orden/segundo orden) y
   `AxisResponse`, calibración, geocerca, supervisor (tabla de transiciones), `Follow`,
   `Watch`, `Search`, `TargetTracker`, caja negra.
2. **Integración por driver (sin hardware):** transportes simulados — mock MAVLink ya
   existente (`mavlink.rs:1020-1271`), mock Betaflight (`betaflight_mock.rs`), módulo
   CRSF simulado (test `crsf_sim` ya existe), transporte DUML de prueba del Neo
   (`neo.rs` tests). Para cada driver: con IA activa, los frames emitidos son los del
   árbitro; con takeover, los del mando; con IA caducada, la postura segura del driver;
   con cierre, la secuencia segura. `dry` sigue vetando todo.
3. **Lazo cerrado en `demo_sim`** (`demo_sim.rs:377` `Sim`, `hover_at_home:517`): la IA
   vuela el simulador completo con el mismo piloto virtual: `Hover` (deriva < 3 m en
   60 s), `Goto` (100 m en tiempo esperado), `Follow` (objetivo a 2 m/s), `Watch`
   (órbita 40 m ± 3), `Search` (cobertura), `Return`/`Land`; roturas inyectadas
   (viento, pérdida de telemetría, objetivo que salta) → acción segura. Es el oráculo
   principal porque comparte física y telemetría con la app.
4. **SITL ArduPilot** (`sim_vehicle.py`/Docker UDP 14550) vía `MANUAL_CONTROL` y
   **SITL PX4** si está disponible; guion `scripts/autopilot-sitl.sh` y checklist.
   Betaflight: banco con hélices quitadas y `MSP_RC` readback (config 2, máscara 15,
   ARM fuera de la máscara); firmware 4.5/2025.12 vs 2026.6+ probado apagando el
   proceso a propósito.
5. **Hardware:** Neo en banco (hélices quitadas) → atado → VLOS cronometrado; CRSF con
   módulo real y failsafe del receptor verificado; MAVLink con FC real o SITL HITL.
   Despegue y aterrizaje manuales, piloto con el pulgar en TOMAR CONTROL.
6. **Criterios de salida:** cada fase con tests verdes, `cargo fmt --check`,
   `cargo clippy -- -D warnings`, `cargo test --workspace --locked`, capturas y
   CHANGELOG. Ninguna fase pasa sin la anterior en verde.

---

## 10. Hoja de ruta (fases)

| Fase | Qué entra | Criterio de salida |
|---|---|---|
| **0. Árbitro y capacidades** (2–3 d) | `PilotInputs`/`PilotArbiter` en `Shared`; los 4 drivers leen de ahí; `Capabilities` con `sticks_tx` y telemetría; sin IA aún. | Tests por driver: sin IA todo idéntico; con frame IA de prueba, los 4 drivers emiten esos ejes; takeover manual instantáneo; `dry` intacto. |
| **1. Piloto virtual en simulación** (4–6 d) | `pilot/control.rs` (`Hover`, lazos, `AxisResponse`, rampas, monitor de coherencia) + calibración básica; vuela `demo_sim`. | `Hover` estable en `demo_sim` <3 m/60 s; responde a altitud/rumbo; sabotajes → postura segura; tests puros. |
| **2. Supervisor, seguridad y UI mínima** (4–6 d) | Estados, compuertas, límites virtuales, geocerca, batería, caducidad, takeover (stick/botón/mando), pánico, caja negra; panel Autopilot real; lectura/config de seguridad por driver; postura segura Betaflight/CRSF/Neo/MAVLink; cierre de sysid en `ingest`. | Matriz de abortos completa en tests; takeover ≤200 ms; ningún frame fuera de límites; checklist Betaflight verificada; compuertas visibles. |
| **3. Navegación por sticks** (4–6 d) | `Goto`, `Return`, `Land`; navegación por posición en `demo_sim` y SITL; RTH nativo si existe. | `Goto` 100 m y `Return` en `demo_sim` y SITL; `Land` con descenso controlado; fallos de enlace/batería/geo → acción segura. |
| **4. Seguir y Vigilar** (4–6 d) | `Follow` (GNSS del piloto y objetivo) con punto de escolta, límites y pérdida; `Watch` (órbita/ROI); selección de objetivo en UI/mapa; pruebas con saltos y ruido. | `Follow` a 2 m/s sin sobrepaso >5 m; salto 100 m ignorado; pérdida → `Hover`; órbita 40±3 m en `demo_sim`; nunca sale de geocerca. |
| **5. Buscar, visión y orden opcional** (5–8 d) | `Search` (peine/espiral/sector con `generate_survey_grid`), pausa al detectar, presupuesto de batería; `TargetTracker` con geolocalización; propuesta desde lenguaje natural (LLM) opcional; modelos de la tienda. | Cobertura completa en `demo_sim`; detección pausa y reanuda; falsos positivos no mueven el dron; propuesta LLM validada por compuertas; caja negra reproducible. |
| **6. Hardware, pulido y publicación** (4–8 d) | Calibración por dron real, checklist HITL, SITL/HITL documentados, docs ES/EN, capturas, GIF, changelog, versión y web. | Firmas/tests/CI en verde; banco y vuelo VLOS registrados; límites verificados físicamente; documentación publicada. |

---

## 11. Riesgos, no-objetivos y límites

- **Riesgo principal:** un canal de stick mal mapeado o un lazo mal calibrado. Mitigación:
  calibración en `demo_sim` y banco, defaults conservadores, límites por eje, rampas,
  monitor de coherencia y takeover siempre armado.
- **Falsos positivos de IA:** una detección no mueve el dron; se exige confianza
  sostenida y el resultado es `Hover`/aviso, nunca persecución ciega.
- **Betaflight:** sin MSP OVERRIDE con switch físico no se ofrece el modo IA (solo
  aviso de configuración). En firmware que congela sticks, la postura segura continua
  es obligatoria.
- **CRSF/Betaflight:** falta validación con hardware real; el plan no los declara
  «verificados» hasta banco + vuelo.
- **No-objetivos:** evitación de obstáculos (sin sensores), BVLOS, sobre personas,
  autonomía sin piloto presente, despegue/armado automáticos, control por VLA/LLM de
  los sticks, sustitución de los failsafes del FC.
- **Legal:** EASA categoría abierta: VLOS, ≤120 m, no sobre aglomeraciones, seguro y
  registro; el piloto sigue siendo responsable.

---

## 12. Fuentes

- Betaflight — Companion computer over MSP (MSP OVERRIDE, failsafe, firmware 4.5/2025.12
  vs 2026.6+): <https://betaflight.com/docs/wiki/guides/current/MSP-Companion-Computer-Control>
- ArduPilot — RC input / `MANUAL_CONTROL`:
  <https://ardupilot.org/dev/docs/mavlink-rcinput.html> ·
  <https://mavlink.io/en/services/manual_control.html>
- ArduPilot — Guided mode, GCS/radio/battery/EKF failsafes, fences, Follow y
  `GUID_TIMEOUT`: <https://ardupilot.org/copter/docs/ac2_guidedmode.html> ·
  <https://ardupilot.org/copter/docs/gcs-failsafe.html> ·
  <https://ardupilot.org/copter/docs/radio-failsafe.html> ·
  <https://ardupilot.org/copter/docs/failsafe-battery.html> ·
  <https://ardupilot.org/copter/docs/common-ekf-inav-failsafe.html> ·
  <https://ardupilot.org/copter/docs/common-geofencing-landing-page.html> ·
  <https://ardupilot.org/copter/docs/follow-mode.html>
- ArduPilot issue sobre canal de modo con joystick:
  <https://github.com/ArduPilot/ardupilot/issues/33161>
- PX4 — Follow-Me, Offboard (`COM_OF_LOSS_T`), safety, geofence:
  <https://docs.px4.io/main/en/flight_modes_mc/follow_me> ·
  <https://docs.px4.io/main/en/flight_modes/offboard> ·
  <https://docs.px4.io/main/en/config/safety> ·
  <https://docs.px4.io/main/en/flying/geofence>
- MAVLink — mensajes, `MANUAL_CONTROL`, RC_CHANNELS_OVERRIDE, signing:
  <https://mavlink.io/en/messages/common.html> ·
  <https://mavlink.io/en/guide/message_signing.html>
- MAVSec — riesgos de MAVLink sin autenticación: <https://arxiv.org/html/1905.00265v2>
- DJI Mobile SDK (modelos soportados / misiones): <https://developer.dji.com/doc/mobile-sdk-tutorial/en/>
- VLA/VLN para UAV (2026): AutoFly <https://arxiv.org/html/2602.09657v1> ·
  lista <https://github.com/TheBrainLab/Awesome-VLA-UAVs> ·
  CognitiveDrone <https://cognitivedrone.github.io/> ·
  Swift (RL racing) <https://pmc.ncbi.nlm.nih.gov/articles/PMC10468397/>
- Geolocalización visual con gimbal: <https://www.mdpi.com/2072-4292/18/23/4221>
- Patrones SAR: <https://www.gocivilairpatrol.com/media/cms/Simplified_Visual_Search_2013_FC4A2E0D1CFB4.pdf> ·
  <https://www.mdpi.com/2504-446x/8/4/132>
- ArduPilot SITL: <https://ardupilot.org/dev/docs/using-sitl-for-ardupilot-testing.html>
- EASA categoría abierta: <https://www.easa.europa.eu/en/domains/drones-air-mobility/operating-drone/open-category-low-risk-civil-drones>
- Investigación previa (failsafes, EKF, GPS jamming, legal, test): ver
  [`2026-12-15-autopilot.md`](2026-12-15-autopilot.md) secciones 3–3.13 y anexos.

