# Autopilot IA Universal — PLAN PERFECTO (rev. 4, 2026-12-15)

> **Revisión histórica.** Prevalece el [plan vigente de Cometa Autopilot](README.md). Las correcciones propuestas aquí siguen pendientes de evidencia.

> **Sustituye a** [`2026-12-15-autopilot-final.md`](2026-12-15-autopilot-final.md) (rev. 3).
> Incorpora **todas** las correcciones P0 y P1 de la
> [`autopilot-revision-hostil.md`](autopilot-revision-hostil.md), la guía de campo
> [`autopilot-montaje.md`](autopilot-montaje.md) y el mapa de
> [`autopilot-implementacion.md`](autopilot-implementacion.md).
> Mockup de Ajustes: [`cometa-diseno/Autopilot/index.html`](../../../cometa-diseno/Autopilot/index.html).
> Investigación de base: [`2026-12-15-autopilot.md`](2026-12-15-autopilot.md).

---

## 0. Resumen ejecutivo y decisiones cerradas

**Objetivo:** un **Piloto IA** que vuela *cualquier* dron que Cometa pueda volar a
mano. La IA **suplanta los ejes de los sticks** (no depende de modos autónomos
nativos) y una capa de seguridad determinista, fuera de la IA, decide cuándo se
envían y cuándo se devuelve el control al piloto.

Decisiones cerradas que corrigen el plan rev. 3:

1. **Marco canónico único** `StickFrame { roll, pitch, yaw, thrust } ∈ [-1, 1]`
   (0 = centro), con tabla de signos y una conversión pura por driver que **no**
   pasa por `modo`, `deadzone`, `expo`, `gain` ni `invert` del piloto. La inyección
   ocurre **después** de leer el mando físico y después de los gates de
   armado/neutral/botones (que siguen mirando solo el mando físico). Ver §3.2.
2. **Modo de stick por (driver, firmware, modo de vuelo):** la IA solo se ofrece en
   modos cuyo contrato esté validado (`AttitudeWithAltHold`, `VelocityStick` o
   `DirectAttitude` con lazo vertical propio). En modos sin retención de altitud no
   existe «postura segura a gas fijo»: la postura segura es **descenso controlado
   o RTH nativo**, nunca un `hover_throttle` supuesto. Ver §3.4 y §4.
3. **«La IA no arma» es un invariante real, no un eslogan:** se corrige el código
   existente de CRSF (CH5 ARM automático) y Betaflight (AUX1 ARM por MSP) para que
   en modo IA el armado sea siempre del piloto/receptor físico. Ver §3.3.
4. **`MANUAL_CONTROL` se corrige antes de tocar la IA:** `x=pitch`, `y=roll`,
   `z=thrust 0..1000`, `r=yaw`, `target=tele.sysid`; test de campos contra el mock
   y SITL. Ver §3.3.
5. **Takeover real e inmediato:** passthrough manual en el mismo tick del driver
   (≤100 ms desde el flanco físico medido, sin esperar 150 ms), con histéresis para
   no reactivar la IA hasta soltar y confirmar. Activación con baseline de ejes y
   rechazo si el piloto se mueve. Ver §5.3.
6. **Fallos diferenciados:** (a) fallo de IA/supervisor con driver vivo → el driver
   emite postura segura; (b) muerte del hilo emisor → watchdog independiente solo
   puede parar/cambiar de modo/avisar; (c) muerte del proceso → failsafe nativo/RC,
   y en Betaflight 4.5/2025.12 el switch físico de MSP OVERRIDE es obligatorio y el
   FC congela el último MSP. **Retirada la promesa de postura continua tras cierre
   de app.** Ver §5.5.
7. **Batería normalizada** (`soc: Option<u8>`, voltaje bajo carga, mAh) y
   **frescura por campo** (posición, altitud, actitud/rumbo, velocidad, batería,
   home, GPS) con umbral por driver; prohibido rellenar actitud con ceros y tratar
   `-1`/0 de MAVLink/Betaflight como SOC real. Ver §3.5.
8. **Geocerca y techo AGL:** datum explícito por telemetría, DEM/terrain_profile en
   el supervisor, techo sobre terreno (no solo sobre home), coherencia de sensores,
   `RTL_ALT`/`FENCE_*` verificados y acotados. Ver §3.6.
9. **GCS heartbeat coherente:** si el supervisor falla, no se sigue latiendo como
   si todo fuera bien: se ordena modo seguro y se deja de emitir o se corta el
   heartbeat para que el FC aplique `FS_GCS_*`. Ver §5.5.
10. **Sin hardware validado no se ofrece un modo**; cada driver se etiqueta
    experimental hasta banco + vuelo y la documentación se actualiza en cada fase.
    Ver §9 y §10.

---

## 1. Capas, propiedad del estado y flujo

```
 UI / mando / voz            Detección ONNX + tracker + GNSS piloto
   (intenciones,                (TargetObservation con edad/confianza/incertidumbre)
    activar, modo, pausa)                   │
          │                                  ▼
          ▼                    ┌── Motor de comportamientos (puro) ──┐
 ┌───────────────┐             │ Hover · Goto · Follow · Watch ·      │
 │ Supervisor    │◄────────────┤ Search · Return · Land               │
 │ (hilo propio, │  Observation│ salida: FlightIntent (NED, yaw)      │
 │  20–50 Hz)    │◄────────────└──────────────────────────────────────┘
 │ estados, gates│   (Snapshot normalizado + frescura + batería + EKF)
 │ límites, abort│
 └──────┬────────┘
        │ publica ComandoInmutable { generación, estado, modo, límites, intención }
        │ (atómico; expira si no se renueva)
        ▼
 ┌──────────────────── Hilo del driver (20–100 Hz) ─────────────────────┐
 │ 1. lee mando físico (pad/teclado) y `dry`/pánico                     │
 │ 2. evalúa gates de armado/neutral/botones SOLO con mando físico      │
 │ 3. si supervisor=Activo, comando fresco y sin takeover:              │
 │      piloto virtual puro: FlightIntent + telemetría → StickFrame     │
 │      conversión pura por driver → canales                            │
 │    si no: ejes manuales (o postura segura del driver)                │
 │ 4. envía canales (DUML / CRSF / MSP / MANUAL_CONTROL)                │
 └──────┬───────────────────────────────────────────────────────────────┘
        ▼
   Dron / FC (failsafes nativos y RC físico del piloto como última red)
```

