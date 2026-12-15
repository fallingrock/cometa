# Autopilot IA Universal — cómo montarlo (guía de campo)

> **Hipótesis de montaje pendientes de validación.** Evita usar este borrador como guía operativa. Consulta el [plan vigente de Cometa Autopilot](README.md).

> **Estado real (2026-12-15):** esta guía acompaña al
> [plan final](2026-12-15-autopilot-final.md) (rev. 3). El piloto virtual y el
> árbitro de ejes **aún no están implementados** (`crates/core/src/pilot/` no
> existe; `crates/cometa/src/autopilot.rs` sigue siendo la maqueta local). Lo que
> sí existe es la base de cada enlace (`crsf.rs`, `betaflight.rs`, `mavlink.rs`,
> `neo.rs`) y la configuración de seguridad que hay que dejar hecha **antes** de
> que la IA pueda tocar sticks. Los comandos y ajustes de la IA se marcan como
> *(cuando exista)*.
>
> **Regla de oro:** la IA nunca arma, nunca despeja y nunca cambia de modo. Todo
> lo que sigue prepara el dron y el banco para que el piloto lo haga a mano y la
> IA solo entre en vuelo armado, con el botón de pánico bajo el pulgar.

---

## 1. Requisitos y configuración por enlace

### 1.1 Matriz de hardware y software

| Enlace | Dónde se enchufa Cometa | Hardware mínimo | Software / sistema | Driver en repo |
|---|---|---|---|---|
| **DJI Neo 1** | BLE (emparejado) + Wi-Fi del PC al AP del Neo | PC con Bluetooth LE y Wi-Fi 2,4 GHz; mando DJI o teclado; baterías cargadas | Windows (WinRT BLE + `netsh wlan`) o macOS (btleplug + `networksetup`); Linux solo con `--no-wifi` | `crates/core/src/drivers/neo.rs` |
| **ELRS / CRSF** | USB serie del módulo emisor ELRS | Módulo externo USB-serie (BETAFPV ELRS Micro TX 2,4 GHz, RadioMaster Ranger, Nano TX), receptor ELRS en el dron, mando para Cometa (XInput) | macOS/Linux/Windows; puerto serie explícito | `crates/core/src/drivers/crsf.rs`, `crates/core/src/crsf.rs` |
| **Betaflight (MSP)** | USB VCP de la controladora | FC Betaflight con receptor real (ELRS/CRSF o SBUS) + GPS/baro si se quiere `Goto`/`Hold` | Cometa no abre VCP para CRSF; el driver MSP lo abre a 115 200 | `crates/core/src/drivers/betaflight.rs`, `betaflight_msp.rs` |
| **MAVLink** | UDP o serie | ArduPilot o PX4 con telemetría MAVLink (radio telemétrica USB, UDP por Wi-Fi/ESP32 o SITL) | Cometa se conecta por `udpin`/`udpout`/`serial` | `crates/core/src/drivers/mavlink.rs` |

**Comprobaciones previas en el PC**

- Puertos serie: Cometa abre siempre por `crates/core/src/ports.rs` (`abrir`). El
  VCP de una controladora (`0483:5740` STM32, `2e3c:5740` AT32, `28e9:018a` GD32)
  **no se abre nunca** desde el selector CRSF: un byte `R` o `#` seguido de 100 ms
  de silencio la reinicia al bootloader o la mete en CLI (`docs/DRIVERS.md:69-77`).
  Para CRSF elige **tú** el puerto del puente USB-serie del módulo; «Buscar
  receptor» no sondea esos puentes.
- Windows: puertos `COMx` (mira Administrador de dispositivos). macOS:
  `/dev/cu.usbmodem*` o `/dev/cu.usbserial-*`. Linux: `/dev/ttyUSB0`/`/dev/ttyACM0`.
- El módulo ELRS con ESP32 se reinicia si DTR/RTS quedan activos; Cometa los pone a
  falso al abrir. No abuses de reconectar el USB en caliente.

### 1.2 DJI Neo (DUML/SWUDP)

- **Emparejado:** el Neo se empareja por BLE QuickConnect (servicio `0xFFF0`,
  notificación `0xFFF4`, escritura `0xFFF5`). El dron devuelve SSID, clave y BSSID
  del AP oculto; el PC se une a `192.168.2.x` y habla SWUDP con `192.168.2.1:9003`
  (`docs/DRIVERS.md:50-57`).
- **Qué hardware hace falta:** el propio Neo con batería, un PC con BLE y Wi-Fi, y
  opcionalmente el mando DJI (los botones de despegue/aterrizaje/gimbal son del
  mando o del teclado; la IA nunca los pulsa). En Windows el Wi-Fi se gestiona con
  `netsh wlan`; en macOS con `networksetup`; en Linux sin Wi-Fi automático hay que
  arrancar con `--no-wifi`.
- **Lo que NO hay:** el Neo 1 no expone misiones/waypoints ni MAVLink; el
  aterrizaje automático no funciona con el comando oficial (Cometa mantiene gas
  mínimo hasta 15 s, `LAND_MAX_SECS`), así que `Land` de la IA es throttle mínimo
  sostenido. RTH/geocerca/batería propios del Neo (`gohome_state`, `GOHOME`) quedan
  como capa nativa y se prueban en banco con `cometa --firefight`.
- **Antes de volar con IA:** enlace estable, vídeo HEVC activo, GPS ≥ 12 satélites
  estables 10 s, home fijado y batería por encima de `batt_land_soc` (12 % por
  defecto; perfil *primer-vuelo* con 20 % y geocerca 30 m / 30 m). El flujo de
  despegue y la puerta de neutral (`NEUTRAL_ARM_DELAY_S = 0.25 s`) siguen siendo
  del piloto (`docs/primer-vuelo.md:36-62`).

### 1.3 ELRS / CRSF

