# Autopilot IA Universal — Investigación profunda (anexo al plan definitivo, 2026-12-17)

> **Anexo de investigación** sobre el [plan definitivo](2026-12-17-autopilot-plan-definitivo.md).
> No es ejecutable por sí solo: recoge la investigación a fondo pedida por José
> («sigue investigando mucho mas») con fuentes primarias, y termina (§7) con la
> **lista de diferencias** que se retroalimentan al plan.
>
> Áreas cubiertas: openpilot en profundidad (engagement, panda/opendbc, control),
> internos de control y failsafes de ArduPilot/PX4, verificación por driver
> (Betaflight/CRSF/Neo/MAVLink) contra el código real del repo, flyaways reales
> documentados, legal (registro, remote ID, follow-me) y herramientas de
> verificación en Rust.

---

## 1. openpilot en profundidad

### 1.1 Engagement y desenganches (lo que ya se adopta, con detalles nuevos)

De `selfdrive/selfdrived/selfdrived.py`, `state.py` y `events.py`:

- **Desenganche por flanco subiendo:** pisar acelerador (si `DisengageOnAccelerator`
  lo permite) o freno **en flanco de subida** desengancha; el freno también
  desengancha si hay velocidad > 0. Es exactamente nuestro takeover por flanco:
  no «mantener pulsado», sino el cambio de estado.
- **`DisengageOnAccelerator` es parámetro por coche:** openpilot deja que el
  usuario elija si el acelerador desengancha. Equivalente Cometa: el umbral de
  override (>15 %) y si el gas cuenta como override son **configurables por
  perfil**, no constantes de firmware.
- **Contador de discrepancias con tolerancia:** `selfdrived` permite **2 muestras**
  de desacuerdo entre su estado y `controlsAllowed` del panda antes de desenganchar
  (para no disparar por un mensaje que llega antes que otro); **panda** exige
  `heartbeat_engaged` y tras **3 ticks** sin él corta `controls_allowed`. Dos
  capas de «voto» con tolerancia corta. Equivalente: el árbitro de Cometa tolera
  1–2 ticks de telemetría rancia antes de declarar el enlace muerto, pero el
  flag maestro cae en el primer fallo interno (sin tolerancia).
- **`preEnabled` con condiciones explícitas:** p. ej. `preEnableStandstill`
  («suelta el freno para activar»). Equivalente Cometa: el estado `Listo` exige
  condiciones visibles (mando presente, sticks en centro, batería, enlace), y
  la UI dice **cuál falta**, no un «no disponible» genérico.
- **`softDisabling` = 3 s por defecto** (`SOFT_DISABLE_TIME`), recuperable si la
  condición se corrige; expira a `disabled`. Confirma la gracia configurable de
  nuestra taxonomía.
- **`overriding` vuelve a `enabled`** cuando cesa el override (no a `softDisabling`):
  el piloto que solo «apoyó» el stick recupera la IA sin cuenta atrás. Nuance
  nuestra: en Cometa la recuperación **siempre** exige soltar + confirmar
  (más estricto que openpilot, a propósito).
- **Tipo `PERMANENT`:** eventos que no cambian estado pero persisten como aviso
  (p. ej. «modo dashcam»). Útil para Cometa: avisos de capacidad ausente
  («posición del dron desconocida») que no bloquean la activación pero se ven.
- **Eventos con alerta visual+sonora por tipo** (`VisualAlert`, `AudibleAlert`,
  `Priority`, `creation_delay`): cada evento lleva su alerta y su prioridad de
  visualización. Equivalente: cada aborto de Cometa lleva texto + sonido + color y un
  retardo de creación (para no parpadear con señales intermitentes).

### 1.2 panda / opendbc: el modelo de seguridad ejecutable

De `opendbc/safety/safety.h`, `declarations.h`, `modes/defaults.h` y `panda/board/main.c`:

- **`controls_allowed` es la compuerta maestra:** el TX hook bloquea cualquier
  mensaje de control activo si es falso. Nuestro `IA_autorizada` es igual.
- **Whitelist TX estricta:** solo se envían mensajes en `tx_msgs`; el resto se
  bloquean por defecto (`tx_msg_safety_check`). Ya lo tenemos en MAVLink
  (`mavlink.rs`); debe aplicarse **a todos los drivers** (Neo/CRSF/Betaflight
  solo emiten lo que su `StickSemantics` autoriza).