- **Propietario único del estado de vuelo:** el supervisor (hilo `cometa-pilot`,
  comparte proceso). La UI solo envía peticiones (`RequestActivate`, `RequestMode`,
  `RequestTakeover`, `SetLimits`) con `generation` y recibe confirmación; nunca
  escribe sticks.
- **El cálculo de sticks ocurre en el hilo del driver**, con datos inmutables y
  frescura comprobada en cada tick: no hay carreras entre UI, supervisor y driver.
- **Prioridad determinista:** `pánico/TOMAR CONTROL físico > mando físico (takeover)
  > supervisor (abortos) > IA > neutral`.
- **Caja negra** en hilo aparte con canal acotado: el lazo nunca espera al disco.
- **Regla de oro:** la IA no arma, no despega y no cambia de modo de vuelo; el piloto
  lo hace a mano y la IA entra en vuelo armado con el pánico bajo el pulgar.

---

## 2. Correcciones P0 del review → decisión en este plan

| P0 | Hallazgo | Decisión (dónde) |
|---|---|---|
| P0-1 | Marco/inyección contradictorios | `StickFrame` canónico + conversión pura por driver + punto de inyección exacto (§3.2, §3.3) |
| P0-2 | `MANUAL_CONTROL` x/y cruzados y target fijo | `x=pitch, y=roll, z=thrust 0..1000, r=yaw`, `target=tele.sysid`, test de campos (§3.3) |
| P0-3 | Takeover MAVLink no es el gamepad | Leer `RC_CHANNELS`, detectar stick físico/modo; `RC_OPTIONS`/switch de override; no tocar canal de modo (§3.3) |
| P0-4 | CRSF arma solo y desarma si falta pad | Armado solo por switch/receptor o latcheado de forma explícita; fallo de pad en vuelo ≠ `dry` (§3.3) |
| P0-5 | Betaflight usa config 1 (ARM por MSP) | Solo config 2 MSP OVERRIDE, máscara 15 verificada, ARM/kill fuera, payload ≥5, sin ARM por MSP (§3.3) |
| P0-6 | Postura segura a gas fijo insegura | Solo modos con altitud retenida o lazo vertical validado; postura segura = centro + altitud retenida / descenso controlado / RTH (§3.4, §4) |
| P0-7 | Control no independiente del modo; marcos mal; latencia | `StickSemantics` por (driver, firmware, modo); velocidad terrestre NO rotada; discreto + anti-windup + Monte Carlo (§4) |
| P0-8 | Watchdog promete lo imposible | Tres clases de fallo separadas y matriz real por driver (§5.5) |
| P0-9 | Batería con `soc` inconsistente | `BatteryStatus` normalizado, `soc: Option`, voltaje bajo carga + mAh, fallo cerrado (§3.5) |
| P0-10 | `osd_age_s` significa cosas distintas | `TelemetryFreshness` por campo y por driver, sin ceros de relleno (§3.5) |
| P0-11 | Takeover con gas en reposo y umbral 15 % | Baseline al activar, mando presente, passthrough inmediato, histéresis, gestos separados (§5.3) |
| P0-12 | Geocerca sin AGL/DEM/datum | Datum explícito, DEM en supervisor, coherencia de sensores, RTL acotado (§3.6) |

---

## 3. Contratos entre capas (correcciones estructurales)

### 3.1 Marco canónico de sticks y conversión por driver (P0-1)

```rust
/// Ejes canónicos de vuelo, [-1, 1], 0 = centro. Nunca pasan por el modo/expo/gain/
/// deadzone/invert del piloto: son la salida del piloto virtual o el passthrough
/// manual ya normalizado en este mismo marco.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct StickFrame {
    /// + derecha (alabeo a la derecha)
    pub roll: f64,
    /// + delante (morro abajo / avanzar)
    pub pitch: f64,
    /// + derecha (horario)
    pub yaw: f64,
    /// + arriba; 0 = centro del recorrido (en modos con altitud retenida, centro = mantener altura)
    pub thrust: f64,
}
```

- **Tabla de signos y conversión canónica por driver** (función pura, con test de
  campos; **no** usa `pilot_axes`/`stick_channels`/`build_channels` del piloto):

| Driver | Canal físico | Conversión canónica |
|---|---|---|
| Neo | 11 bits 364–1684, centro 1024, canales [roll, pitch, throttle, yaw] | `axis(roll)`, `axis(pitch)`, `axis(thrust)`, `axis(yaw)` con `flight::axis`; sin modo 1–4, sin expo/gain/invert/deadzone del piloto |
| CRSF | 16 ch AETR, 11 bits (`crsf::axis_to_channel`) | `ch[0]=axis_to_channel(roll)`, `ch[1]=axis_to_channel(pitch)`, `ch[2]=axis_to_channel(thrust)`, `ch[3]=axis_to_channel(yaw)`; canales AUX intactos (switch físico) |
| Betaflight | µs AETR 1000–2000, centro 1500 (`MSP_SET_RAW_RC`) | `1500 + 500 * eje` por canal 1–4; AUX 5+ a centro; payload ≥5 |
| MAVLink | `MANUAL_CONTROL` | `x = pitch*1000` (int16, -1000 atrás..+1000 delante), `y = roll*1000` (-1000 izq..+1000 dcha), `z = (thrust+1)*500` (0 abajo..1000 arriba), `r = yaw*1000` (-1000 antihorario..+1000 horario); `target = tele.sysid` |

- **Signos a validar con hardware** (el test de banco fija la verdad y se documenta
  por firmware): roll derecha, pitch delante (morro abajo), yaw horario y `thrust`
  arriba. Un test por driver con el mock captura el canal enviado y compara exacto
  para los 4 ejes y los extremos ±1; otro test comprueba que con `mode` 1–4,
  `invert`, `gain` o `expo` del piloto cambiados **la salida de la IA es idéntica**
  (no se re-procesa). El signo físico definitivo contra el FC se confirma en banco
  (§8): cualquier inversión se corrige en la tabla de conversión, no en el lazo.