- **Módulo y puerto:** módulo externo ELRS por USB-serie conectado al PC. En
  **F1 → BETAFPV** elige el puerto **manualmente** (no vale un nombre guardado:
  Windows renumera los COM). Baudios por defecto **400 000** (`crates/core/src/crsf.rs:21`,
  `BAUD_DEFAULT`); se puede cambiar en el selector (400k es lo estándar del módulo;
  algunos firmwares usan 420k/115200: prueba 400 000 primero).
- **Canalización:** CRSF transporta 16 canales de 11 bits en AETR (A=CH1, E=CH2,
  T=CH3, R=CH4). El canal de ARM del modelo es **CH5 (índice 4)** por defecto y se
  configura por `arm_channel` (5..16); Cometa lo pone a `axis_to_channel(1.0)` cuando
  el slot del mando está confirmado y a fondo (`crsf.rs:201-268`). Los ejes salen a
  100 Hz (`SEND_INTERVAL_MS = 10`).
- **Receptor en el dron:** enlaza el receptor ELRS con el módulo antes de conectar
  Cometa. El módulo es la emisora; el dron sigue recibiendo por su receptor.
- **Failsafe del receptor (obligatorio):**
  - Betaflight: configura el failsafe del FC (procedimiento Drop/Land o GPS Rescue
    si lo tienes) y pruébalo con hélices fuera apagando el módulo o cerrando Cometa.
  - ArduPilot: `FS_THR_ENABLE` (RTL/Land) y `RC_FS_TIMEOUT`; Cometa no depende de
    ello pero es la última red si el proceso muere.
- **En Cometa:** la sesión arranca en **SEGURO**; para pasar a control se exige
  confirmación, estadísticas del módulo recientes con enlace positivo, telemetría del
  FC, mando presente, gas al mínimo y resto de ejes centrados (`docs/DRIVERS.md:83-88`).
  **Gas mínimo** (tecla L) mantiene el gas abajo hasta cerrar la sesión. CRSF no
  tiene despegue, aterrizaje automático, geocerca, RTH ni gimbal.
- **Aviso de implementación actual:** en el driver de hoy el ARM es un canal AUX
  que envía Cometa (CH5), no un switch físico independiente, y la pérdida del mando
  de Cometa pone canales seguros y `dry` (`crsf.rs:227-260`). La IA solo debe
  engancharse cuando exista el árbitro y el piloto conserve el switch físico de
  armado/desarme en su emisora real si el modelo la lleva; si no, el ARN del modelo
  es el canal que manda Cometa y el takeover es soltar el mando o cerrar sesión
  (el receptor debe entrar en failsafe). **Riesgo P0 reconocido** en
  [autopilot-revision-hostil.md](autopilot-revision-hostil.md) (P0-4/P0-5).

### 1.4 Betaflight (MSP OVERRIDE)