- **RX checks con frecuencia mínima:** cada mensaje monitorizado debe llegar a
  ≥10 Hz; si un check lleva >1 s sin llegar (`lagging`), `exit_controls()`
  inmediato. Equivalente Cometa: toda señal de seguridad (telemetría, OSD,
  HEARTBEAT) tiene frecuencia esperada y su rancor corta la IA.
- **`disengage_on_press(pressed, prev, while_held)`:** desengancha en flanco de
  subida, o en cada pulsación si `while_held`. Nuestro takeover por flanco es
  literalmente este patrón.
- **Heartbeat enganche:** si `controls_allowed` pero openpilot no manda heartbeat
  engaged 3 ticks → corta. Equivalente: si el piloto de Cometa muere o se queda
  sin frames, el árbitro corta (ya en rev. 4 §5.5; openpilot confirma el patrón
  de contador corto, no instantáneo).
- **Modos de seguridad:** `SAFETY_SILENT` (nada TX/RX, relé abierto),
  `SAFETY_NOOUTPUT` (RX sí, TX no), `SAFETY_ALLOUTPUT` (debug). **Fallo
  permanente fuerza SILENT**; heartbeat perdido → SILENT + ahorro de energía +
  cuenta de sirena de 3 s. Equivalente Cometa: los estados `NoDisponible` /
  `EnTierra` / `Fallo` son esos modos; un fallo interno deja el sistema en
  «nada sale», nunca en «última orden».
- **Redundancia `safety_a`/`safety_b`:** dos copias del estado de seguridad; si
  discrepan, `safety_redundancy_fault`. Para Cometa: el estado de seguridad
  (flag maestro + baseline) se verifica contra una segunda fuente barata
  (p. ej. el propio driver vs el árbitro) y la discrepancia corta.
- **Límites por vehículo** (`MAX_STEER`, `MAX_RATE_UP/DOWN`, `MAX_ANGLE`,
  `MAX_ACCEL/MIN_ACCEL/MAX_GAS/MAX_BRAKE`, `DRIVER_TORQUE_ALLOWANCE/FACTOR`,
  `MAX_RT_DELTA/RT_INTERVAL`): los nuestros son techo AGL, velocidad, geocerca y
  tasa de cambio de eje por `StickSemantics`. **Dato cuantitativo de SAFETY.md:**
  los límites laterales de ISO 11270/15622 equivalen a **0,9 s de actuación
  máxima para 1 m de desviación lateral** — anexo bueno para fijar nuestra tasa
  máxima de cambio de eje (un dron no debe poder desviarse 1 m en <0,9 s de
  orden IA).
- **Test de configs (`TestSafetyConfigs`):** para **cada modo × cada parámetro**
  se verifica que la config es válido (rx_checks ⇒ hay rx hook; tx whitelist no
  vacía; frecuencia ≥10 Hz; checksum/counter/quality coherentes). Equivalente
  Cometa: un test que barre `driver × modo × perfil` y exige que cada combinación
  tenga su `StickSemantics` válida y sus límites; una config incompleta no
  compila a «disponible».

### 1.3 Control y tasas

- `controlsd` y `selfdrived` corren a **100 Hz**; `modeld` a 20 Hz; `radard`/
  `plannerd` 20 Hz. El lazo de control es el más rápido.
- Lateral: `LatControlAngle` / `LatControlPID` / `LatControlTorque` según
  `steerControlType` (el controlador se elige por capacidad del vehículo, no por
  código). Equivalente: el piloto elige estrategia por `StickSemantics` del
  driver, no por flag global.
- Longitudinal: LQR con compensación de retardo de actuador (`actuator delay`).
  Equivalente Cometa: latencia de enlace/stick medida y compensada (predicción
  de telemetría), ya en rev. 4 §4.

### 1.4 Mapa openpilot → Cometa

| openpilot | Cometa |
|---|---|
| `controls_allowed` (panda) | `IA_autorizada` (árbitro) |
| `disengage_on_press` flanco | Takeover por flanco >15 % |
| `softDisabling` 3 s | `Abortando` con gracia configurable |
| `overriding` → `enabled` al cesar | `Takeover` → soltar + confirmar (más estricto) |
| RX checks ≥10 Hz, lag 1 s | Frescura de telemetría/OSD/HEARTBEAT por driver |
| Heartbeat 3 ticks | Watchdog del piloto de Cometa |
| `tx_msgs` whitelist | Whitelist de comandos/frames por driver |
| safety_a/b redundante | Verificación cruzada driver ↔ árbitro |
| Límites por vehículo (ISO 0,9 s/m) | Techo AGL/velocidad/geocerca/tasa de eje por perfil |
| `TestSafetyConfigs` (modo × param) | Test driver × modo × perfil |
| `DisengageOnAccelerator` param | Umbral de override configurable por perfil |
| `PERMANENT` | Avisos de capacidad que no bloquean |
| 100 Hz control / 20 Hz perceive | Lazo del árbitro al ritmo del driver (≥20 Hz) |