- **Punto de inyección exacto por driver:**
  - **Neo** (`compute_controls`): tras leer mando/teclado y tras evaluar
    `awaiting_neutral`, `pad_connected`, botones, `landing_active`, la puerta de
    neutral y el failsafe; **solo** se sustituyen `lx, ly, rx, ry` por
    `StickFrame` → canales. Los botones y `MAIN_PANICKED` siguen siendo del piloto.
  - **CRSF** (`build_channels`): la decisión de `active_slot`, `ready_to_arm` y
    `dry` se toma con el mando físico; si el slot está confirmado y el supervisor
    está `Activo`, los 4 canales de vuelo salen de `StickFrame`; el canal de ARM
    queda fuera de la IA (ver 3.3).
  - **Betaflight** (bucle MSP): `stick_channels` sigue siendo el camino manual; con
    IA activa, los 4 canales AETR salen de `StickFrame`; el ARM nunca sale de la IA.
  - **MAVLink** (`want_sticks`): con IA activa, `MANUAL_CONTROL` se construye desde
    `StickFrame` (con `target=tele.sysid`); el camino manual conserva su test propio.
  - **Gimbal:** fuera del `StickFrame`; el piloto lo mantiene (la IA no lo toca salvo
    `Watch` con `DO_SET_ROI` en MAVLink, fase posterior).

### 3.2 Cambios obligatorios por driver

#### Neo
- Inyección en el punto descrito; no altera `landing_active`, `awaiting_neutral`,
  `MAIN_PANICKED`, botones, `ATERRIZAR YA` ni el failsafe de enlace.
- **Antes de ofrecer IA en Neo** hay que validar en banco/vuelo atado: cadencia y
  latencia reales de OSD vs sticks a 20 Hz, signos y marcos de `vgx/vgy`,
  `height_m`, `yaw`, si el gas centrado mantiene altitud (modo Neo con GPS) y que
  keepalive/failsafe de 8 s no interfieren. Hasta entonces: **no verificado para IA**.
- `Land` de la IA = gas mínimo sostenido, **no cancelable por la IA**; si el piloto
  sube gas, el piloto manda (takeover).

#### CRSF / ELRS
- **ARM:** el driver actual pone `ch[arm_channel] = axis_to_channel(1.0)` en cada
  tick (`crsf.rs:259`). En modo IA **se prohíbe**: el armado debe venir de un
  switch/canal físico del receptor o de una acción explícita del piloto fuera de la
  sesión IA; si el modelo depende de Cometa como emisora, se documenta que Cometa
  arma y se elimina la frase «la IA no arma» (decisión: **no se ofrece IA en CRSF
  hasta que el armado sea un switch físico o latcheado que la IA no pueda tocar**).
- **Pérdida del pad en vuelo:** no se activa `dry` ni se bajan canales a
  `safe_channels` (throttle mínimo + ARM abajo = desarme instantáneo). Se mantiene el
  último estado de armado y el driver sigue enviando la **postura segura** desde el
  supervisor (o el piloto recupera con su mando); se avisa. Cambio de `slot` en vuelo
  → `Fallo`, aviso, sin quitar ARM por sorpresa.
- **Altitud/home:** `height_m` de CRSF es altitud GPS (AMSL), no relativa al home,
  y no hay captura de home fiable (`DRIVERS.md:85`). Sin baro/altímetro relativo
  verificado, CRSF queda en `Assist` o `No` para modos posicionales; nunca `Full`.
- **Failsafe del receptor** obligatorio y verificado en banco (apagar Cometa → el FC
  entra en failsafe configurado).

#### Betaflight (MSP)
- **Solo configuración 2 (MSP OVERRIDE):** `feature -RX_MSP`, receptor real activo,
  `msp_override_channels_mask = 15` (solo sticks), ARM/kill/MSP OVERRIDE en AUX
  físicos fuera de la máscara, `msp_override_failsafe = OFF`. Ver CLI en
  [`autopilot-montaje.md`](autopilot-montaje.md) §1.4.
- **Cambiar el driver:** hoy arma por AUX1 (`AUX_ARM_CHANNEL`, 1900 µs) y envía 5
  canales (config 1) → **eliminar el ARM por MSP** del camino IA; en modo manual se
  mantiene el comportamiento actual hasta la fase 2. Enviar siempre payload ≥5
  canales con AETR + AUX5 a centro (evita el clamp a `rx_min_usec` por payload corto).
- **Preflight:** leer/verificar la máscara y `msp_override_failsafe` (si el firmware
  lo permite por MSP) o checklist guiada con `MSP_RC`: con override apagado el mando
  real mueve CH1–4; con override encendido los mueven los frames MSP; ARM por MSP no
  tiene efecto; apagar el switch devuelve el control al instante. Si no se puede
  verificar, la IA no se ofrece.
- **Firmware:** 4.5.x/2025.12.x congelan el último MSP si el emisor calla → postura
  segura continua desde el driver y switch físico del piloto como takeover
  obligatorio; 2026.6+ vuelven al receptor a los 300 ms. Probar ambos casos en banco
  matando Cometa a propósito.
- **Nivel por defecto:** `Assist`/`None` hasta validar hardware; `Full` solo con GPS
  + baro + (Position Hold 2025.12 validado o lazo vertical propio validado). El
  round-robin actual de 4 Hz por sensor exige umbrales de frescura acordes o
  aumentar la tasa de sondeo.

#### MAVLink (ArduPilot / PX4)
- **Corregir mapeo actual** (`mavlink.rs:646-672`): `x = pitch`, `y = roll`,
  `z = (thrust+1)*500` (0..1000), `r = yaw`, `target = tele.sysid`,
  `target_system = tele.sysid`; test de integración que parsea el datagrama y compara
  campo a campo + SITL.
- **Ingesta:** filtrar por `sysid` del vehículo (`ingest` hoy no lo hace,
  `mavlink.rs:737-788`); ingerir `RC_CHANNELS` (piloto físico) y
  `EKF_STATUS_REPORT`; un segundo GCS o cambio de sysid → `Fallo`.
- **Takeover físico:** el piloto real usa su emisora: cambiar de modo en el RC es el
  takeover de emergencia; el supervisor detecta `custom_mode` inesperado y sale de
  `Activo`. Los sticks físicos (`RC_CHANNELS`) por encima del umbral también
  cancelan. `MANUAL_CONTROL` no toca canal de modo/AUX. En PX4 se valida en SITL que
  `MANUAL_CONTROL` responde en Manual/ALTCTL; si no, `RC_CHANNELS_OVERRIDE` con
  canales 1–4. En ArduPilot se documenta y exige el switch auxiliar **«RC Overrides
  Enable»** (función auxiliar 46: apagado = ignora los overrides MAVLink y devuelve
  el control a la RC real; `COMMAND_LONG` DO_AUX_FUNCTION 218) y que
  `MAV_OPTIONS`/`MAV_GCS_SYSID` sigan aceptando al GCS (sysid 255); el piloto puede
  apagar override desde su emisora aunque Cometa siga enviando.