**Configuración 2 únicamente** (nunca 1 con `RX_MSP` como único receptor). Fuente:
[Betaflight — Controlling Betaflight From a Companion Computer Over MSP](https://betaflight.com/docs/wiki/guides/current/MSP-Companion-Computer-Control).

**CLI concreto** (Betaflight Configurator → CLI; revisa antes `version` y
`dump`/`diff`):

```
version                      # apunta la versión: 4.5.x / 2025.12.x vs 2026.6+
feature -RX_MSP              # NO usar MSP como único receptor
set msp_override_channels_mask = 15   # bits 0-3 = roll,pitch,throttle,yaw
set msp_override_failsafe = OFF       # pierde RC del piloto -> failsafe normal
set failsafe_procedure = ...          # deja tu procedimiento (Drop/Land/GPS Rescue)
save
```

- **Máscara `15`:** solo los 4 canales de sticks (roll, pitch, throttle, yaw) pasan
  por MSP. **ARM, kill y el switch MSP OVERRIDE van en canales AUX del receptor
  real**, fuera de la máscara. En la pestaña **Modes** asigna `MSP OVERRIDE` a un
  canal AUX (p. ej. AUX4) con un switch físico de tu emisora; `ARM` y `BEEPER`/kill
  a otros AUX. La IA no puede armar ni desarmar.
- **`msp_override_failsafe = OFF`:** si se pierde el RC del piloto, sigue mandando
  el failsafe normal del FC (no lo secuestra el companion).
- **Verificación por `MSP_RC`:** con el FC conectado (hélices fuera y batería
  externa si hace falta) lee `MSP_RC` y comprueba:
  1. Con **MSP OVERRIDE apagado**, mover los sticks del mando real mueve CH1–CH4
     en `MSP_RC` y en la pestaña Receiver; con override encendido, los 4 canales
     los manda Cometa y el switch de override no cambia por MSP.
  2. Con el switch de ARM en el mando real, `MSP_STATUS` refleja armado/desarmado;
     con Cometa enviando `MSP_SET_RAW_RC` y ARM abajo, el FC **no** arma.
  3. Apagar MSP OVERRIDE devuelve el control al piloto **al instante**.
  4. La máscara leída (`MSP_OVERRIDE`/`MSP_RC` en cli/dump) coincide con `15`.
- **Firmware 4.5.x / 2025.12.x vs 2026.6+:**
  - **4.5.x y 2025.12.x:** si el companion deja de enviar, el FC **retiene
    indefinidamente los últimos valores MSP** (congela sticks). Por eso Cometa
    nunca puede «callar en caliente»: ante fallo debe seguir emitiendo postura
    segura continua (actitud neutra + throttle reducido) y el piloto recupera con
    el switch físico de MSP OVERRIDE. Si el proceso muere de golpe, solo queda ese
    switch y el failsafe del receptor.
  - **2026.6+:** el FC vuelve al receptor a los **300 ms** si no llegan frames MSP
    (`RX_MSP_RC_FRAME_FRESH_MS`). Aun así, el switch físico y la máscara 15 siguen
    siendo obligatorios.
  - Prueba concreta de banco: con hélices fuera y override activo, mata el proceso
    de Cometa a propósito y mira si el FC vuelve al receptor (2026.6+) o mantiene
    las últimas salidas (4.5/2025.12). Apúntalo en la checklist.
- **Driver actual:** `crates/core/src/drivers/betaflight.rs` va por USB serie a
  **115 200** (`MSP_BAUD`), tick de 50 ms (20 Hz), envía `MSP_SET_RAW_RC` en µs AETR
  (1000–2000, centro 1500) y lee `MSP_STATUS`/`MSP_ATTITUDE`/`MSP_RAW_GPS`/
  `MSP_ALTITUDE`/`MSP_ANALOG`. **Hoy la app no lo instancia** (`docs/DRIVERS.md:111`);
  el banco USB de solo lectura sí está en **CONEXIÓN › Betaflight**. El driver actual
  arma por AUX1 (`AUX_ARM_CHANNEL = 4`, 1900 µs) —eso es configuración 1, prohibida
  para IA—; la fase 0/2 la sustituye por lectura del árbitro y exige config 2 con
  ARM fuera de la máscara.
- **GPS/barómetro:** sin GPS + baro solo hay actitud y batería; `Goto`/`Hold`
  posicionales no se ofrecen (máximo `Assist`). Con GPS, los gates de despegue
  limitan `min_sats` a 6 (`GPS_TAKEOFF_CAP`).

### 1.5 MAVLink (ArduPilot / PX4)

- **Endpoint:** por defecto `udpin:127.0.0.1:14550` (`crates/core/src/settings.rs:197`).
  Formatos admitidos (`mavlink.rs:193`): `udpin:0.0.0.0:14550` (escucha al
  vehículo), `udpout:127.0.0.1:14550` (envía hacia QGC/SITL), `serial:COM4:57600`
  o `serial:/dev/cu.usbserial-XXXX:57600` (radio telemétrica a 57 600 baudios).
  Cometa envía HEARTBEAT GCS (sysid 255) a 1 Hz, `MANUAL_CONTROL` a 20 Hz
  (`MC_AXIS_MAX = 1000`), ARM/DISARM y `NAV_LAND` por `COMMAND_LONG` esperando
  `COMMAND_ACK` (timeout 3 s). Empieza siempre en **SEGURO** (`dry`).
- **ArduPilot — parámetros a leer y verificar por `PARAM_REQUEST_READ`/`PARAM_VALUE`**
  (o con MAVProxy `param show FS_*`, `param show FENCE_*`):

| Grupo | Parámetros | Valor de montaje | Fuente |
|---|---|---|---|
| GCS failsafe | `FS_GCS_ENABLE`, `FS_GCS_TIMEOUT` | `1`, ≤ 5 s (def. 5); acción RTL/Land según tu FC | <https://ardupilot.org/copter/docs/gcs-failsafe.html> |
| Radio failsafe | `FS_THR_ENABLE`, `FS_THR_VALUE`, `RC_FS_TIMEOUT` | Activo, RTL/Land; Cometa no depende de él | <https://ardupilot.org/copter/docs/radio-failsafe.html> |
| Batería | `BATT_LOW_VOLT`, `BATT_CRT_VOLT`, `BATT_FS_LOW_ACT`, `BATT_FS_CRT_ACT`, `BATT_LOW_MAH`, `BATT_CRT_MAH` | LOW=RTL (2), CRT=Land (1), umbrales coherentes con tu pack | <https://ardupilot.org/copter/docs/failsafe-battery.html> |
| EKF | `FS_EKF_ACTION`, `FS_EKF_THRESH` | Acción 1–3 (Land/AltHold), `FS_EKF_THRESH` > 0 (rechazar 0) | <https://ardupilot.org/copter/docs/common-ekf-inav-failsafe.html> |
| Geocerca | `FENCE_ENABLE`, `FENCE_TYPE`, `FENCE_ACTION`, `FENCE_ALT_MAX`, `FENCE_RADIUS`, `FENCE_MARGIN`, `FENCE_OPTIONS`, `FENCE_ALT_MIN` | `1`; tipo alt+círculo; acción RTL/Land; `FENCE_ALT_MAX` ≤ 60 m (y ≤ 120 legales); `FENCE_RADIUS` ≤ 200 m; `FENCE_OPTIONS` bit 0 activo | <https://ardupilot.org/copter/docs/common-geofencing-landing-page.html> |
| Guided | `GUID_TIMEOUT`, `GUID_OPTIONS` | 3 s (def.); sin setpoints del companion frena o queda en hover | <https://ardupilot.org/copter/docs/ac2_guidedmode.html> |
| RTL / misión | `RTL_ALT`, `RTL_SPEED`, `WP_SPD`, `WP_ACC`, `WP_ACC_Z` | `RTL_ALT` ≤ techo de sesión (en cm; 6000 = 60 m), velocidades acordes a `max_speed_ms` | <https://ardupilot.org/copter/docs/follow-mode.html> |
| Follow (solo si lo usas nativo) | `FOLL_ENABLE`, `FOLL_SYSID`, `FOLL_DIST_MAX`, `FOLL_OFS_*`, `FOLL_ALT_TYPE`, `FOLL_TIMEOUT` | Informativo; Cometa hace Follow por sticks, no depende de él | <https://ardupilot.org/copter/docs/follow-mode.html> |

- **PX4 — equivalentes:**

| Grupo | Parámetros | Valor de montaje | Fuente |
|---|---|---|---|
| Pérdida de enlace/RC | `COM_RCL_EXCEPT`, `NAV_RCL_ACT` (Return/Land) | Failsafe RC/telemetría activo; política Return→Land | <https://docs.px4.io/main/en/config/safety> |
| Offboard loss (si se usa backend nativo futuro) | `COM_OF_LOSS_T`, `COM_OBL_RC_ACT` | ≥ 0,5 s; acción Return/Land; prueba de vida ≥ 2 Hz | <https://docs.px4.io/main/en/flight_modes/offboard> |
| Geocerca | `GF_*` (cilindro alrededor de home) | Radio ≤ 200 m, altura ≤ 60 m; `GF_ACTION` Return/Land | <https://docs.px4.io/main/en/flying/geofence> |
| Follow-Me | `FLW_TGT_HT` (mín. 8 m), `FLW_TGT_DST`, `FLW_TGT_ALT_M`, `FLW_APPROACH_ANG` | Solo si se usa Follow-Me nativo; `FOLLOW_TARGET.alt` es AMSL | <https://docs.px4.io/main/en/flight_modes_mc/follow_me> |

- **Canal de modo:** `MANUAL_CONTROL` se convierte en RC override en ArduPilot; no
  se tocan canales de modo/AUX (ArduPilot desaconseja mezclar el canal de modo con
  el joystick: <https://github.com/ArduPilot/ardupilot/issues/33161>). El piloto
  conserva su RC; si cambia de modo, el supervisor detecta el modo inesperado y sale
  de `Activo`. En PX4 valida en SITL que `MANUAL_CONTROL` responde en
  Manual/ALTCTL; si no, se usa `RC_CHANNELS_OVERRIDE`.
- **Verificación:** en preflight, lee los parámetros con `PARAM_REQUEST_READ` y
  compara contra tus límites de sesión (`max_alt_m = 60`, `max_dist_m = 200`). Si
  falta `FS_GCS_*`, `FENCE_*` o `FS_EKF_*`, o es más permisivo, la UI debe avisar y
  aplicar los límites virtuales más estrictos (o bloquear la activación si falta lo
  obligatorio). Firma MAVLink 2 opcional por sesión, clave fuera de logs
  (<https://mavlink.io/en/guide/message_signing.html>). Cierra el hueco de
  `ingest` (`mavlink.rs:737-788`): descartar telemetría de otro `sysid` y forzar
  `Fallo` ante un segundo GCS.

---

## 2. Montaje y banco

### 2.1 Reglas de banco (sin excepciones)

1. **Hélices fuera** siempre que se conecte batería al FC o se envíen sticks. Si el
   modelo no permite quitarlas sin dañarlas (p. ej. Neo), el dron se queda en el
   suelo, **atado**, sin armar en banco; el banco con motores es solo para
   comportamientos ya cubiertos por tests/lógica (`--firefight`).
2. **Dron atado** (correa/abrazadera a un peso firme) para la primera pasada con
   motores, en una zona despejada, sin personas, mascotas ni objetos que salgan
   despedidos.
3. **VLOS** y zona permitida en el mapa AESA/zona local; techo de banco: no se
   vuela en interiores estrechos con hélices puestas.
4. **Batería del FC con interruptor accesible** y extintor/cloth si es un quad de
   tamaño medio; en Betaflight la batería externa es obligatoria para alimentar los
   ESCs con USB conectado a veces no basta.
5. **Un solo programa por puerto:** Betaflight Configurator, MAVProxy/QGC y Cometa
   no comparten VCP ni el mismo puerto serie. Cometa no abre VCP para CRSF.
6. **Plan B al lado:** mando DJI / emisora con failsafe configurado / botón de
   parada. Si algo no está claro, no se arma.

### 2.2 Qué verificar sin volar

- **DJI Neo:** con batería sin hélices o en suelo, comprueba enlace «EN VIVO»,
  telemetría (sats, home, batería, OSD), vídeo HEVC, respuesta de sticks en pantalla
  con SEGURO (se ven pero no se envían) y `cometa --firefight` (5/5 PASS). Mira
  `gohome_state` y que el home esté fijado.
- **CRSF:** módulo reconocido en el puerto elegido, baud 400 000, estadísticas de
  enlace recientes. En el FC (Betaflight Configurator pestaña Receiver o MAVProxy
  `rc_channel` si es ArduPilot) mueve cada eje desde Cometa con SEGURO **quitado y
  hélices fuera** y confirma AETR, direcciones e inversiones. Comprueba que apagar
  el módulo dispara el failsafe del receptor/FC configurado.
- **Betaflight:** lee `version`, `msp_override_channels_mask`, `msp_override_failsafe`,
  `MSP_RC`, `MSP_STATUS` y `diff`; verifica interruptor físico de MSP OVERRIDE,
  ARM y kill en AUX reales fuera de máscara; prueba a matar Cometa (ver 1.4). Haz
  copia del `diff`/`dump` antes de tocar nada.
- **MAVLink:** `HEARTBEAT` del vehículo recibido, telemetría estable, `PARAM_*`
  coincide con la tabla 1.5, ARM/DISARM se rechazan con SEGURO y con una orden
  `NAV_LAND` de prueba (si aplica) se responde `COMMAND_ACK`. En SITL basta
  `status`/`arm` de MAVProxy para comparar.

### 2.3 Conexión PC ↔ enlace

| Enlace | Windows | macOS | Notas |
|---|---|---|---|
| **Neo** | BLE por WinRT; Wi-Fi con `netsh wlan` (Cometa crea perfil temporal y restaura perfiles automáticos) | BLE con `btleplug`; Wi-Fi con `networksetup` | Mantén el móvil fuera del AP del Neo; Linux requiere `--no-wifi` |
| **CRSF** | `COMx` del puente USB-serie (CP210x/CH34x/FTDI/ESP32), elegido a mano | `/dev/cu.usbserial-*` o `cu.usbmodem*` | No es el VCP del FC; 400 000 baudios por defecto; DTR/RTS a falso |
| **Betaflight** | `COMx` VCP STM32/AT32/GD32 (banco USB de solo lectura en CONEXIÓN › Betaflight) | `/dev/cu.usbmodem*` | 115 200 baudios; el driver de vuelo aún no está cableado a la UI |
| **MAVLink** | `udpin:0.0.0.0:14550` o `serial:COMx:57600` | `udpin:0.0.0.0:14550` o `serial:/dev/cu.usbserial-*:57600` | Ajuste `mavlink_endpoint` en ajustes; el firewall de macOS/Windows debe permitir UDP 14550 |

---

## 3. Calibración del piloto virtual

> *(Cuando exista el módulo `pilot/`: hoy esto describe los valores y el método que
> fija el plan final, secciones 3.2 y 3.3.)*

### 3.1 Valores por defecto y límites

| Parámetro | Default conservador | Límites / notas |
|---|---|---|
| `hover_throttle` | **0.5** inicial; se aprende en vuelo manual con `\|vz\| < 0.3 m/s` e `in_air` | **0.25–0.75**, por perfil (driver, `vehicle_id`), persistido en `settings.json` → `ai_profiles` |
| `k_tilt` | **0.4·g** de aceleración por stick completo | calibrable por dron; el stick de inclinación se acota a `max_stick_tilt` (p. ej. 0.6) |
| `k_v` / `k_p` | **1.2 s⁻¹** / **0.35 s⁻¹** | lazo velocidad→aceleración y posición→velocidad; PI con anti-windup |
| `k_thr` | ganancia del lazo vertical | throttle acotado a `[hover − 0.35, hover + 0.35]`; rampa `0.05/tick` |
| `k_yaw` | **0.8 s⁻¹**, `yaw_rate_max = 0.6 rad/s` | `e_yaw = wrap(ψ_d − ψ_actual)` |
| Rampa de actitud | `\|Δstick\| ≤ 0.15` por tick a 20 Hz | sin saltos; `Hold` cuando la intención es cero |
| `vz_max` | **1.5 m/s** | descenso suave; `max_speed_ms = 4` por defecto de sesión |
| `tau` | retardo del modelo de respuesta | calibrable; por defecto conservador |
| Frescura | telemetría ≤ **250 ms**; `stale_ai = 250 ms` | > 250 ms congela salida; > 1 s → postura segura/aborto; `reply_timeout_s = 1.5 s` |

### 3.2 Método de calibración por dron

1. **Hover throttle:** despega y mantén hover manual estable (altura > 3 m) sin viento;
   el sistema promedia throttle cuando `|vz| < 0.3 m/s`; persiste el resultado. Si el
   valor aprendido sale < 0.25 o > 0.75, algo va mal (batería, hélice, peso): no
   calibrar, revisar.
2. **Escalón de inclinación (`k_tilt`):** a altura segura y con el piloto al mando,
   aplica escalones pequeños de pitch/roll (p. ej. 0.1 → 0.2 → 0.3) y mide
   aceleración/velocidad por unidad de stick y el retardo `tau`; con viento, repite
   en dos direcciones. La calibración del wizard se hace en banco solo con
   `demo_sim` y SITL; en el dron real se hace **en vuelo manual**, nunca con IA
   activa.
3. **Yaw:** escalón de yaw a altura/media distancia y mide `k_yaw` hasta `yaw_rate_max`
   (0.6 rad/s); verifica sentido de giro y ausencia de acoplo con throttle.
4. **Vertical:** escalón de throttle cerca del hover, mide `k_thr` y `tau` vertical;
   comprueba que la salida nunca pide más de `hover ± 0.35` y que el descenso no
   supera `vz_max`.
5. **Lazo cerrado:** repite en `demo_sim` (planta conocida) los mismos escalones y
   compara `k_tilt`/`tau` con el modelo de la demo; luego en SITL ArduPilot/PX4.
6. **Límites de aceptación:** sin perfil calibrado, el supervisor usa defaults y
   limita a un `v_max` menor; el monitor de coherencia aborta si pedido vs medido se
   desvía > 3 m o > 1.5 m/s durante 1.5 s.

### 3.3 Dónde se calibra cada cosa

| Escenario | Hover throttle | k_tilt / k_yaw / k_thr | Seguridad |
|---|---|---|---|
| `demo_sim` (`--demo`) | Sí (modelo `Sim`, `demo_sim.rs:377`) | Sí, con física de la demo | Sin dron real; repetible y determinista |
| SITL ArduPilot/PX4 | `MP`/Parámetros y hover automático | Escalones por `MANUAL_CONTROL` | Sandbox, sin riesgo |
| Banco con hélices fuera | No aplica (no vuela) | Verifica signos, rampas, saturación y watchdog | Batería externa/atado; solo observación |
| Dron real atado | Solo como referencia con motores mínimos/tethered | No (requiere vuelo) | Última fase, VLOS, altura baja |

---

## 4. Simulación y pruebas

### 4.1 `demo_sim` (oráculo principal)

```
cargo run --release --locked -p cometa -- --demo
```

- Arranca en hover sobre el punto de despegue (`hover_at_home`, `demo_sim.rs:517`),
  permite ensayar `Hover`, `Goto`, `Follow`, `Watch`, `Search`, `Return` y `Land` sin
  dron. Perfiles `SimProfile`: `Assisted` (hover asistido), `WhoopAngle` (Meteor75 Pro
  P1/HD, hover ~35 %, límite 60°), `WhoopAcro`.
- En `--demo` no hay SEGURO (chip SIMULADO); no valida vídeo, decodificador ni
  comportamento real del dron (`docs/primer-vuelo.md:148`).

### 4.2 SITL ArduPilot (MAVProxy, UDP 14550)

1. Instala ArduPilot (`sim_vehicle.py`) o usa la imagen Docker precompilada con SITL
   ([docs ArduPilot](https://ardupilot.org/dev/docs/using-sitl-for-ardupilot-testing.html),
   [tutorial Docker macOS](https://discuss.ardupilot.org/t/run-simulator-sitl-using-pre-built-docker-image-with-your-gcs-macos-xquartz-tutorial/38688)).
2. Arranca Copter en cuadricóptero y salida UDP al puerto de Cometa:

   ```
   sim_vehicle.py -v ArduCopter -f quad --console --map --out=udp:127.0.0.1:14550
   ```

   Con Docker, publica `14550/udp` y conecta Cometa con
   `mavlink_endpoint = udpin:127.0.0.1:14550` (o `udpout:127.0.0.1:14550` si el SITL
   ya publica MAVProxy en ese puerto). Si MAVProxy ocupa 14550, usa `14551` en
   `--out` y en el ajuste de Cometa.
3. Opcional MAVProxy interactivo: `param set FENCE_ENABLE 1`, `param set
   FS_GCS_ENABLE 1`, `param show FENCE_*`, `mode guided`, `arm throttle`,
   `takeoff 10`. Cometa no debe compartir el mismo puerto que otra GCS.
4. El plan prevé un guion `scripts/autopilot-sitl.sh` *(aún no existe en el repo)*
   para levantar SITL + Cometa y registrar la sesión; hasta entonces, estos comandos
   se lanzan a mano.
5. Criterio de salida en SITL: `Hover` estable, `Goto` 100 m, `Return` y `Land` con
   descenso controlado; fallos de enlace/batería/geocerca/modo → salida de `Activo`
   sin pelear. Recuerda que [docs/SITL.md](SITL.md:7-9) avisa de que las pruebas
   locales actuales **no** validan SITL ni hardware: esa validación es la Fase 6.

### 4.3 PX4 SITL

1. Sigue la guía oficial de [PX4 SITL](https://docs.px4.io/main/en/simulation/).
2. `make px4_sitl gz_x500` (o `HEADLESS=1 make px4_sitl gz_x500`); PX4 expone MAVLink
   en UDP `14540/14550` según el `rcS`. Apunta Cometa a ese puerto (`udpout` si el
   SITL escucha en 14540 y no admite `udpin` en el mismo puerto).
3. Comprueba `MANUAL_CONTROL` en Manual/ALTCTL; si no responde, pasa a
   `RC_CHANNELS_OVERRIDE` en las pruebas y verifica `COM_OF_LOSS_T`,
   `COM_OBL_RC_ACT` y `NAV_RCL_ACT`. No mezcles perfiles PX4 y ArduPilot en la misma
   sesión.

### 4.4 Mocks y suite local

| Qué | Dónde | Comando |
|---|---|---|
| Vehículo MAVLink simulado | `crates/core/src/drivers/mavlink.rs:1020-1271` | `cargo test -p cometa-core mavlink` |
| FC Betaflight simulado (`MockFc`) | `crates/core/src/drivers/betaflight.rs` / `betaflight_mock.rs` | `cargo test -p cometa-core betaflight` |
| Módulo CRSF simulado | `crates/core/tests/crsf_sim.rs` (solo macOS/Linux) | `cargo test -p cometa-core --test crsf_sim` |
| DUML Neo de prueba | tests de `drivers/neo.rs` | `cargo test -p cometa-core neo` |
| Failsafes del motor Neo | `drivers/neo_firefight.rs`, binario | `cometa --firefight` (5 casos PASS/FAIL) |
| Todo el workspace | dos paquetes | `cargo test --workspace --locked` |
| Formato y lints | — | `cargo fmt --check` · `cargo clippy -- -D warnings` |

Los tests de integración por driver (fase 0–2) deben cubrir: con IA activa salen los
frames del árbitro; con takeover salen los del mando; con IA caducada sale la
postura segura del driver; con cierre no se deja nada armado; `dry` veta todo.

---

## 5. Puesta en marcha paso a paso

### 5.1 Preflight (siempre, en tierra y en SEGURO)

1. Baterías del dron, mando y PC cargadas; hélices en buen estado (en banco,
   quitadas); zona permitida, despejada y VLOS.
2. Conecta el enlace (tabla 2.3), espera telemetría «EN VIVO», vídeo si hay, GPS ≥ 12
   sats estables 10 s, home fijado, batería con margen (≥ `rtl_batt_pct + 10 %`).
3. Revisa AJUSTES › Seguridad y límites de sesión: `max_alt_m = 60`, `max_dist_m = 200`,
   `max_speed_ms = 4`, `max_time_s = 180`, `rtl_batt_pct = 25`, `land_batt_pct = 15`.
   Perfil *primer-vuelo* (ganancia 0,35, batería 20 %, geocerca 30/30) para los
   primeros ensayos.
4. Configuración del enlace verificada: máscara Betaflight 15 + switch físico, o
   failsafe del receptor CRSF, o `PARAM_*` MAVLink leídos y correctos, o Neo con
   `--firefight` 5/5.
5. Compuertas del panel Autopilot (F10) *(cuando exista)*: enlace, telemetría fresca
   ≤ 250 ms, GPS/fix/home, EKF, batería, geocerca verificada, modo manual compatible
   (ALT_HOLD/LOITER/POSHOLD/STABILIZE en MAVLink; estabilizado/alt-hold en el resto),
   sin pánico, sin aterrizaje en curso, sin dual-GCS. Todas en verde → **LISTO**.
6. Quita SEGURO, centra sticks y suelta botones (espera 0,25 s), despega **a mano** y
   sube a altura segura (5–10 m) lejos de obstáculos. La IA no arma ni despega.

### 5.2 Activar y probar comportamientos

1. Pulsa **ACTIVAR** y mantén 1,2 s (o Y del mando 1,2 s). Si alguna compuerta falla,
   el botón no pasa y se muestra el motivo. Con el estado `ACTIVO`, los ejes del
   dron son los del piloto virtual; el HUD muestra `AI PILOT · modo`.
2. **Hover:** déjalo 30–60 s; la deriva esperada es < 3 m en 60 s en `demo_sim`. Si
   se va, pulsa TOMAR CONTROL y revisa calibración/compás/viento.
3. **Goto:** elige un punto a 20–50 m dentro de la geocerca y a la altura actual;
   comprueba que acelera suave, frena a ~2 m y pasa a Hover. No admitas objetivos a
   más de `max_dist_m` ni fuera de geocerca.
4. **Follow:** selecciona objetivo GNSS del piloto o detección; el dron mantiene el
   punto de escolta sin alejarse más de `v_max`; si el objetivo salta > 10 m se
   ignora, y si se pierde > 2 s → Hover + aviso. Ten a mano TOMAR CONTROL.
5. **Return:** pulsa RTH/Return; vuelve a home a `rth_alt_m` (o usa RTH nativo si
   está verificado) y aterriza o queda en Hover según el modo; siempre permitido.
6. **Land:** descenso vertical con `vz_max = 1.5 m/s`; en Neo/CRSF es throttle mínimo
   sostenido (sin aterrizaje automático nativo en CRSF/Neo).

### 5.3 Tomar control y aterrizar

- **TOMAR CONTROL:** cualquier stick del mando/teclado > 15 % durante ~150 ms, el
  botón «TOMAR CONTROL» (un toque), pánico o el switch físico del piloto (Betaflight
  MSP OVERRIDE off; interruptor de modo del RC en MAVLink) devuelve el control en el
  mismo tick, sin confirmación. El piloto aterriza a mano (L/B o el stick).
- **Pánico:** botón UI/mando → `Manual` inmediato y además inicia `Land`/RTH del
  piloto. «ATERRIZAR YA» (mantener F / Vista 1 s) sigue siendo la salida de
  emergencia existente, no probada en vuelo con Neo.
- **Cierre/fallo de la app:** cada driver entra en su postura segura; si el proceso
  muere del todo, manda el failsafe nativo (receptor/FC o GCS failsafe). Al
  reconectar, Autopilot queda en `EnTierra`/`Fallo` y exige nueva activación.

### 5.4 Checklist de banco y de vuelo

**Banco (hélices fuera, atado):**

- [ ] Copia del `diff`/`dump` de Betaflight o parámetros MAVLink guardada.
- [ ] Betaflight: `msp_override_channels_mask = 15`, `msp_override_failsafe = OFF`,
      `feature -RX_MSP`; ARM/kill/override en AUX reales; `MSP_RC` verificado.
- [ ] Prueba de matar Cometa: 2026.6+ vuelve al receptor a 300 ms; 4.5/2025.12
      mantiene último valor → anotado y switch físico probado.
- [ ] CRSF: módulo en puerto correcto, 400 000 baudios, AETR correcto, failsafe del
      receptor dispara al apagar módulo/Cometa.
- [ ] MAVLink: `PARAM_*` leídos (GCS, radio, batería, EKF, geocerca, Guided, RTL);
      ARM/DISARM rechazados con SEGURO; `COMMAND_ACK` recibido.
- [ ] Neo: enlace, vídeo, home, `--firefight` 5/5; SEGURO bloquea sticks.
- [ ] Tests: `cargo test --workspace --locked`, `cargo fmt --check`,
      `cargo clippy -- -D warnings`; `demo_sim`/SITL con `Hover/Goto/Follow/Return/Land`
      y sabotajes (pérdida de telemetría, objetivo que salta, batería baja, geocerca).

**Vuelo (zona despejada, VLOS, ≤ 120 m, sin personas):**

- [ ] Baterías cargadas, hélice y tornillos revisados, viento suave.
- [ ] Perfil de respuesta del dron seleccionado (o defaults conservadores aceptados).
- [ ] Compuertas en verde, modo manual compatible, piloto con pulgar en TOMAR CONTROL
      y mando/emisora de respaldo al lado.
- [ ] Despegue y subida manual; activar; Hover 30 s; Goto corto; Follow/Watch según
      corresponda; Return; Land. Tiempo total ≤ `max_time_s`.
- [ ] Caja negra (JSONL) activada y registrada; al aterrizar, revisar transiciones,
      sticks emitidos y avisos.

### 5.5 Solución de problemas

| Síntoma | Causa probable | Qué hacer |
|---|---|---|
| «NO DISPONIBLE» en Autopilot | Falta compuerta (GPS < 12, home, batería, geo no leída, modo incorrecto) | Lee la línea roja de la compuerta; corrige antes de activar |
| El dron no responde a la IA | Modo autónomo del FC peleando, canal mal mapeado, telemetría caducada | TOMAR CONTROL; revisa modo manual y frescura (≤ 250 ms) |
| Deriva en Hover | `hover_throttle` o `k_tilt` mal calibrados, viento, brújula | Vuelve a calibrar en banco/vuelo manual; recalibra compás |
| El dron no vuelve al receptor al cerrar Cometa | Betaflight 4.5/2025.12 congela últimos valores MSP | Usa switch físico MSP OVERRIDE; actualiza a 2026.6+ si es posible |
| Betaflight no arma | ARM en canal MSP/máscara, switch no asignado, throttle alto | Saca ARM de la máscara (AUX real), throttle abajo, revisa `MSP_STATUS` |
| CRSF sin telemetría del FC | Firmware del FC no envía CRSF telemetry o batería baja | Revisa cableado/puerto del receptor; sin actitud no hay horizonte ni modos posicionales |
| MAVLink rechaza modos/armado | `FS_*`/`FENCE_*` ausentes o sysid ajeno | Verifica `PARAM_*` con MAVProxy/QGC; descarta segunda GCS |
| Aborto por coherencia | Stick saturado, viento, hélice dañada, FC sin responder | Aterriza a mano; revisa caja negra y planta del dron |

---

## 6. Riesgos de montaje y límites legales

### 6.1 Riesgos técnicos que hay que asumir y mitigar

- **MSP como único enlace (Betaflight config 1):** prohibido para IA; si el
  companion calla, el FC no tiene receptor de respaldo. Usa config 2 con máscara 15 y
  ARM/kill en AUX reales. **El driver actual arma por AUX1** (`betaflight.rs:52,813`,
  `AUX_ARM_CHANNEL`); hay que corregirlo antes de la IA (fase 0/2).
- **Betaflight 4.5/2025.12 congela los últimos valores MSP:** si el proceso muere de
  golpe, no puede emitir postura segura. La única recuperación es el switch físico de
  MSP OVERRIDE y el failsafe del receptor; nunca dejes el dron en el aire sin ese
  switch accesible. En 2026.6+ el FC vuelve al receptor a los 300 ms, pero se valida
  en banco, no se asume.
- **CRSF sin failsafe de receptor:** si el receptor/FC no tiene failsafe configurado
  y Cometa deja de emitir, el dron puede caer o quedarse con el último comando.
  Configura y **prueba con hélices fuera** el failsafe del receptor y del FC; recuerda
  que el driver actual envía el ARM por CH5 desde Cometa y que apagar el mando de
  Cometa pone `dry` (canales seguros a 1500/1000, `crsf.rs:263-267`).
- **Neo sin aterrizaje automático:** `Land`/`ATERRIZAR` es throttle mínimo sostenido
  (hasta 15 s), no una orden del dron; el Neo puede seguir con motores si no baja o
  el enlace es malo. Ten el mando/app oficial a mano y no confíes en `ATERRIZAR YA`
  en vuelo (no probado).
- **MAVLink y canal de modo:** `MANUAL_CONTROL` no toca el canal de modo; un segundo
  GCS o un cambio de sysid debe forzar `Fallo` (cerrar el hueco de `ingest`). Sin
  firma MAVLink 2, cualquiera en la red puede inyectar mensajes; usa redes de
  confianza y considera signing. En PX4 `MANUAL_CONTROL` puede no bastar: valida en
  SITL y ten `RC_CHANNELS_OVERRIDE` como alternativa.
- **Calibración y latencia:** un canal mal mapeado o un lazo mal calibrado es el
  riesgo principal; defaults conservadores, rampas, límites por eje, monitor de
  coherencia y takeover siempre armado. No se promete evitación de obstáculos sin
  sensores.
- **Estado del software:** el piloto virtual, el árbitro y la postura segura aún no
  existen; ninguna prueba actual valida vuelo libre con IA. No vueles con IA hasta
  que la fase correspondiente esté en verde y esta guía se actualice.

### 6.2 Límites legales (EASA / AESA)

- **Categoría abierta:** vuelo **VLOS** obligatorio, altura máxima **120 m** sobre el
  terreno, no sobre aglomeraciones de personas, registro del operador y seguro según
  el peso/clase; consulta la zona en el mapa AESA antes de volar en España
  ([EASA categoría abierta](https://www.easa.europa.eu/en/domains/drones-air-mobility/operating-drone/open-category-low-risk-civil-drones),
  [FAQs EASA](https://www.easa.europa.eu/en/the-agency/faqs/drones-uas)).
- **La autonomía no exime de nada:** el piloto remoto sigue siendo responsable y debe
  poder retomar el control (takeover). Cometa no ofrece BVLOS ni vuelo sobre
  personas; el techo de sesión (60 m) y la geocerca virtual (200 m) se acotan siempre
  por debajo del límite legal y de los del FC.
- **Límites de sesión del plan:** `max_alt_m = 60`, `max_dist_m = 200`,
  `max_speed_ms = 4`, `vz_max = 1.5`, `max_time_s = 180`, `rtl_batt_pct = 25`,
  `land_batt_pct = 15`, `takeover_stick = 0.15`, `target_timeout_s = 2`,
  `link_timeout_s = 4`, `osd_stale_s = 0.25`, `reply_timeout_s = 1.5`. Si el FC
  tiene fences más estrictos, mandan los suyos; si son más permisivos, mandan los
  virtuales.

---

## 7. Fuentes

- Plan vigente: [2026-12-15-autopilot-final.md](2026-12-15-autopilot-final.md) ·
  investigación previa: [2026-12-15-autopilot.md](2026-12-15-autopilot.md) ·
  revisión hostil: [autopilot-revision-hostil.md](autopilot-revision-hostil.md)
- Drivers y límites: [docs/DRIVERS.md](../DRIVERS.md) · primer vuelo:
  [docs/primer-vuelo.md](../primer-vuelo.md) · pruebas: [docs/SITL.md](../SITL.md) ·
  banco USB: [docs/banco-usb.md](../banco-usb.md)
- Betaflight MSP companion:
  <https://betaflight.com/docs/wiki/guides/current/MSP-Companion-Computer-Control>
- ArduPilot SITL: <https://ardupilot.org/dev/docs/using-sitl-for-ardupilot-testing.html> ·
  Docker SITL: <https://discuss.ardupilot.org/t/run-simulator-sitl-using-pre-built-docker-image-with-your-gcs-macos-xquartz-tutorial/38688>
- PX4 SITL: <https://docs.px4.io/main/en/simulation/> · safety:
  <https://docs.px4.io/main/en/config/safety> · geofence:
  <https://docs.px4.io/main/en/flying/geofence>
- MAVLink `MANUAL_CONTROL`: <https://mavlink.io/en/services/manual_control.html> ·
  signing: <https://mavlink.io/en/guide/message_signing.html> · ArduPilot RC input:
  <https://ardupilot.org/dev/docs/mavlink-rcinput.html>
- EASA categoría abierta: <https://www.easa.europa.eu/en/domains/drones-air-mobility/operating-drone/open-category-low-risk-civil-drones>