---

## 2. ArduPilot / PX4: internos de control y failsafes

### 2.1 `AC_PosControl` (lo que hace el FC que nosotros imitamos o usamos)

De `AC_PosControl.cpp/.h` y la documentación de código de ArduPilot:

- **Cadena XY:** error de posición × P → velocidad deseada; PID de velocidad →
  aceleración → ángulo de inclinación → control de actitud. **Es exactamente la
  cadena de nuestro piloto virtual** en `AttitudeWithAltHold`/`DirectAttitude`.
- **Cadena Z:** posición P → subida; velocidad P → aceleración; PID de
  aceleración → gas + **feedforward de `hover_throttle`**. Detalle crítico:
  `imax` del PID de aceleración se fuerza a ser ≥ `hover_throttle` para que el
  integrador pueda sostener el hover (anti-windup con suelo conocido).
- **Jerk/snap limitados:** la trayectoria se conforma con `_shaping_jerk` y el
  jerk máximo se acota por la tasa angular máxima del FC. Nuestro piloto debe
  tener rampa de aceleración (ya en rev. 4) con tope derivado de la capacidad
  del dron.
- **Square-root controller + leash:** la ganancia de posición se escala con
  `sqrt(error)` y el error de posición se limita según velocidad/aceleración
  actuales (`p_err,max = a/(2P²) + v²/(2a)`) para acercarse sin sobrepaso.
  Equivalente Cometa: **clamp del error de posición** en el piloto (evita
  «perseguir» un objetivo inalcanzable y las oscillaciones).
- **Compensación de vibración:** si la vibración corrompe la medición de
  aceleración, el gas pasa a feedforward con ganancia manual en vez del PID
  crudo. Lección para nuestro piloto: si la telemetría del dron viene ruidosa
  (vibración), degradar a feedforward/P puro en vez de integrar ruido.
- **Reset del EKF:** al realinear el origen de posición el controlador mantiene
  continuidad (no salta); `NED_standby_reset` pone el integrador a 0 al
  reentrar para no arrastrar sesgo de gas. Equivalente Cometa: al reactivar la
  IA tras un takeover, **reset del integrador** y sin salto de setpoint.
- **Overspeed:** si la subida pedida supera el máximo, escala aceleración/jerk
  proporcionalmente. Menor, pero mismo patrón de saturación suave.
- **`PSC_OPTIONS` (PR 2026):** el scaling del EKF con flujo óptico puede causar
  deriva en viento fuerte; hay opción de desactivarlo. Lección: en viento, la
  posición «hold» del FC puede derivar por diseño del estimador — nuestro
  supervisor debe tratar la deriva en viento como condición esperada, no como
  fallo del lazo.

### 2.2 Failsafes y modos (verificar por firmware; no dar defaults por hechos)

Parámetros ArduPilot citados en documentación oficial (los **defaults y rangos
se leen por versión** en la lista completa de parámetros de Copter):
`FS_THR_VALUE` (umbral de gas del failsafe de RC), `FS_ACTION` (acción por
canal: none/continue/RTL/hold…), `BATT_FS_ACT` (acción de batería),
`FS_GCS_ENABL` + `FS_GCS_TIMEOUT` (failsafe de GCS: pierde el heartbeat MAVLink
del GCS → acción), `RC_OVERRIDE_TIME` (3 s; `RC_OVERRIDE` arrebata sticks en
cualquier modo), `FENCE_*` (geocerca y su acción), `RTL_ALT`, `FS_VIBE_ENABLE`
(failsafe de vibración). PX4: `COM_OF_LOSS_T`, `COM_OBL_RC_ACT`,
`COM_RC_OVERRIDE`, `MAN_OVERRIDE_SPD`.