- **GCS heartbeat:** hoy se mantiene a 1 Hz mientras `live` (`mavlink.rs:624-641`).
  Con el supervisor en `Fallo`/fallo interno: ordenar modo seguro/RTL/Land y dejar de
  emitir, o cortar el heartbeat para que el FC aplique `FS_GCS_*`; nunca latir como
  si todo fuera bien.
- **Parámetros:** leer `FS_GCS_*`, `FS_THR_*`, `BATT_FS_*`, `FS_EKF_*`, `FENCE_*`,
  `RTL_ALT`, `RC_OPTIONS` (si hay switch de override/ignorar overrides). Si faltan
  los obligatorios o son más permisivos que los límites virtuales → IA no disponible
  con motivo visible (o límites virtuales más estrictos). Firma MAVLink 2 opcional
  en ambos sentidos.

### 3.3 Semántica de stick por modo (P0-6, P0-7)

```rust
pub enum StickSemantics {
    /// El FC mantiene altitud (centro del gas = retener). Tilt en roll/pitch.
    /// ArduPilot AltHold, PX4 Altitude, Neo con retención verificada.
    AttitudeWithAltHold,
    /// El FC ya tiene lazo de posición/velocidad: el stick es velocidad/posición.
    /// ArduPilot Loiter/PosHold (centro = mantener), PX4 Position.
    VelocityStick,
    /// Gas = empuje directo (self-leveling). Requiere lazo vertical propio validado.
    /// ArduPilot Stabilize, Betaflight Angle, Neo sin retención.
    DirectAttitude,
}
```

| Driver / modo | `StickSemantics` | Modo IA mínimo | Postura segura si falla la IA |
|---|---|---|---|
| MAVLink · AltHold / Loiter / PosHold | `AttitudeWithAltHold` / `VelocityStick` | **Recomendado** | roll/pitch/yaw a centro, gas a centro (el FC mantiene altitud); si el modo no retiene posición, el FC frena |
| MAVLink · Stabilize | `DirectAttitude` | Solo tras validar lazo vertical y con `Land` disponible | **no** hover fijo: descenso controlado (rampa de gas) o RTL nativo |
| PX4 · Altitude / Position | `AttitudeWithAltHold` / `VelocityStick` | Validado en SITL | centro + altitud retenida |
| Neo · modo normal con GPS (a validar) | `AttitudeWithAltHold` si se confirma que el centro retiene altura | Solo tras banco/vuelo | centro (altitud retenida) o RTH nativo |
| CRSF · FC en AltHold/Loiter (si hay altitud relativa) | según FC | Solo con altitud/home verificados | según FC |
| Betaflight · Angle (4.5/2025.12) | `DirectAttitude` | `Assist`/`None` hasta validar | rampa de gas a descenso; RTH de GPS Rescue si está configurado; switch MSP OVERRIDE |

- **Nunca** se activa IA en un modo que no esté en la tabla de `StickSemantics`
  validada para ese (driver, firmware); la UI muestra el motivo.
- `Land` siempre es una acción del **driver** (no cancelable por la IA): MAVLink
  `NAV_LAND`; Neo/CRSF/Betaflight gas mínimo sostenido (y, si existe, RTH nativo).
- `Return` usa RTH nativo si se ha verificado `RTL_ALT ≤ techo` y `FS_GCS`; si no,
  es un `Goto` al home por el piloto virtual.

### 3.4 Batería y frescura normalizadas (P0-9, P0-10)

```rust
pub struct BatteryStatus {
    pub voltage_v: Option<f64>,      // filtrada bajo carga (media móvil)
    pub current_a: Option<f64>,
    pub consumed_mah: Option<f64>,
    pub soc_pct: Option<u8>,         // None = desconocido, nunca 0 falso
    pub cells: Option<u8>,
    pub source: BatterySource,       // driver/FC
    pub age_s: Option<f64>,
}

pub struct TelemetryFreshness {
    pub position_s: Option<f64>, pub altitude_s: Option<f64>,
    pub attitude_s: Option<f64>, pub velocity_s: Option<f64>,
    pub battery_s: Option<f64>,  pub home_s: Option<f64>,
    pub gps_s: Option<f64>,
}
```

- **Correcciones de origen:** MAVLink `battery_remaining = -1` → `None` (no 0);
  Betaflight `MSP_ANALOG` → voltaje/corriente, `soc_pct = None`; CRSF según módulo;
  Neo `soc` del paquete. `osd_age_s` actual mezcla campos: sustituir por
  `TelemetryFreshness` por campo con umbrales por driver (Betaflight 4 Hz/sensor →
  umbral ≥ 1 s o subir tasa; MAVLink `home` no caduca a los 60 s en vuelo: se
  latchea al despegar).
- **Prohibido rellenar con ceros** (actitud 0 = «nivelado» es una orden válida).
  Sin actitud fresca no hay control; sin posición fresca no hay modos posicionales.
- **Compuertas de batería:** si `soc_pct` es `None`, se usan umbrales por celda de
  voltaje filtrada bajo carga y/o mAh consumidos; si tampoco hay medida fiable → la
  IA no se activa («batería desconocida en este driver»). Histéresis 2 % y 3 s.
- **Presupuesto de Search:** solo se ofrece con SOC/voltaje+corriente fiables y
  modelo conservador con margen (1,5× + viento); si no, se oculta con motivo.

### 3.5 Geocerca, altitud AGL y flyaway (P0-12)

- **Datum explícito:** MAVLink `relative_alt` = sobre home; Neo `height_m` = sobre
  home (validar); CRSF GPS = AMSL (no usar como relativa). El supervisor trabaja en
  un marco local ENU + altitud sobre home convertida a **AGL** con el DEM
  (`atlas::dem`/`terrain_profile`): `agl_actual = alt_home + elev(home) −
  elev(posición)`. Sin DEM, techo conservador por defecto (p. ej. 30 m sobre home)
  y aviso visible; no se declara cumplimiento de 120 m sin DEM.
