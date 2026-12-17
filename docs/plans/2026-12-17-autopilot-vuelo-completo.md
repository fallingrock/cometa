# Autopilot IA Universal — VUELO COMPLETO (rev. 5, 2026-12-17)

> **Sustituido como documento ejecutable por el
> [plan definitivo (rev. 8)](2026-12-17-autopilot-plan-definitivo.md)**, que
> integra este rev. 5 más la metodología de verificación, las recetas SITL y la
> investigación profunda del anexo.
> Se conserva como registro de la delta de openpilot y la decisión BETA.

> **Encargo de José (17-dic-2026):** «todo… crea un plan para que puedan volar al
> completo y en el diseño poner una etiqueta de beta en el autopilot al lado en
> pequeño». Este documento es la hoja de ruta técnica completa para que **cualquier**
> dron que Cometa vuela a mano pueda volar con el piloto IA, e integra la
> investigación de referencia pedida (openpilot, panda, PX4 Offboard, ArduPilot
> Guided).
>
> **Qué prevalece.** Las decisiones de producto y de seguridad las fija el
> [plan vigente](README.md), que mantiene el control automático de aeronaves reales
> **cerrado** hasta evidencia por equipo. Este documento **no la reabre por sí
> solo**: es la ruta técnica para llegar a «vuelo completo», y cada tramo de vuelo
> real sigue exigiendo la autorización por maniobra/vehicle/firmware del README
> (SITL primero, HITL con autorización específica, después VLOS). Lo que sí cambia
> aquí es que la ruta pasa de «investigar» a «construir por fases», y que la IA de
> vuelo queda etiquetada **BETA** en la interfaz desde el primer día.
>
> **Base técnica.** Contratos, árbitro, supervisor, matrices de aborto y fases 0–6:
> [plan perfecto rev. 4](2026-12-15-autopilot-plan-perfecto.md). Este rev. 5 añade
> el modelo de engagement y el gating por capacidades de openpilot, la vía nativa
> MAVLink (Offboard/Guided) y la decisión de la etiqueta BETA. No repite los
> contratos del rev. 4: los referencia.

---

## 0. Qué cambia en esta revisión (la delta)

Investigación de referencia pedida por José, contrastada con fuentes primarias:

| Fuente | Qué aporta | Dónde se usa aquí |
|---|---|---|
| [openpilot](https://github.com/commaai/openpilot) (`selfdrived/state.py`, `events.py`, `SAFETY.md`) | Máquina de engagement + taxonomía de eventos + `controls_allowed` | §2 → arbitro/supervisor |
| [panda](https://github.com/commaai/panda) + [opendbc](https://github.com/commaai/opendbc) | Capa de seguridad aparte, límites de actuador por vehículo, detección de override por flanco | §2 → supervisor determinista |
| [PX4 Offboard](https://docs.px4.io/main/en/flight_modes/offboard) + [MAVLink Offboard interface](https://mavlink.io/en/services/offboard_control.html) | Modo nativo closed-loop con *proof-of-life* 2 Hz, timeout y *stick override* | §3 → vía MAVLink |
| [ArduPilot Guided](https://ardupilot.org/dev/docs/copter-commands-in-guided-mode.html) | Setpoints `SET_POSITION_TARGET_*`, reposición cada 1 s, `RC_OVERRIDE_TIME` | §3 → vía MAVLink |
| openpilot *alpha levels* / Experimental mode | Gating en dos etapas (capacidad disponible + usuario activa) y etiqueta de calidad | §2.4 y §7 → capacidades + BETA |

Tres decisiones nuevas respecto al rev. 4:

1. **El arbitro adopta la máquina de engagement de openpilot** (estados + eventos con
   prioridad) en vez de una lista de compuertas suelta. Misma lógica, nombres
   propios (§2).
2. **Se documenta la vía nativa MAVLink** (Offboard/Guided) como mejora opcional
   solo-MAVLink, con su *proof-of-life* y su *stick override* nativo (§3). La vía
   universal sigue siendo los sticks (§1).
3. **La etiqueta BETA** se implementa en la interfaz junto al título «Autopilot»
   (§7), a semejanza del «ALPHA QUALITY» de openpilot: la IA de vuelo es
   experimental y debe decirlo.

---

## 1. Las dos vías de control (se mantienen las dos, no se mezclan)

**Vía A · sticks universales (la que vuela *cualquier* dron).** La IA ocupa el lugar
de los 4 ejes de vuelo (`StickFrame` canónico, rev. 4 §3.1) a través de un arbitro
único en `Shared`. Si un dron se puede pilotar a mano desde Cometa, la IA lo pilotea
por el mismo canal. No depende de modos autónomos del FC. Es la única vía común a
Neo, CRSF/ELRS, Betaflight y MAVLink.

**Vía B · MAVLink nativo (solo ArduPilot/PX4, closed-loop).** El FC ofrece un modo
autónomo real (PX4 `Offboard`, ArduPilot `Guided`) al que se envían setpoints de
posición/velocidad/actitud. Da lazo cerrado dentro del FC (más robusto ante latencia
de Cometa) pero **excluye** a Neo, CRSF y Betaflight, y exige verificar el modo y sus
failsafes por firmware. Se trata como **mejora opcional** del perfil MAVLink, nunca
como sustituto de la vía A, y **jamás se cambia automáticamente entre ambas vías**
(mismo principio que el rev. 4 §0 y el README §1).

Regla de oro de ambas vías: **la IA nunca arma, nunca despega y nunca cambia de
modo.** El piloto prepara el dron a mano; la IA entra en vuelo con el pánico bajo el
pulgar y el mando físico presente.

---

## 2. openpilot: modelo de engagement y gating (lo que se adopta)

openpilot resuelve exactamente nuestro problema —ocupar los controles de un vehículo
real con un modelo de seguridad y una intervención humana siempre disponible— por
eso es la referencia pedida. Se adoptan cuatro piezas.

### 2.1 Máquina de engagement (estados)

openpilot (`selfdrive/selfdrived/state.py`) no usa «activo/no activo»: usa estados
discretos con transiciones explícitas. Los mapeamos al supervisor de Cometa (el
rev. 4 §5.1 ya tenía `NoDisponible → EnTierra → Listo → Activo → Pausa/Abortando →
Fallo → EnTierra`; se refinan con los estados de openpilot):

| Estado openpilot | Equivalente Cometa | Qué permite |
|---|---|---|
| `disabled` | `EnTierra` / `NoDisponible` | Nada de actuadores. Ejes del piloto en passthrough. |
| `preEnabled` | `Listo` (pre-activación) | Validando compuertas; aún no manda ejes. |
| `enabled` | `Activo` | La IA envía `StickFrame`. |
| `softDisabling` | `Abortando` (gracia) | Aviso «toma el control»; cuenta atrás; si se corrige, vuelve a `enabled`; si expira, `disabled`. |
| `overriding` | `Takeover` | El piloto mueve un eje >15 % o pulsa TOMAR CONTROL: passthrough inmediato; la IA no reactiva hasta soltar + confirmar. |

### 2.2 Taxonomía de eventos (prioridad de aborto)

openpilot clasica los motivos en `ET.*` con prioridad estricta
(`events.py`). La adoptamos como orden de evaluación del supervisor —el primero que
dispara gana—:

1. `IMMEDIATE_DISABLE` → `disabled` inmediato (pánico, `dry`/SEGURO, fallo interno,
   sysid ajeno, modo inesperado). Sin gracia.
2. `USER_DISABLE` → `disabled` (takeover físico del piloto, botón TOMAR CONTROL).
3. `SOFT_DISABLE` → `Abortando` con gracia configurable (batería baja, geocerca,
   enlace rancio, objetivo perdido): aviso + cuenta atrás; se puede resolver o
   expira a `disabled`.
4. `OVERRIDE_*` → `Takeover` (desviación de eje >15 % sobre baseline).
5. `NO_ENTRY` → impide pasar de `Listo` a `Activo` (mando ausente, sticks movidos,
   botones pulsados, datos rancios, batería insuficiente).

Esto sustituye la lista plana de compuertas del rev. 4 §5.1 por una evaluación
ordenada con prioridad, y da a cada aborto un **motivo único** que la UI y la caja
negra muestran igual (README: «la interrupción es la apuesta diferencial»).

### 2.3 `controls_allowed` y detección de override (panda/opendbc)

panda/opendbc mantienen un flag maestro `controls_allowed` que **corta toda salida
de actuador** ante cualquier violación, y detectan el override del conductor por
**flanco de subida** (por ejemplo, pisar el freno desengancha y no se recupera
suelto). Lo traducimos:

- **Flag maestro `IA_autorizada`** en el arbitro: si es falso, el driver emite
  passthrough del mando físico (nunca ejes de IA). Cualquier fallo lo pone a falso;
  recuperarlo exige re-activación explícita (nunca automática, misma regla que el
  README §4.5).
- **Override por flanco:** la desviación >15 % se evalúa sobre la **baseline**
  capturada al activar, con histéresis de soltar-para-reactivar (rev. 4 §5.3). Un
  pico momentáneo no roba el control; soltar no devuelve la IA sin confirmar.
- **Límites de actuador por equipo** (como `MAX_STEER`/`MAX_RATE_UP` de opendbc):
  techo AGL, velocidad, radio de geocerca y tasa máxima de cambio de eje por
  `StickSemantics`/perfil, aplicados **antes** de enviar, no después.

### 2.4 Gating en dos etapas (capacidad disponible + usuario activa)

openpilot no ofrece una función al azar: separa **`…Available`** (la capacidad existe
en ese vehículo, detectada por fingerprinting) de **`…Enabled`** (el usuario la
activa con un toggle y un diálogo de confirmación), y **oculta el toggle en builds
release** si no está validada. Lo adoptamos como modelo de capabilities:

- **` sticks_tx` disponible por driver** (capacidad detectada/verificada): si el
  driver no tiene `StickSemantics` validada para el modo actual, la opción IA ni
  aparece (como `alphaLongitudinalAvailable` falso).
- **Activación explícita del usuario** por sesión, con confirmación sostenida 1,2 s
  (rev. 4 §5.3) y motivo visible.
- **Nada de vuelo real sin evidencia por firmware** (README fase E): la capacidad
  «vuelo real» solo se habilita tras SITL + HITL autorizados para ese equipo.

Esto es lo que convierte «etiqueta BETA» (§7) en algo honesto: la UI distingue
«ensayo/simulación», «capacidad verificada en banco» y «vuelo real autorizado», y
solo lo último se comporta como piloto pleno.

---

## 3. Vía nativa MAVLink: Offboard / Guided (mejora opcional solo-MAVLink)

Para el perfil MAVLink (ArduPilot/PX4) existe closed-loop dentro del FC. Se documenta
como mejora de la vía A, no como vía universal.

**PX4 `Offboard`** ([docs](https://docs.px4.io/main/en/flight_modes/offboard)):
- El controlador externo debe enviar setpoints (`SET_POSITION_TARGET_LOCAL_NED` /
  `GLOBAL_INT` / `SET_ATTITUDE_TARGET`) a **≥2 Hz** como *proof-of-life*; si dejan de
  llegar, tras `COM_OF_LOSS_T` PX4 sale de Offboard y ejecuta la acción de failsafe
  (`COM_OBL_RC_ACT`: aterrizar/hold/RTL).
- **Stick override nativo:** `COM_RC_OVERRIDE` / `MAN_OVERRIDE_SPD` conmutan a modo
  posición al mover los sticks RC — exactamente nuestro takeover, ya en el FC.
- Detección de soporte por bits de `AUTOPILOT_VERSION.capabilities`
  (`MAV_PROTOCOL_CAPABILITY_SET_POSITION_TARGET_*`).

**ArduPilot `Guided`** ([docs](https://ardupilot.org/dev/docs/copter-commands-in-guided-mode.html)):
- Mismos mensajes de setpoint; velocidad/aceleración se **reenvían cada 1 s** y el
  dron **para a los 3 s** sin comando (proof-of-life implícito).
- `RC_OVERRIDE_TIME` (por defecto 3 s): `RC_OVERRIDE` arrebata los sticks en cualquier
  modo. Buenas prácticas del foro ArduPilot: el cambio a Guided lo-inita el piloto
  (switch RC o un comando GCS puntual), no se streamed; y si el modo cambia
  inesperadamente, el programa debe entrar en estado seguro.

**Uso en Cometa:** solo tras verificar por firmware el modo, sus failsafes y el
override (§3 de rev. 2 ya listaba `FS_GCS`/`FS_THR`/`BATT_FS`/`FS_EKF`/`FENCE`/
`RTL_ALT`/`RC_OPTIONS`). Mientras no haya esa evidencia, el perfil MAVLink vuele por
la vía A (sticks) con la whitelist actual (`ARM_DISARM`/`NAV_TAKEOFF`/`NAV_LAND`/
`NAV_RETURN_TO_LAUNCH`), que **no** incluye `DO_SET_MODE` ni `MISSION_START`
([mavlink.rs:1121](../../crates/core/src/drivers/mavlink.rs#L1121)). Ampliar la
whitelist es decisión de la fase E con autorización.

---

## 4. Requisitos y nivel máximo por driver (se mantiene el del rev. 4)

| Driver | Para activarlo | Nivel máx. |
|---|---|---|
| **MAVLink** (ArduPilot/PX4) | Corregir `MANUAL_CONTROL` (x=pitch, y=roll, z=thrust 0..1000, r=yaw, `target=sysid`), filtrar sysid en ingesta, leer/verificar failsafes; opcional vía B (Offboard/Guided) con evidencia | **Full** (recomendado) |
| **Neo** | Validar en banco/atado: cadencia/latencia/signos del OSD, si el gas centrado retiene altura | No verificado hasta banco |
| **CRSF/ELRS** | Arreglar el auto-armado (CH5): la IA no arma; failsafe del receptor probado; sin home fiable | Assist/None posicional |
| **Betaflight** | Solo config 2 MSP OVERRIDE (máscara 15, ARM/kill fuera, failsafe OFF) + switch físico | Assist/None hasta hardware |

Detalle de inyección, signos y conversiones: rev. 4 §3.1–3.2. La tabla de signos se
fija con test de banco por firmware; cualquier inversión se corrige en la conversión,
nunca en el lazo.

---

## 5. Hoja de ruta «vuelo completo» (fases 0–6 del rev. 4, con puertas de evidencia)

Secuencia de construcción. Cada fase termina con demostración reproducible; el vuelo
real solo aparece en las fases 3+ y **detrás de las puertas de evidencia del README**
(SITL → HITL autorizado → VLOS, autorización por equipo).

| Fase | Entregable (rev. 4) | Puerta de evidencia antes de avanzar |
|---|---|---|
| **0. Contratos y árbitro** | `StickFrame` + conversión por driver; `PilotInputs`/árbitro en `Shared`; corrección `MANUAL_CONTROL` + filtro sysid; `Capabilities`/frescura/batería normalizados; guardas `dry`/pánico en los 4 drivers; **aquí entra la máquina de engagement §2 y el flag `IA_autorizada`**. Sin IA en vuelo. | Tests por driver en verde; salida IA idéntica con modo/invert/gain/expo; `dry` bloquea todo. |
| **1. Piloto virtual puro** | `pilot/control.rs` con lazos, anti-windup, rampas; `demo_sim` + planta; `Hover`/`Goto` en simulación. | Monte Carlo; deriva <3 m/60 s; sin divergencia. |
| **2. Supervisor, seguridad y UI** | Estados/eventos §2 con baseline y takeover ≤100 ms; postura segura por modo; watchdogs; caja negra; panel Autopilot real + **etiqueta BETA §7**; checklist por driver. | Matriz de abortos 100 %; takeover ≤100 ms; cero frames fuera de límites; checklist verificada en banco. |
| **3. Navegación y retorno** | `Goto`/`Return`/`Land`; RTH nativo si verificado; **SITL** ArduPilot/PX4; `docs/SITL.md`. | Goto/Return/Land en `demo_sim` **y SITL**; `Land` no cancelable por IA. *Primera evidencia de vuelo real simulado.* |
| **4. Seguir y Vigilar** | `Follow`/`Watch`, selección de objetivo; pruebas de salto/ruido/pérdida. | Convergencia sin sobrepaso >15 %; pérdida → Hold ≤2 s; nunca sale de geocerca/AGL. |
| **5. Buscar, visión y voz** | `Search` con FOV/solape, presupuesto de energía, `TargetTracker`, orden natural (LLM) con esquema estricto. | Cobertura en simulación; pausa con falsos positivos; tests de prompt injection. |
| **6. Hardware, pulido y publicación** | Validación por firmware (banco/atado/**VLOS**), calibración real, docs ES/EN, versión. | Checklist §9.1 firmada por driver/firmware; **HITL con autorización específica** antes de VLOS; no se publica ningún modo sin evidencia. |

**Puerta de vuelo real (transversal).** Ninguna fase 3+ toca un dron real sin:
(1) SITL del firmware concreto en verde; (2) HITL/banco atado con autorización
específica de José para ese equipo y maniobra; (3) VLOS con piloto en disposición de
intervenir y contacto visual (criterio de producto del README §6). Un resultado en un
equipo no habilita otro (README fase E).

---

## 6. Invariantes de seguridad (no negociables, se mantienen)

Herencia del rev. 4 y del README; openpilot las refuerza pero no las relaja:

- **Takeover siempre:** cualquier eje >15 % sobre baseline, «TOMAR CONTROL», pánico o
  cambio de modo RC → passthrough en el mismo tick (≤100 ms). La IA no reactiva hasta
  soltar + confirmar.
- **`dry`/SEGURO y pánico** afectan a **todos** los drivers: postura segura real y
  salida atómica de `Activo`.
- **La IA no arma, no despega, no cambia de modo**, no toca parámetros del FC sin
  acción explícita, y no sustituye los failsafes nativos.
- **Failsafes nativos intactos** y verificados por firmware; si Cometa desaparece, el
  dron debe tener respuesta comprobada (enlace/perdida de proceso).
- **Límites legales (EASA/AESA, España):** VLOS, ≤120 m sobre el terreno (AGL con
  DEM), no sobre personas/aglomeraciones, zona permitida, registro/seguro/clase según
  subcategoría; privacidad (GDPR) en Follow/Watch/detección; sin BVLOS ni evitación de
  obstáculos sin sensores.
- **No-objetivos:** autonomía sin piloto, despegue/armado por IA, control de sticks
  por LLM/VLA, BVLOS, obstáculos sin sensores.

---

## 7. Etiqueta BETA en la interfaz (decisión implementada)

A semejanza del «THIS IS ALPHA QUALITY SOFTWARE» de openpilot y de sus *alpha
levels*, el autopiloto de Cometa se marca **BETA** para que la interface no sugiera
que el vuelo autónomo es un producto terminado ni confirmed:

- **Dónde:** junto al título «Autopilot» del panel F10 (página Misión), como chip
  pequeño (`Tone::Warn`), al lado del título y antes del chip de estado «Simulación
  local».
- **Cómo:** `studio::heading_tag` (variante de `studio::heading` con tag opcional;
  `heading` delega en ella con `None`, así los demás llamantes no cambian). En
  [autopilot.rs](../../crates/cometa/src/autopilot.rs) se pasa el tag solo en
  `Page::Mission`.
- **Qué NO dice:** la etiqueta BETA no habilita nada. El vuelo real sigue cerrado
  (README) y la activación por equipo/ratio de capacidades (§2.4) manda. Es señal de
  calidad, no de permiso.
- **Pendiente (si se pide):** repetir la marca en la pestaña «Autopilot» del menú
  lateral y en la maqueta externa `cometa-diseno/Autopilot/index.html`. No se ha
  tocado la pestaña del sidebar porque `nav_button` compacta icon+etiqueta+fkey y
  añadir un chip la recargaría; se haría como cambio aparte si José lo quiere.

---

## 8. Fuentes

- openpilot — [SAFETY.md](https://github.com/commaai/openpilot/blob/master/docs/SAFETY.md),
  `selfdrive/selfdrived/state.py`, `selfdrive/selfdrived/events.py`,
  `selfdrive/controls/controlsd.py`, README («ALPHA QUALITY»).
- panda — [README](https://github.com/commaai/panda/blob/master/README.md) (modelo de
  seguridad, `safety_mode`); opendbc (`controls_allowed`, detección de override).
- PX4 — [Offboard mode](https://docs.px4.io/main/en/flight_modes/offboard),
  [Offboard control](https://docs.px4.io/main/en/ros/offboard_control),
  `COM_OF_LOSS_T`/`COM_OBL_RC_ACT`/`COM_RC_OVERRIDE`.
- MAVLink — [Offboard Control interface](https://mavlink.io/en/services/offboard_control.html),
  [Manual control](https://mavlink.io/en/services/manual_control.html),
  [Mission](https://mavlink.io/en/services/mission.html).
- ArduPilot — [Copter commands in Guided mode](https://ardupilot.org/dev/docs/copter-commands-in-guided-mode.html),
  `RC_OVERRIDE_TIME`.
- Internos: [rev. 4](2026-12-15-autopilot-plan-perfecto.md), [rev. 2 investigación](2026-12-15-autopilot.md),
  [mapa técnico](autopilot-implementacion.md), [revisión hostil](autopilot-revision-hostil.md),
  [README vigente](README.md).

---

**Estado:** ruta completa de vuelo aprobable por José. La etiqueta BETA ya está
implementada en la UI (compila). El código de vuelo autónomo sigue sin existir; la
siguiente acción, si se aprueba, es la **Fase 0** (contratos + arbitro con la máquina
de engagement §2), sin IA en vuelo ni comandos nuevos al FC. El vuelo real permanece
cerrado hasta las puertas de evidencia de la §5.