**Regla del plan (sin cambio):** Cometa no cambia ningún parámetro; los **lee**
para saber qué hará el FC ante cada fallo y lo refleja en la UI y en la matriz
de abortos. La verificación por firmware (fase 6) incluye leer estos valores y
contrastarlos con lo que la UI promete.

### 2.3 Follow nativo (referencia para Follow/Watch de Cometa)

- **PX4 Follow Me:** sigue un objetivo que publica `FOLLOW_TARGET` (posición,
  opcional velocidad); requiere posición local válida; **previene armear**;
  exige cumplimiento de viento y tiempo de vuelo; por defecto 8 m detrás y 8 m
  sobre home; **sin evitación de obstáculos**; los sticks RC ajustan ángulo/
  distancia/altura (se descartan al salir); no se desactiva moviendo sticks.
  MAVSDK reenvía el objetivo a 1 Hz.
- **ArduPilot:** modo Follow (`FOLL_ENABLE`, `FOLL_SYSID`) sigue a un vehículo
  líder que publica posición (`FOLLOW_TARGET` recomendado); el Follow Me
  «clásico» (GCS-enabled) está **implementado en la GCS** (Mission Planner lee
  GPS y manda «fly to here» cada 2 s) — **la misma arquitectura que Cometa**
  (GCS-side follow sobre Guided/Loiter). La altitud usa barómetro (deriva).
- **Definición EASA de follow-me** (Reg. 2019/947): la UA sigue **constantemente
  al piloto dentro de un radio predeterminado**; en follow-me se permite VLOS
  relajado o observador. Implicación para Cometa: el modo Follow debe **limitar
  el radio** respecto al piloto y decirlo en la UI (no perseguir hasta el
  infinito).
- Lecciones comunes: sin sensores de obstáculos, seguir = riesgo de colisión;
  posición rancia del objetivo → Hold; viento → deriva. Todo ya en nuestra
  matriz; el radio predeterminado es el dato nuevo.

---

## 3. Verificación por driver contra el código del repo

### 3.1 Betaflight: la configuración manda, y hay un hallazgo

De la documentación oficial «MSP Companion Computer Control» y del código
(`betaflight.rs`, `betaflight_mock.rs`):

- **Dos configuraciones posibles:**
  1. `feature RX_MSP` (MSP como único receptor): **solo banco**. Si el companion
     deja de enviar, el FC cae en failsafe y **nadie puede recatar la aeronave**
     (no hay otros sticks). La documentación es explícita: no para vuelo.
  2. **MSP override (la de vuelo):** un receptor real da todos los canales; MSP
     sustituye **solo** los del bitmask (`msp_override_channels_mask = 15` =
     canales 1–4: roll/pitch/throttle/yaw) y **solo mientras el modo de vuelo
     MSP OVERRIDE está activo** (switch físico que sostiene el piloto).
     `msp_override_failsafe` por defecto `OFF`: perder el RC sigue activando el
     failsafe normal aunque el override esté activo.
- **ARM nunca en canal MSP:** la documentación lo exige (ARM en un canal del
  receptor excluido del mask). El firmware **no** lo impide: si se permite, el
  companion puede armar solo.
- **Diferencia por versión (crítico):** en **4.5.x y 2025.12.x** los últimos
  valores MSP se mantienen **indefinidamente** (verificado en 4.5.2: valores
  retenidos minutos después de morir el emisor; el dron sigue volando la última
  orden hasta que el piloto mueva el switch). En **2026.6+** hay check de
  frescura (`RX_MSP_RC_FRAME_FRESH_MS = 300`): los canales override vuelven al
  receptor a los 300 ms de parar MSP. El briefing es el mismo en ambos: **ante
  cualquier imprevisto, MSP OVERRIDE off primero**; no confiar en que el
  firmware devuelva el control en 4.5.x/2025.12.x.
- `USE_RX_MSP_OVERRIDE` se compila en todo build estándar; si el mask no existe
  en CLI, es un build recortado/custom.