- **Límites:** `max_alt_agl_m = 60` (≤120 legales), `max_dist_m = 200`, margen de
  aviso al 80 %, predicción a 2 s con velocidad actual, histéresis en bordes,
  proyección a la frontera interior si el objetivo sale. `RTL_ALT` del FC verificado
  y ≤ techo de sesión; si no, no se ofrece RTH nativo.
- **Coherencia de sensores:** varianza EKF (`EKF_STATUS_REPORT`), salto de posición
  > umbral, discrepancia baro/GNSS, rumbo/brújula, GPS fijo; cualquier duda →
  `Hold`/`Land` (no RTL si home no es válido).
- **Home** se captura/latchea al despegar y no caduca durante el vuelo; un home
  obsoleto bloquea `Return`.

---

## 4. Piloto virtual (control) — correcciones de estabilidad

- **Marcos:** `FlightIntent` en **NED terrestre** (N/E/D en m/s) y rumbo en grados o
  rad con signo definido. **Las velocidades medidas (`vgx, vgy`) ya son terrestres:
  no se rotan por yaw.** Solo el error de velocidad horizontal se lleva a marco
  cuerpo (rotación por yaw) para pedir inclinación. Test de rotación con rumbo
  0/90/180/270 y velocidad conocida.
- **Por `StickSemantics`:**
  - `AttitudeWithAltHold`: posición P → velocidad deseada; velocidad PI → aceleración
    → tilt `atan(a/g)` en marco cuerpo → stick roll/pitch; gas = centro + corrección
    de velocidad vertical (en AltHold el gas es velocidad vertical); yaw P a
    `ψ_d`. Lazo vertical del FC; el nuestro solo corrige deriva lenta.
  - `VelocityStick`: posición P → velocidad → stick proporcional a velocidad
    (calibrado: stick 0 = 0 m/s, saturación a `v_max`); gas centro = retener.
  - `DirectAttitude`: como el primero + lazo vertical propio completo
    (`hover_throttle` + PI sobre vz) **con validación previa y límites estrictos**;
    solo se ofrece tras demostrar margen en simulación y banco.
- **Discreto y seguro:** todo en función de `dt` real; anti-windup horizontal y
  vertical; reset de integradores al cambiar de modo/objetivo; saturación por eje;
  slew `|Δstick| ≤ 0.15` a 20 Hz; zona muerta de error; límites de `v_max`, `vz_max`,
  `yaw_rate_max`.
- **`hover_throttle`** solo se usa en `DirectAttitude`; se aprende por batería/voltaje
  y carga (media adaptativa) y se acota (0,25–0,75); error de ±20 % cubierto en
  tests. No se usa en `AttitudeWithAltHold` (allí el gas centro es la referencia).
- **Calibración por (driver, firmware, modo):** `AxisResponse` con `k_tilt`, `tau`,
  `k_thr`, `k_yaw`; se obtiene en `demo_sim` y en vuelo atado/banco con pasos
  pequeños; sin perfil se usan ganancias conservadoras y `v_max` reducido.
- **Evidencia de estabilidad (cierre P0-7):** planta independiente del modelo de
  calibración + `demo_sim`; Monte Carlo con latencia 100–500 ms, ruido GNSS 1–5 m,
  viento 0–8 m/s, error de hover ±20 %, pérdida de 1–2 paquetes, `dt` variable;
  criterios: sin divergencia, sobrepaso < 15 %, deriva en estacionario < 3 m con
  IC 95 %, tiempo de asentamiento declarado. Si algo no cumple → bajar ganancias,
  `v_max` y techo, o no ofrecer el modo.

---

## 5. Supervisor de seguridad universal (corregido)

### 5.1 Estados y compuertas

`NoDisponible → EnTierra → Listo → Activo(comportamiento) → Pausa / Abortando → Fallo → EnTierra`.

Compuertas para `Listo` (todas visibles; cualquier fallo muestra motivo):
1. Driver con `sticks_tx` y `StickSemantics` validada para el modo actual.
2. Mando físico presente (pad o teclado activo; nunca teclado de respaldo silencioso),
   sticks quietos (baseline capturada) y sin botones.
3. En vuelo armado (o en tierra armado con altura segura); `dry == false`.
4. `TelemetryFreshness`: posición, altitud, actitud/rumbo, velocidad y batería dentro
   de umbral **por driver**; enlace vivo; sin datos rancios.
5. Posición/sats/HDOP/home válidos; EKF sano (si hay `EKF_STATUS_REPORT`);
   coherencia de sensores.
6. Batería válida: `soc` o voltaje/corriente fiables ≥ reserva + 10 %.
7. Geocerca virtual y techo AGL calculados con DEM (o techo conservador) y
   compatibles con `FENCE_*`/`RTL_ALT` leídos (MAVLink) o checklist verificada.
8. Perfil de respuesta disponible (o defaults conservadores aceptados).
9. Modo del FC compatible (`StickSemantics`); sin aterrizaje en curso, sin pánico,
   sin segunda GCS/sysid ajeno.

### 5.2 Abortos (matriz actualizada)

| Condición | Detección | Acción |
|---|---|---|
| Takeover físico | desviación > 15 % respecto a baseline en el conector del driver, o botón/mando físico, o cambio de `custom_mode`/RC | Passthrough manual en el **mismo tick**; `Fallo/Manual`; histéresis: IA no reactiva hasta soltar + confirmar |
| Pánico / ATERRIZAR | botón UI/mando/teclado o switch físico | `Manual` inmediato + `Land`/RTH; la IA no puede cancelarlo |
| Fallo de la IA o supervisor | sin comando fresco / watchdog | El driver emite postura segura (según §3.3-3.4) y avisa; sin reanudación automática |
| Muerte del hilo del driver | watchdog independiente | Detiene sesión / intenta modo seguro y aviso; si no puede, failsafe nativo |
| Muerte del proceso | — | Failsafe nativo/RC; en Betaflight 4.5/2025.12 el último MSP puede congelarse: switch físico obligatorio |
| Enlace/telemetría rancios | `TelemetryFreshness` | Postura segura; vuelta exige nueva activación |
| `dry`/SEGURO en caliente | Controls | Sale de `Activo` atómicamente, registro, sin pelear con el piloto |
| Batería | SOC/voltaje válidos | `Return`/`Land` con histéresis; si desconocida, no se activa |
| Geocerca/AGL | DEM + posición | Corregir intención; borde → `Return`; sin home → `Land`/`Hold` según modo |
| Techo/velocidad/tiempo | OSD/reloj | Limitar; persistencia → `Abortar` |
| Objetivo perdido/salto | tracker | `Hold` + aviso; única tabla de umbrales (edad, salto, incertidumbre, confianza) |
| Respuesta incoherente | pedido vs medido | `Abortar` → postura segura/`Land` |
| Modo inesperado/armado | snapshot/HEARTBEAT | Salir de `Activo`, registrar; no pelear |
| Cambio de sysid/segunda GCS | ingesta | `Fallo`, sin sticks |
| Pad perdido/cambio de slot en vuelo | driver | Según §3.2: mantener armado + postura segura + aviso (no `dry` silencioso) |
| Fallo interno con MAVLink | supervisor | Ordenar modo seguro/RTL/Land + **cortar el GCS heartbeat** (no latir como sano) |

### 5.3 Activación y takeover sin falsos disparos (P0-11)

- **Activar:** mantener 1,2 s (botón UI o gesto del mando distinto al de pánico).
  Antes: mando presente, sticks quietos 300 ms y sin botones; se guarda **baseline**
  de ejes. Si el piloto se mueve durante la espera, se cancela y se pide soltar.
- **Takeover:** desviación de cualquier eje > 15 % **respecto a la baseline**, o
  botón «TOMAR CONTROL», o pánico, o cambio de modo RC. Se aplica en el tick
  siguiente del driver sin esperar histéresis (objetivo medido ≤ 100 ms desde el
  flanco físico hasta el primer frame sin ejes IA; test con reloj). Después, la IA no
  puede reactivarse hasta que el piloto suelte (histéresis) y confirme de nuevo.
- **Gestos separados:** activar = mantener 1,2 s; tomar control = toque corto
  (máquina de estados con debounce y test de flancos, para que soltar tras 1,2 s no
  dispare takeover).
- **Mando ausente** al activar → rechazado; en vuelo → postura segura + aviso y
  takeover solo con mando presente; teclado no se usa como mando de vuelo con IA.

### 5.4 Caja negra y pánico

- JSONL versionado en hilo aparte (canal acotado, nunca bloquea el lazo): transiciones
  con motivo, compuertas, intención, frames en anillo (20–50 Hz), eventos de objetivo
  y abortos; replay en `demo_sim`. Sin claves, tokens ni datos sensibles; aviso de
  privacidad (ubicaciones/detecciones) y retención configurable.
- `dry`/SEGURO y `MAIN_PANICKED` aplican a **todos** los drivers (hoy solo Neo):
  ponen el driver en postura segura real (gas mínimo/descenso o altitud retenida
  según modo) y sacan al supervisor de `Activo` atómicamente.

### 5.5 Watchdogs y fallos (P0-8)

| Fallo | Quién lo detecta | Qué ocurre realmente |
|---|---|---|
| IA/supervisor colgados, driver vivo | driver (frescura de comando ≤ 300 ms) | Driver emite postura segura local y avisa; sin reanudación automática |
| Hilo emisor muerto, proceso vivo | watchdog independiente (latido por hilo con reloj monotónico) | Pide parada/cierre y modo seguro si el transporte lo permite; aviso a UI; no promete frames si el puerto quedó bloqueado |
| Proceso muerto | — | Failsafe nativo del dron/RC; Betaflight 4.5/2025.12 congela el último MSP (switch físico obligatorio) |
| I/O lento (serie/disco) | timeouts y presupuesto de tick | Caja negra no bloqueante; el envío de sticks tiene prioridad; si el envío se atrasa → aviso y postura segura |

---

## 6. IA: percepción, comportamientos y lenguaje

- **Percepción existente** (modelos ONNX de la app, `TargetTracker` con id, edad,
  confianza, incertidumbre): detección → geolocalización con FOV/actitud/gimbal/DEM;
  GNSS del piloto (`position.rs`) como objetivo; fusión con rechazo de saltos.
- **Comportamientos deterministas:** `Hover`, `Goto`, `Follow`, `Watch`, `Search`,
  `Return`, `Land`, con la tabla única de umbrales de objetivo (edad, salto,
  incertidumbre, confianza, frames coherentes) y fallback `Hold`→`Return`→`Land`
  según batería/tiempo si el piloto no responde en `decision_timeout` (p. ej. 10 s).
- **Lenguaje natural/LLM (opcional):** esquema estricto con lista blanca de
  comportamientos/parámetros; jamás toca límites, ganancias, geocerca, perfil ni modo;
  revalidación completa en supervisor tras confirmación del piloto; resistencia a
  prompt injection; la frase puede contener ubicación → aviso de privacidad y opción
  local; caducidad de la propuesta; nunca en el hilo de control ni en la caja negra
  con secretos. VLA/RL quedan como experimento en `demo_sim`, siempre bajo supervisor.

---

## 7. Ajustes de Autopilot (mockup y modelo de datos)

Mockup interactivo en **Grafito** (HTML offline, 1280×800 y 960×600):
[`cometa-diseno/Autopilot/index.html`](../../../cometa-diseno/Autopilot/index.html)
(abre en navegador; ver `Guia.md` y `Sistema/README.md`).

Pestañas y campos (valores por defecto; el mockup usa los mismos):