**Hallazgo para el plan:** el driver actual de Cometa arma vía
`MSP_SET_RAW_RC` llevando el canal AUX arriba ([betaflight.rs:9-13](../../crates/core/src/drivers/betaflight.rs#L9))
— eso solo funciona en la configuración RX_MSP (banco). En la configuración de
vuelo (override, mask 15) ese AUX se ignora y el ARM debe ser físico. El driver
debe **leer la configuración MSP del FC** (mask + modo override + failsafe) y:
si ARM está en un canal MSP o la config es RX_MSP con dron montado, **no
habilitar la vía IA** y decir por qué. Esta comprobación entra en fase 0/2
(checklist por driver) y en la matriz de capacidades.

### 3.2 CRSF/ELRS: el módulo es un enlace de radio, no un dron

Del código ([crsf.rs:1-14](../../crates/core/src/drivers/crsf.rs#L1)):

- Cometa habla con un **módulo TX ELRS externo** (BETAFPV Micro TX, RadioMaster
  Ranger…); el módulo habla con el receptor del dron. Por eso **no hay vídeo ni
  RTH** por este driver, y «armar» es el canal AUX del modelo, no un comando del
  FC. La telemetría vuelve por ELRS.
- Seguridad ya implementada: sticks solo con `dry == false`; SEGURO → neutro
  salvo gas y ARM al mínimo; si el módulo deja de responder se **dejan de enviar
  tramas y ganan los failsafes del FC y del módulo** — «aquí no se inventa un
  aterrizaje que el enlace no puede ordenar».
- Cadencia 100 Hz (el módulo acepta hasta el ritmo del paquete de radio);
  `LINK_LOST` 500 ms, `LINK_GONE` 3 s.
- **Implicación para el nivel IA:** confirmado `Assist/None` posicional. La
  respuesta «¿qué pasa si Cometa desaparece?» la da el **failsafe del receptor**,
  que debe verificarse por receptor/firmware en banco (no es propiedad de
  Cometa). Sin home fiable → sin RTH por Cometa.

### 3.3 DJI Neo: protocolo cerrado, el único verificado en campo

Del código ([neo.rs:1-15](../../crates/core/src/drivers/neo.rs#L1)):

- Motor SWUDP (UDP propio de DJI) + tramas DUML, WLM 0x51 con negociación en
  frío; port de `ally_neo/loop.py` (app Python predecesora, no la versión actual de Cometa). Hilo de sesión con **tick
  3 ms**; sticks en **Modo 2 a 20 Hz con timestamp ms real**; aterrizaje seguro
  por throttle mínimo; `LINK_LOST_TIMEOUT_S = 4.0`; presencia 5 Hz, CAM
  keepalive 3 Hz, modo Manual 10 Hz, GPS 1 Hz.
- Banco de failsafes en seco (`--firefight`, `neo_firefight.rs`) para inyectar
  estados sin hardware: ya existe el andamiaje de la matriz de abortos.
- **Implicación:** es el driver con más campo pero sobre **protocolo cerrado sin
  SDK oficial**: cadencia, latencia y signos del OSD deben revalidarse en banco
  por firmware (como dice la matriz del plan). El tick de 3 ms del Neo fija el
  ritmo máximo de nuestro lazo para ese driver (≈333 Hz teórico; el piloto no
  necesita eso, pero el árbitro no puede ir más lento que el driver).

### 3.4 MAVLink: lo ya verificado, con dos matices

- `MANUAL_CONTROL` corregido (x=pitch, y=roll, z=0..1000, r=yaw,
  `target=sysid`) y whitelist que rechaza `DO_SET_MODE`, `MISSION_START` y
  `RC_CHANNELS_OVERRIDE` ([mavlink.rs](../../crates/core/src/drivers/mavlink.rs))
  — confirmado en código y tests (`outbound_whitelist_matches_ids_and_rejects_unexpected_commands`).
- Matiz 1: el autotest de ArduPilot fija la tasa de `POSITION_TARGET_LOCAL_NED`
  con `SET_MESSAGE_INTERVAL` (1 Hz) — para la vía B podemos pedir la tasa
  explícitamente en vez de suponerla.
- Matiz 2: `RC_CHANNELS_OVERRIDE` está rechazado por la whitelist actual; si la
  vía B necesitara override de canales RC (no setpoints), sería ampliar
  whitelist = decisión de fase 6. Los setpoints de vía B **no** están en la
  whitelist actual tampoco: entrar en Offboard/Guided requiere `DO_SET_MODE`,
  que hoy se rechaza. La vía B, por tanto, **no se puede activar sin ampliar la
  whitelist con autorización** — ya dicho en rev. 5/6, ahora confirmado contra
  código y tests.

---

## 4. Flyaways reales: qué enseña la matriz de fallos

Casos documentados en ArduPilot Discourse / PX4 discuss (todos con log):

| Caso | Causa raíz | Lección para Cometa |
|---|---|---|
| EKF se separa drásticamente del GPS (Plane 4.0.5, viento 15 m/s) | EKF position diverge; `EK2_GLITCH_RAD=25` superado; vibración que sigue al gas (hélice) | Monitorizar innovación/varianza EKF, no solo sats/HDOP; la vibración engaña |
| «GPS glitch» que era fallos de brújula (Copter 3.5) | Magnetómetro degrada → innovaciones suben → lane switch → EKF failsafe | El mensaje «GPS glitch» **suele ser vibración o brújula**, no GPS; mirar innovaciones MAG |
| Heading invertido 180° (PX4) | EMI de un BEC malo; glitch en acelerómetro | Interferencia electromagnética del propio equipo; cableado y BEC importan |
| Un solo valor malo de brújula engaña al EKF (Copter 3.6) | EKF cree el spike; ambos EKFs usan el mismo mag; failsafe→LAND a 12 m/s = crash | Un fallo de failsafe **a alta velocidad también mata**; la salida segura debe considerarlo |
| Clipping de acelerómetro → ascensos incontrolados repetidos (Copter 4.0) | El clipping lleva la media Z a 0; el EKF cree que cae; el FC compensa subiendo; `FS_VIBE` activado; landing detector disparó → crash | La vibración/clipping provoca **ascensos**; el detector de aterrizaje no es fiable con estado vertical corrupto |
| GPS degradado por hardware (Copter 4.2) | Condensador C5 dañado; divergencia al subir la corriente; cable junto a cables de potencia | El GPS puede fallar **bajo carga**; EMC y ruteo de cables; dos GPS pueden discrepar 5 m «sano» |
| Flyaway en Guided (Copter 3.4) | Innovaciones IVE/IPE del EKF spike; «ground mag anomaly, yaw re-aligned» | En Guided/vía B, vigilar innovaciones; el yaw re-aligned es señal temprana |
| GPS/compass glitch + vibration comp a baja velocidad (4.6.3) | Cables de potencia junto al GPS; métricas de precisión poor | Mismas métricas (GSA/EPV/EPD) del FC son la fuente de verdad |

**Reglas diagnósticas que entran en la matriz de abortos:**
1. «GPS glitch» ≠ GPS: comprobar primero clipping/vibración del IMU (picos
   >30 en lugar de <30) e innovaciones de brújula.
2. Innovación y varianza del EKF (IVE/IPE/IVD, SV) son la señal temprana; los
   sats y el HDOP pueden estar perfectos mientras el EKF yace.
3. Un fallo del FC a alta velocidad puede ser peor que el flyaway: la salida
   segura (Hold vs Land) depende de altura/velocidad, no de una regla fija.
4. La vibración activa la compensación del FC y cambia el comportamiento del
   lazo: el supervisor debe saber si el FC está en modo vibración (ArduPilot lo
   messagea) y ser más conservador.

**Campos de caja negra** (para replay/post-vuelo, al estilo de los BIN/ulog que
permiten estos diagnósticos): vibración/clipping del IMU, sats/HDOP/métricas de
precisión del GPS, innovaciones MAG + yaw resets, innovaciones y varianza del
EKF, transiciones de modo del FC, disparos de failsafe del FC, estadísticas de
enlace, batería bajo carga, y la traza del piloto/árbitro (frames emitados,
eventos, motivos). Con esto un vuelo se audita como se auditan los BIN de
ArduPilot; PX4 tiene además `process_logdata_ekf.py` para el EKF.

---

## 5. Legal a fondo (registro, remote ID, follow-me)

- **Registro (AESA, España):** obligatorio en categoría abierta para toda UA
  ≥250 g **o** con energía cinética de impacto >80 J **o** equipada con sensor
  capaz de capturar datos personales (cámara), salvo directiva de juguete.
  Trámite gratuito en la sede electrónica; el número de operador va **en el
  dron**; seguro de responsabilidad civil obligatorio; formación A1/A3 (online,
  gratuita) según subcategoría. RD 517/2024; sancionador Ley 21/2003; AESA es
  la autoridad.
- **Remote ID directo (DRI):** desde 1-ene-2024 los UAS con marcado de clase
  (C1/C2/C3) en abierta **deben llevar DRI**: carga del número de operador con
  **check de integridad (si no pasa, el UAS debe impedir el despegue)** y
  difusión periódica por protocolo abierto y documentado, recibible por móviles:
  número de operador + código de verificación, número de serie de la UA, sello
  de tiempo, posición y altura sobre la superficie/punto de despegue, trayectoria
  (sentido horario desde el norte) y velocidad respecto al suelo.
- **Opinión EASA 06/2026 (propuesta, no ley aún):** bajar el umbral de
  registro/DRI de 250 g a **100 g**; extender DRI a toda UA ≥100 g en abierta y
  a toda UA en específica <120 m; verificación de identidad del operador antes
  del registro; condiciones nacionales para zonas UAS. Vigilar: si se aprueba,
  drones pequeños como el Neo 2 (¿<250 g?) podrían entrar.
- **Condiciones de categoría abierta:** VLOS (salvo follow-me o con observador),
  ≤120 m desde el punto más próximo de la superficie (salvo sobrevuelo de
  obstáculo), no sobre personas ni aglomeraciones, sin cargas peligrosas,
  distancia segura de terceros.
- **Follow-me (definición EASA):** seguir constantemente al piloto **dentro de
  un radio predeterminado**; permite VLOS relajado u observador. → El modo
  Follow de Cometa limita radio y lo muestra.
- **Implicaciones de producto para Cometa:**
  - Cualquier dron con cámara de Cometa exige registro → la UI no debe sugerir
    «volar sin trámites»; el recordatorio de registro/seguro/zona vive en
    límites (ya existe la capa ENAIRE).
  - El DRI lo lleva el dron (clase C) o un add-on; **Cometa no lo sustituye ni
    lo emula** (no-objetivo). Lo que sí puede hacer: no volar en zonas donde el
    DRI sea obligatorio y no haya (la capa ENAIRE ya avisa de zonas).
  - Follow/Watch con cámara: privacidad (GDPR, guía AEPD) ya en el plan; el
    radio predeterminado del follow-me es además un límite de seguridad física.

---

## 6. Herramientas de verificación en Rust (recetas concretas)

- **Mutación — `cargo-mutants`:** `cargo mutants` sobre el supervisor/árbitro;
  en PRs `cargo mutants --in-diff` (solo código cambiado, rápido); corrida
  completa programada. Resultados: caught/missed/unviable/timeout en
  `mutants.out/` (subir como artefacto de CI). `#[mutants::skip]` para funciones
  ruidosas. Los patrones incluyen operadores (`==`→`!=`, `<`→`==`, `+`→`-`):
  justo nuestras compuertas de umbral. **Requiere tests deterministas** (de ahí
  el reloj inyectado, §2 del plan).
- **Propiedades/fuzz ligero — `proptest`:** propiedades como «cualquier frame
  → estado válido» con recorte (shrink) automático del contraejemplo; los
  contraejemplos se guardan en `proptest-regressions/` y **se commitean** como
  tests de regresión permanentes. Ideal para la ingesta de los 4 drivers.
- **Fuzz profundo — `cargo-fuzz` (nightly, libFuzzer):** targets por parser
  (MAVLink, DUML/Neo, CRSF, MSP); en CI un smoke de ~300 s con subida de
  artefactos si falla. Para los parsers de protocolo cerrado (DUML) es la única
  forma realista de probar robustez sin el hardware.
- **Integración:** `scripts/verify.sh` ya corre la suite; añadir mutants
  (programado) y los targets de fuzz como job aparte de CI. Empezar por los
  módulos de fase 0/2 (árbitro, supervisor, conversión por driver), no por todo.

---

## 7. Diferencias que se retroalimentan al plan (rev. 6 → rev. 7)

1. **Betaflight (hallazgo):** leer la config MSP del FC (mask, modo override,
   failsafe); si ARM está en canal MSP o la config es RX_MSP con dron montado,
   no habilitar IA y explicar por qué. Briefing de versión: 4.5.x/2025.12.x
   retiene el último MSP indefinidamente; 2026.6+ vuelve al receptor a 300 ms;
   «switch off primero» en ambos.
2. **Piloto:** clamp del error de posición (leash/square-root de AC_PosControl),
   feedforward de hover con `imax ≥ hover_throttle`, reset del integrador al
   reactivar, continuidad ante reset del EKF, degradar a feedforward si la
   telemetría viene vibrada.
3. **Árbitro:** tolerancia corta de discrepancias (1–2 ticks) antes de cortar por
   rancio; contador heartbeat (3 ticks) ya previsto; redundancia barata
   driver↔árbitro; límite cuantitativo de tasa de eje (≈0,9 s por 1 m de
   desviación, análogo ISO).
4. **Matriz de fallos:** añadir las reglas diagnósticas §4 (glitch≠GPS,
   innovaciones EKF/MAG tempranas, failsafe a alta velocidad, modo vibración del
   FC) y los campos de caja negra §4.
5. **Follow:** radio predeterminado respecto al piloto (definición EASA) como
   límite duro y visible.
6. **Legal:** registro/seguro/formación y DRI como contexto de producto (la UI
   no promete «sin trámites»); vigilar la opinión EASA 06/2026 (umbral 100 g).
7. **Verificación:** recetas concretas `cargo mutants --in-diff` /
   `proptest-regressions` / `cargo-fuzz` (§6), ancladas a la fase 0/2.
8. **Vía B:** confirmar que `DO_SET_MODE` está rechazado por la whitelist actual
   (y tests), por lo que activar Offboard/Guided exige ampliar whitelist con
   autorización de fase 6; pedir tasa de setpoints con `SET_MESSAGE_INTERVAL`
   en vez de suponerla.

---

## Fuentes

- openpilot: `selfdrive/selfdrived/{selfdrived,state,events}.py`,
  `selfdrive/controls/controlsd.py`, `docs/SAFETY.md` (ISO 11270/15622),
  blog [0.9.8](https://blog.comma.ai/098release) y [0.11](https://blog.comma.ai/011release),
  `tools/release/README.md`, `common/fuzzy.py`.
- opendbc/panda: `safety/safety.h`, `safety/declarations.h`,
  `safety/modes/defaults.h`, `safety/tests/test_defaults.py`,
  `panda/board/main.c`, [panda README](https://github.com/commaai/panda/blob/master/README.md).
- ArduPilot: `AC_PosControl.cpp/.h`, `mode_guided.cpp`,
  [code overview poscontrol](https://ardupilot.org/dev/docs/code-overview-copter-poscontrol-and-navigation.html),
  [Follow mode](https://ardupilot.org/copter/docs/follow-mode.html),
  [Follow Me GCS](https://ardupilot.org/copter/docs/ac2_followme.html),
  [GCS failsafe](https://ardupilot.org/copter/docs/gcs-failsafe.html),
  lista completa de parámetros de Copter, PR #32635 (`PSC_OPTIONS`).
- PX4: [Follow-Me](https://docs.px4.io/main/en/flight_modes_mc/follow_me),
  [MAVSDK integration tests](https://docs.px4.io/main/en/test_and_ci/integration_testing_mavsdk),
  [Pre-built SITL](https://docs.px4.io/main/en/simulation/px4_sitl_prebuilt_packages),
  `process_logdata_ekf.py`.
- Betaflight: [MSP Companion Computer Control](https://betaflight.com/docs/wiki/guides/current/MSP-Companion-Computer-Control),
  [CLI 2025.12](https://betaflight.com/docs/development/Cli),
  `src/main/rx/msp_override.c`, issue #8292, #13374.
- Flyaways: ArduPilot Discourse (temas citados en §4: 65770, 46515, 94323,
  47031, 52948, 106221, 17438, 94668, 145599), PX4 discuss 8866.
- Legal: [AESA categoría abierta](https://www.seguridadaerea.gob.es/es/ambitos/drones/operaciones-uas-drones/operaciones-con-uas-drones---categoria-abierta-subcategorias-a1-a2-y-a3),
  [registro de operador AESA](https://www.seguridadaerea.gob.es/es/ambitos/drones/registro-de-operador-de-drones-uas),
  [EASA Easy Access Rules (rev. jun-2026)](https://www.easa.europa.eu/en/document-library/easy-access-rules/online-publications/easy-access-rules-unmanned-aircraft-systems),
  [EASA Opinion 06/2026](https://www.easa.europa.eu/en/downloads/144172/en),
  [AEPD drones](https://www.aepd.es/guias/guia-drones.pdf).
- Herramientas: [cargo-mutants](https://mutants.rs/),
  [proptest](https://docs.rs/proptest/),
  [cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz/).
- Repo: [betaflight.rs](../../crates/core/src/drivers/betaflight.rs),
  [crsf.rs](../../crates/core/src/drivers/crsf.rs),
  [neo.rs](../../crates/core/src/drivers/neo.rs),
  [mavlink.rs](../../crates/core/src/drivers/mavlink.rs).