| Pestaña | Contenido / campos |
|---|---|
| **Vuelo** | estado (`NO DISPONIBLE/EN TIERRA/LISTO/ACTIVO`), compuertas visibles, comportamiento (`Hover`, `Goto`, `Follow`, `Watch`, `Search`, `Return`, `Land`), botones ACTIVAR (mantener 1,2 s), TOMAR CONTROL, RTH, ATERRIZAR |
| **Seguimiento** | fuente (GNSS piloto / detección), `follow_dist_m` 15 (5–100), `follow_alt_m` 20 (5–60), `max_speed_ms` 4 (1–10), zona muerta 1,5 m, `target_timeout_s` 2 (1–10), `max_target_jump_m` 10 (2–50) |
| **Búsqueda** | patrón (peine/espiral/sector), solape 30 % (10–60), FOV 90° (50–120), altitud 40 m, separación calculada, `max_mission_time_s` 180 (30–600), presupuesto reserva 25 % |
| **Seguridad** | `max_alt_agl_m` 60 (10–120), `max_dist_m` 200 (30–500), `vz_max` 1,5 m/s, batería RTL 25 % / land 15 %, `takeover_stick` 0,15, umbral de frescura, demo/real; resumen EKF/geocerca/failsafes |
| **IA y percepción** | detector ONNX activo, clases, confianza 0,5, resolución 640/960/1280, tracker, fusión GNSS+visión, orden por lenguaje natural (aviso: nunca manda sticks) |
| **Calibración** | perfil por dron (Neo/CRSF/Betaflight/MAVLink), `hover_throttle`, `k_tilt`, `k_thr`, `k_yaw`, `tau`, wizard de pasos, estado (sin perfil/conservador/calibrado) |
| **Dispositivo** | driver, capacidades (sticks, posición, altura, rumbo, batería, failsafe), nivel IA (Full/Assist/No), checklist específica (MSP OVERRIDE/máscara/ARM fuera, CRSF failsafe/altitud, Neo RTH, MAVLink FS/FENCE/RC_OPTIONS) |
| **Registro** | últimos eventos de caja negra con transición y motivo; exportar |

- Estados: inicial, cargando, sin datos, pendiente de aplicar, aplicado, error con
  motivo; `Aplicar cambios`/`Restablecer` por pestaña conservando borradores.
- Accesibilidad: foco visible, teclado, ≥44 px, contraste, texto al 200 %, 7 idiomas
  (`ui.tsv` y `studio.tsv`), aviso permanente «Maqueta local / datos de ejemplo» en
  el mockup y «No envía órdenes» hasta que exista la fase real.
- Cualquier cambio de un límite con IA activa requiere confirmación y solo aplica al
  siguiente `Activo` (no en caliente) o baja a `Pausa`.

---

## 8. Cómo montarlo (resumen ejecutable)

Guía completa: [`autopilot-montaje.md`](autopilot-montaje.md). Esencial:

1. **Hardware mínimo por enlace** (tabla completa en montaje §1.1): Neo = PC con BLE
   y Wi-Fi + batería; CRSF = módulo ELRS USB-serie (400 000 baudios por defecto) +
   receptor en el dron; Betaflight = FC con receptor real + GPS/baro si se quiere
   `Goto`/`Hold`; MAVLink = ArduPilot/PX4 con `udpin:0.0.0.0:14550` o serie.
2. **Config de seguridad antes de la IA:** Neo = home/GPS/batería/RTH del dron y
   `--firefight` 5/5; CRSF = failsafe del receptor/FC probado; Betaflight = config 2
   MSP OVERRIDE con `msp_override_channels_mask=15`, `msp_override_failsafe=OFF`,
   ARM/kill/MSP OVERRIDE en AUX físicos (ver CLI en montaje §1.4); MAVLink = leer y
   verificar `FS_GCS_*`, `FS_THR_*`, `BATT_FS_*`, `FS_EKF_*`, `FENCE_*`, `RTL_ALT`,
   `RC_OPTIONS`.
3. **Banco:** hélices fuera; comprobar telemetría, parámetros, `MSP_RC`, ejes
   (mover cada stick del mando y verlo en el FC/Cometa), failsafe apagando Cometa;
   dron atado para la primera pasada con motores.
4. **Calibración:** perfil por (driver, firmware, modo) con `demo_sim` → SITL →
   atado; valores por defecto y límites en montaje §3.
5. **Simulación:** `cargo test --workspace --locked`; SITL ArduPilot
   (`sim_vehicle.py`/MAVProxy UDP 14550, Docker) y PX4 SITL; mocks Betaflight/CRSF
   y `demo_sim`. Comandos en montaje §4.
6. **Puesta en marcha:** preflight → despegue manual → activar IA (mantener 1,2 s)
   → probar `Hover`, `Goto` corto, `Follow` a paso lento, `Watch`, `Return` → tomar
   control con stick/botón → aterrizar → revisar caja negra. Checklist completa en
   montaje §5.
7. **Plan B siempre:** mando/emisora con failsafe y switch físico de override listos;
   si algo no está claro, no se arma.

---

## 9. Verificación, evidencias y puerta de oferta

### 9.1 Criterios medibles (por driver y fase)

| Criterio | Umbral | Cómo se mide |
|---|---|---|
| Takeover desde flanco físico | ≤ 100 ms hasta primer frame sin ejes IA | test con reloj con relojes inyectados + driver mock |
| Frame de IA caducado | postura segura en el siguiente tick (≤ 1 periodo) | test con comando vencido en los 4 drivers |
| Mapeo canónico | 0 diferencias en extremos ±1, con modo/invert/gain/expo distintos | test de tabla por driver |
| `MANUAL_CONTROL` | x=pitch, y=roll, z=0..1000, r=yaw, target=sysid | parseo de datagrama en mock + SITL |
| Estabilidad | sin divergencia en Monte Carlo 500 casos (latencia 100–500 ms, ruido GNSS 1–5 m, viento 0–8 m/s, hover ±20 %, pérdida 1–2 paquetes); sobrepaso < 15 %; deriva estacionaria < 3 m P95 | planta independiente + `demo_sim` |
| Hover/Goto en simulación | deriva < 3 m/60 s; Goto 100 m en ≤ tiempo declarado; Hold tras pérdida de objetivo ≤ 2 s | `demo_sim` y SITL |
| Seguridad | 100 % de la matriz de abortos (§5.2) pasa con fallos inyectados; 0 frames con datos rancios o fuera de límites | suite de integración |
| Caja negra | toda transición con motivo, replay determinista, sin bloquear el lazo (disco lento probado) | tests + `demo_sim` |
| Hardware por firmware | checklist firmada por firmware (MAVLink, Betaflight 4.5/2025.12 vs 2026.6+, CRSF, Neo) | banco + atado + VLOS |

### 9.2 Matriz mínima de tests

- **Unitarios puros:** árbitro, `StickSemantics`, control por modo, anti-windup,
  calibración, `fence` (cilindro/polígono/antimeridiano/AGL), `follow`, `watch`,
  `search`, `TargetTracker`, supervisor, caja negra.
- **Integración de drivers (sin hardware):** Neo (test DUML), CRSF (`crsf_sim`),
  Betaflight (`betaflight_mock`), MAVLink (mock UDP existente): cada uno verifica
  inyección canónica, takeover, postura segura, parada, `dry`, pánico.
- **`demo_sim`:** lazo cerrado con el piloto virtual; perfiles Angle/Whoop y viento;
  planta independiente para no validar circularmente.
- **SITL ArduPilot/PX4** (`scripts/autopilot-sitl.sh` previsto): Goto, misión,
  RTL por batería/geocerca, pérdida de enlace, takeover; documentado en `docs/SITL.md`.
- **HITL/banco:** hélices fuera → atado → VLOS cronometrado, por firmware.
- **Puerta de oferta:** ningún modo se muestra «disponible» sin sus tests verdes,
  banco y (si aplica) vuelo documentado; cada driver se etiqueta `experimental`
  hasta su validación. `docs/DRIVERS.md`, `docs/SITL.md`, `docs/grafito-salida.md`
  y `CHANGELOG.md` se actualizan **en la misma fase** que cambia la capacidad.

---

## 10. Hoja de ruta corregida (fases)

| Fase | Entregables | Aceptación |
|---|---|---|
| **0. Contratos y árbitro** | `StickFrame` canónico + conversión pura por driver; `PilotInputs`/árbitro en `Shared` con generación/expiración; corrección `MANUAL_CONTROL` y filtro `sysid`; `Capabilities`+`TelemetryFreshness`+`BatteryStatus` normalizados; guardas `dry`/pánico en los 4 drivers; tests de tabla. Sin IA en vuelo. | Tests por driver en verde con mando físico; salida IA idéntica con modo/invert/gain/expo distintos; `dry` bloquea todo; docs actualizadas. |
| **1. Piloto virtual puro** | `pilot/control.rs` con `StickSemantics`, lazos, anti-windup, rampas, calibración; `demo_sim` + planta independiente; `Hover` y `Goto` en simulación. | Monte Carlo §9.1 pasa; deriva <3 m/60 s; sin divergencia; tests unitarios puros. |
| **2. Supervisor, seguridad y UI** | Estado/gates/abortos con baseline y takeover ≤100 ms; postura segura por modo; watchdogs reales; caja negra en hilo aparte; panel Autopilot real y mockup como guía; `Device` con checklist y nivel IA; CRSF/Betaflight/MAVLink/Neo según §3.2-3.4. | Matriz de abortos 100 %; takeover ≤100 ms; cero frames fuera de límites; checklist MSP/CRSF/MAVLink/Neo verificada en banco; docs/changelog. |
| **3. Navegación y retorno** | `Goto`, `Return`, `Land`; RTH nativo si verificado; SITL ArduPilot/PX4; `docs/SITL.md`. | Goto 100 m/Return/Land en `demo_sim` y SITL; RTL por batería/geocerca/link; `Land` no cancelable por IA. |
| **4. Seguir y Vigilar** | `Follow` (GNSS piloto/objetivo), `Watch` (órbita/ROI), selección de objetivo en mapa; pruebas de salto/ruido/pérdida. | Convergencia sin sobrepaso >15 %; salto ignorado; pérdida → Hold ≤2 s; nunca sale de geocerca/AGL. |
| **5. Buscar, visión y voz** | `Search` con FOV/solape reales, presupuesto de energía con batería válida, pausa/aviso/reanudar; `TargetTracker` + geolocalización; orden natural (LLM) con esquema estricto y modelo de amenazas. | Cobertura completa en simulación; detección pausa y no mueve con falsos positivos; presupuesto conservador; tests de prompt injection y salida malformada. |
| **6. Hardware, pulido y publicación** | Validación por firmware (banco/atado/VLOS), calibración real, docs ES/EN, capturas, GIF, versión, web. | Checklist §9.1 firmada por driver/firmware; CI verde; docs publicadas; no se publica ningún modo sin evidencia. |

---

## 11. Riesgos, legal y supuestos a validar

- **Riesgos principales:** inestabilidad del lazo con latencia real; error de modelo
  por modo; fallo de batería/frescura; pérdida de pad/ARM; MSP congelado en
  Betaflight viejo; confusión de datum altitud; falsos positivos de IA. Cada uno
  tiene test/mitigación en §3–§5 y supuesto a validar abajo.
- **Legal (EASA/AESA):** categoría abierta: VLOS, ≤120 m **sobre el terreno** (AGL
  con DEM), no sobre personas/aglomeraciones, zona permitida y registro/seguro/clase
  según subcategoría; `Follow`/`Watch`/detección con cámara implican privacidad
  (GDPR) y deben avisarse; no BVLOS ni evitación de obstáculos; si se comercializa
  con autonomía fuera de categoría abierta, valorar Specific Category (SORA/STS).
- **No-objetivos:** autonomía sin piloto, despegue/armado por IA, control de sticks
  por LLM/VLA, BVLOS, obstáculos sin sensores, cambio de parámetros del FC sin acción
  explícita, sustituir failsafes nativos.

**Supuestos a validar con hardware (no dar por hechos):** tasa/latencia real y signos
de OSD/sticks de Neo; altitud relativa/home de CRSF; configuración MSP OVERRIDE y
comportamiento de firmware de Betaflight; mapeo real de `MANUAL_CONTROL` y
`RC_OPTIONS`/override de ArduPilot/PX4; respuesta `AxisResponse` por dron/modo;
`hover_throttle` vs batería/carga; flag `soc`/voltaje bajo carga; comportamiento de
dos mandos a la vez; geocerca/RTH nativos en vuelo real.

---

## 12. Documentos y enlaces

- Montaje paso a paso: [`autopilot-montaje.md`](autopilot-montaje.md)
- Revisión hostil completa: [`autopilot-revision-hostil.md`](autopilot-revision-hostil.md)
- Mapa de implementación (Fases 0–2): [`autopilot-implementacion.md`](autopilot-implementacion.md)
- Mockup de Ajustes (Grafito, offline): [`cometa-diseno/Autopilot/index.html`](../../../cometa-diseno/Autopilot/index.html)
- Plan rev. 3 (base): [`2026-12-15-autopilot-final.md`](2026-12-15-autopilot-final.md)
- Investigación y fuentes: [`2026-12-15-autopilot.md`](2026-12-15-autopilot.md) y
  [`autopilot-revision-hostil.md`](autopilot-revision-hostil.md) §Fuentes.

**Estado:** plan definitivo para revisión de José. No hay código de vuelo autónomo
implementado todavía; la siguiente acción es aprobar y arrancar la Fase 0.



