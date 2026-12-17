# Autopilot IA Universal — PLAN DEFINITIVO (rev. 8, 2026-12-17)

> **Encargo de José (17-dic-2026):** «investiga mucho mas y crea un plan perfecto»,
> «sigue investigando mucho mas, tenemos tiempo» y una auditoría del repo en
> enjambre. Este rev. 8 integra la investigación profunda del anexo
> [`autopilot-investigacion-profunda.md`](autopilot-investigacion-profunda.md)
> (openpilot/panda a fondo, internos de control ArduPilot/PX4, verificación por
> driver contra el código, flyaways reales, legal y herramientas Rust) y la
> **auditoría del plan contra el código real** (§13): corrige lo que ya estaba
> hecho (`MANUAL_CONTROL`, filtro sysid), fija el enum canónico sin
> auto-reanudación, separa lo legible por MSP de lo que exige checklist en
> Betaflight, añade la matriz de fallos, el esquema de caja negra y criterios
> verificables sin hardware.
> El rev. 6 respondía a dos huecos (metodología de verificación y recetas SITL);
> este cierra los detalles que la investigación dejó sobre la mesa (§12).
> Este documento es la **integración ejecutable** de las revisiones anteriores y
> responde a dos huecos que tenían: faltaba la **metodología de verificación**
> (cómo se demuestra que el piloto y el supervisor son seguros, no solo que
> compilan) y faltaban las **recetas concretas de SITL** (qué se ejecuta, con qué
> imágenes y con qué inyección de fallos en cada fase de vuelo real).
>
> **Qué integra, sin repetir:**
> - Contratos (`StickFrame`, `StickSemantics`), lazos de control, supervisor,
>   matriz de abortos y fases 0–6: [plan perfecto rev. 4](2026-12-15-autopilot-plan-perfecto.md).
> - Máquina de engagement de openpilot, taxonomía de eventos, `IA_autorizada`,
>   gating en dos etapas, vía MAVLink nativa (Offboard/Guided) y decisión BETA:
>   [vuelo completo rev. 5](2026-12-17-autopilot-vuelo-completo.md).
> - Failsafes nativos ArduPilot/PX4, matriz de 20 fallos y anexo matemático:
>   [investigación rev. 2](2026-12-15-autopilot.md).
> - Riesgos P0/P1 y su trazabilidad: [revisión hostil](autopilot-revision-hostil.md).
>
> **Qué prevalece.** Las decisiones de producto y seguridad las fija el
> [plan vigente](README.md): control automático de aeronaves reales **cerrado**
> hasta evidencia por equipo (SITL → HITL autorizado → VLOS). Este plan **no la
> reabre por sí solo**; convierte la ruta en construcción por fases con puertas
> de evidencia y una metodología de verificación adoptada de openpilot (§5).
> La IA de vuelo queda etiquetada **BETA** desde el primer día (§9).

---

## 0. Decisiones cerradas (no se reabren sin José)

1. **Dos vías, nunca mezcladas.** Vía A: sticks universales (vuela *cualquier*
   dron). Vía B: MAVLink nativo Offboard/Guided (solo ArduPilot/PX4, mejora
   opcional). Jamás se cambia automáticamente entre vías (README §1, rev. 4 §0).
2. **La IA nunca arma, nunca despega, nunca cambia de modo de vuelo** ni toca
   parámetros del FC sin acción explícita. El piloto prepara el dron a mano.
3. **Takeover siempre:** cualquier eje >15 % sobre baseline, «TOMAR CONTROL»,
   pánico o cambio de modo RC → passthrough en ≤100 ms; la IA no reactiva hasta
   soltar + confirmar.
4. **Un solo propietario por sesión**; toda pérdida de requisito revoca el
   permiso y descarta propuestas pendientes; prohibida la reanudación automática.
5. **Etiqueta BETA** junto a «Autopilot» desde el primer día (implementada, §9).
6. **Failsafes nativos intactos** y verificados por firmware; Cometa nunca los
   sustituye ni los desactiva.
7. **El vuelo real es una decisión de lanzamiento separada** (README fases E/F),
   por maniobra, vehículo, firmware, enlace, modo y fuente de mando.

---

## 1. Arquitectura (capas y propiedad del estado)

```
IA (intención)  →  Piloto virtual (control)  →  Supervisor (seguridad)
        →  Árbitro (única inyección en Shared)  →  Driver (Neo/CRSF/Betaflight/MAVLink)
```

- **IA** propone una `FlightIntent` acotada y caducable; jamás emite sticks.
- **Piloto** convierte la intención en `StickFrame` (ejes canónicos) usando la
  telemetría; es puro y determinista (§2).
- **Supervisor** valida y puede vetar: estados, eventos con prioridad, caja
  negra (§1.2).
- **Árbitro** en `Shared`: única entrada de ejes al driver; aplica el flag
  maestro `IA_autorizada`, la baseline de takeover y los límites por equipo;
  genera y expira frames (§1.3).
- **Driver** solo conoce `StickFrame`; su conversión por `StickSemantics` es
  pura y testeable sin hardware.

### 1.1 Estados (máquina de engagement de openpilot)

| Estado openpilot | Estado Cometa | Permite |
|---|---|---|
| `disabled` | `EnTierra` / `NoDisponible` | Nada; passthrough del mando físico. |
| `preEnabled` | `Listo` | Validando compuertas; aún no manda ejes. |
| `enabled` | `Activo` | El piloto envía `StickFrame` al árbitro. |
| `softDisabling` | `Abortando` | Aviso «toma el control» + cuenta atrás; se resuelve solo con nueva activación explícita del piloto o expira a `EnTierra`/`NoDisponible`. |
| `overriding` | `Takeover` | Passthrough inmediato; reactivación solo con nueva activación explícita (soltar + confirmar). |

### 1.2 Eventos con prioridad (el primero que dispara gana)

1. `IMMEDIATE_DISABLE` → `EnTierra`/`NoDisponible` inmediato: pánico, `dry`/SEGURO, fallo
   interno, sysid ajeno, modo inesperado, frame caducado. Sin gracia.
2. `USER_DISABLE` → `Takeover` si estaba `Activo`, o `EnTierra`/`NoDisponible` si no:
   takeover físico del piloto, botón TOMAR CONTROL.
3. `SOFT_DISABLE` → `Abortando` con gracia configurable: batería baja, geocerca,
   enlace rancio, objetivo perdido.
4. `OVERRIDE_*` → `Takeover`: desviación de eje >15 % sobre la **baseline**
   capturada al activar (flanco, con histéresis — no un pico momentáneo).
5. `NO_ENTRY` → impide pasar de `Listo` a `Activo`: mando ausente, sticks
   movidos, botones pulsados, datos rancios, batería insuficiente.

Cada aborto lleva **motivo único** que muestran UI y caja negra igual
(README: «la interrupción es la apuesta diferencial»).

### 1.3 Flag maestro y límites por equipo (panda/opendbc)

- **`IA_autorizada`**: si es falso, el árbitro reenvía al driver el passthrough
  del mando físico tal cual (nunca ejes de IA); el driver no lee sticks por su
  cuenta. Cualquier fallo lo pone a falso; recuperarlo exige
  re-activación explícita, nunca automática.
- **Override por flanco** con histéresis de soltar-para-reactivar (rev. 4 §5.3).
- **Límites de actuador por equipo** (como `MAX_STEER`/`MAX_RATE_UP` de
  opendbc): techo AGL, velocidad, radio de geocerca y tasa máxima de cambio de
  eje, aplicados **antes** de enviar, no después.

### 1.4 Gating en dos etapas (capacidad disponible + usuario activa)

- **Disponible por driver**: si el driver no tiene `StickSemantics` validada
  para el modo actual, la opción IA ni aparece.
- **Activación explícita** por sesión con confirmación sostenida 1,2 s y
  motivo visible (contrato de interacción del README §3).
- **Vuelo real** solo tras SITL + HITL autorizados para ese equipo (README
  fase E). Un resultado en un equipo no habilita otro.

---

## 2. Control: el piloto virtual (lo que hace volar)

Detalle completo de lazos y correcciones P0 en rev. 4 §3–§4; aquí queda cerrado
lo que la verificación (§5) exige:

- **Marco canónico:** `axes = [roll, pitch, throttle, yaw]` en `[-1,1]`;
  `roll+` derecha, `pitch+` adelante, `yaw+` derecha; `throttle` es eje de
  stick (`0` = centro), fracción de gas `h∈[0,1]` por `StickSemantics`.
- **Marco físico:** `FlightIntent` en **NED terrestre**; las velocidades
  medidas ya son terrestres (no se rotan por yaw); solo el error de velocidad
  horizontal se lleva a marco cuerpo para pedir inclinación.
- **Por `StickSemantics`:**
  - `AttitudeWithAltHold`: posición P → velocidad deseada; velocidad PI →
    aceleración → tilt `atan(a/g)` en cuerpo → stick roll/pitch; gas = centro +
    corrección de velocidad vertical; yaw P a `ψ_d`. El lazo vertical lo lleva
    el FC; el nuestro solo corrige deriva lenta.
  - `VelocityStick`: posición P → velocidad → stick proporcional (stick 0 =
    0 m/s, saturación a `v_max`); gas centro = retener.
  - `DirectAttitude`: como el primero + lazo vertical propio completo
    (`hover_throttle` + PI sobre vz), con validación previa de retención.
- **Anti-windup** en todo integrador (PI de velocidad y vertical); **rampas**
  de entrada para que ningún eje salte; **calibración** de `hover_throttle`
  por equipo/batería (supuesto a validar, §10).
- **Determinismo (nuevo, requisito de §5):** el piloto y el supervisor **no
  leen reloj de pared ni estado global**: el tiempo entra inyectado por
  `Shared` (mismo patrón que obligó a openpilot a hacer deterministas sus
  procesos para poder replays). Con reloj inyectado, misma entrada → misma
  salida, bit a bit.
- **Criterio de estabilidad** (rev. 4 §9.1): Monte Carlo 500 casos (latencia
  100–500 ms, ruido GNSS 1–5 m, viento 0–8 m/s, hover ±20 %, pérdida 1–2
  paquetes); sobrepaso <15 %; deriva estacionaria <3 m P95; sin divergencia.

---

## 3. Vía B: MAVLink nativo Offboard / Guided (mejora opcional)

Solo para el perfil MAVLink, solo tras verificar por firmware el modo, sus
failsafes y su override. Details operativos confirmados en fuentes primarias:

**PX4 `Offboard`:**
- Setpoints (`SET_POSITION_TARGET_LOCAL_NED` / `GLOBAL_INT` /
  `SET_ATTITUDE_TARGET`) a **≥2 Hz** como *proof-of-life*; al parar llegan
  `COM_OF_LOSS_T` y PX4 ejecuta `COM_OBL_RC_ACT` (aterrizar/hold/RTL).
- **Trampa conocida:** PX4 **rechaza entrar** en Offboard si aún no recibe un
  flujo de setpoints — el streaming empieza **antes** del cambio de modo.
- **Stick override nativo:** `COM_RC_OVERRIDE` / `MAN_OVERRIDE_SPD`: mover los
  sticks RC conmuta a modo posición — nuestro takeover, ya en el FC.
- Soporte detectable por bits de `AUTOPILOT_VERSION.capabilities`.

**ArduPilot `Guided`:**
- Mismos mensajes; con `SET_POSITION_TARGET_*` la velocidad/posición se
  **reenvía cada 1 s** y el dron **se detiene a los ~3 s** sin comando
  (timeout en `mode_guided.cpp`): proof-of-life implícito.
- `type_mask` canónico: posición `0x0DF8`, velocidad `0x0DC7`,
  aceleración `0x0C3F`, posición+velocidad `0x0DC0`; marcos
  `LOCAL_NED`, `GLOBAL_RELATIVE_ALT_INT`, `BODY_OFFSET_NED`.
- `RC_OVERRIDE_TIME` (defecto 3 s): `RC_OVERRIDE` arrebata los sticks en
  cualquier modo. El paso a Guided lo inicia un comando puntual o un switch RC;
  no se reenvía en streaming.
- Whitelist actual de Cometa (`ARM_DISARM`/`NAV_TAKEOFF`/`NAV_LAND`/
  `NAV_RETURN_TO_LAUNCH`, [mavlink.rs:1121](../../crates/core/src/drivers/mavlink.rs#L1121))
  **no** incluye `DO_SET_MODE` ni `MISSION_START`: ampliarla es decisión de la
  fase 6 con autorización.

---

## 4. Matriz por driver (nivel máximo y requisitos)

| Driver | Para activarlo | Nivel máx. |
|---|---|---|
| **MAVLink** (ArduPilot/PX4) | Corregir `MANUAL_CONTROL` (x=pitch, y=roll, z=0..1000, r=yaw, `target=sysid`), filtrar sysid en ingesta, verificar failsafes; opcional vía B con evidencia | **Full** (recomendado) |
| **Neo** | Validar en banco/atado: cadencia/latencia/signos del OSD, retención de altura con gas centrado | No verificado hasta banco |
| **CRSF/ELRS** | Arreglar auto-armado (CH5): la IA no arma; failsafe del receptor probado; sin home fiable | Assist/None posicional |
| **Betaflight** | Leer la config MSP del FC (mask, modo override, failsafe): si ARM está en canal MSP o la config es RX_MSP con dron montado, no habilitar IA y explicar por qué. Briefing de versión: 4.5.x/2025.12.x retiene el último MSP indefinidamente; 2026.6+ vuelve al receptor a 300 ms. Solo config MSP OVERRIDE (máscara 15, ARM/kill fuera, failsafe OFF) + switch físico | Assist/None hasta hardware |

Signos, conversiones e inyección: rev. 4 §3.1–3.4. La tabla de signos se fija
con test de banco por firmware; cualquier inversión se corrige en la conversión,
nunca en el lazo.

---

## 5. Verificación: metodología adoptada de openpilot (la pieza nueva)

openpilot lleva años resolviendo «cómo demuestro que un controlador que ocupa
los controles de un vehículo real no se rompe». Se adoptan cinco piezas,
adaptadas a Cometa. El principio común: **nada se da por bueno porque compila;
cada cambio se contrasta contra una referencia determinista.**

### 5.1 Replays deterministas de piloto y supervisor (process replay)

openpilot replays cada daemon (`controlsd`, `plannerd`, …) sobre logs reales y
difusa campo a campo contra una referencia known-good
(`selfdrive/test/process_replay/test_processes.py`): si un refactor cambia la
salida, el CI falla y dice **qué campo** cambió.

**En Cometa:** se graban trazas de entrada (telemetría + intención + eventos)
de vuelos de referencia en `demo_sim` y SITL; el piloto y el supervisor se
re-ejecutan con reloj inyectado y se diffla `StickFrame` campo a campo.
Cualquier cambio de comportamiento debe ser **explícito** (actualizar la
referencia con revisión), no accidental. Esta es la red que impide que un
refactor del lazo rompa el vuelo sin que nadie lo note.

### 5.2 Tests E2E de simulación con semilla (catálogo de misiones)

openpilot 0.9.8 añadió un test E2E que monta **toda la pila** dentro del
simulador MetaDrive y verifica que puede conducir una pista definida —desde los
pesos hasta los mensajes CAN—, en CI. PX4 mantiene un catálogo equivalente de
casos SITL con MAVSDK (`Offboard position control`, `Offboard takeoff and
land`, `Land on GPS lost during mission`, `Fly square … including RTL`,
`Continue on mag lost`…).

**En Cometa:** `demo_sim` vuela misiones guionizadas con semilla fija y asserta
el comportamiento esperado (Hover, Goto, Return, Land, Follow, pérdida de
señal, takeover). El catálogo de casos se calca del de PX4 MAVSDK + la matriz de
abortos de rev. 2: cada caso es un `.rs` de integración, determinista
(misma semilla → misma traza) y corre en CI sin hardware ni red.

### 5.3 Mutación de las compuertas de seguridad (mutation testing)

opendbc verifica sus safety tests con mutación: se alteran los umbrales y las
comparaciones del código de seguridad y **cada mutante debe ser cazado por un
test** (su runner propio tarda 30 s frente a los 45 min de mull; y como los
checks son comparaciones de umbral, se testea **alrededor de la frontera**, no
exhaustivamente — blog 0.11).

**En Cometa:** sobre el supervisor y el árbitro, se mutan los umbrales
(15 % de override, 4 s de enlace, `rtl_batt_pct`, `land_batt_pct`, margen de
geocerca 20 %, caducidad de frame) uno a uno y la suite debe fallar en cada
mutante. Un mutante cazado = la compuerta tiene test real. Se mantienen pocos
mutantes, todos en frontera (lección opendbc: menos y más rápido).

### 5.4 Fuzzing de ingesta por driver

openpilot prueba sus interfaces de coche con entradas aleatorias
(`common/fuzzy.py`) para que nada rompa la serialización ni el estado.

**En Cometa:** frames aleatorios/corruptos por driver (MAVLink con sysid
ajeno y mensajes truncados, CRSF con canales imposibles, DUML del Neo, MSP de
Betaflight) no deben tumbar el proceso ni corromper `Shared`; el peor caso es
«datos rancios → postura segura». Test de propiedad: `fuzz(frame) → estado
válido`.

### 5.5 Monte Carlo y presupuesto de rendimiento

Cifras de rev. 4 §9.1 (Monte Carlo 500 casos, deriva <3 m/60 s, sobrepaso
<15 %) más lo que el README ya mide: p95 de fotograma sin degradación >10 %
con la asistencia activa (README §6). openpilot además exige que cada cambio
no exceda el presupuesto de cómputo del hardware destino
(`model_replay` con `EXEC_TIMINGS`); el equivalente aquí es el presupuesto de
CPU del lazo en la Legion Go (el equipo más lento soportado).

### 5.6 Recetas SITL concretas (fase 3; primera evidencia de vuelo simulado)

**ArduPilot:**
- Simulación oficial: `Tools/autotest` (suite que ya incluye casos de Guided
  con `SET_POSITION_TARGET_LOCAL_NED`) + tutorial
  [Copter SITL/MAVProxy](https://ardupilot.org/dev/docs/copter-sitl-mavproxy-tutorial.html).
- **Inyección de fallos con parámetros `sim*`**: viento (`SIM_WIND_*`),
  pérdida de GPS (`SIM_GPS*`), batería, fallos de sensor — el propio tutorial
  los documenta (`param show sim*`). Es la forma barata de recorrer la matriz
  de 20 fallos de rev. 2 sin hardware.
- Cometa se conecta como GCS por UDP al SITL (puerto 9002 por defecto en
  ArduPilot); la vía A (sticks) funciona en cualquier modo, así que el SITL
  valida `MANUAL_CONTROL` corregido + failsafes + takeover sin necesidad de
  vía B.

**PX4:**
- Imagen precompilada `px4io/px4-sitl` (Docker, headless con `HEADLESS=1`):
  publica MAVLink en el host por UDP **14550** (GCS) y **14540** (offboard).
  Cometa entra por 14550 como GCS; no hace falta instalar toolchain.
- El catálogo de casos de [MAVSDK integration tests](https://docs.px4.io/main/en/test_and_ci/integration_testing_mavsdk)
  (`Offboard position control`, `Land on GPS lost during mission`, RTL por
  batería…) es la referencia de qué debe responder el FC; si se activa la vía B,
  esos casos se replican contra el SITL con el propio driver de Cometa.
- Ojo (README fase E): **PX4 puede desactivar failsafes en SITL**; hay que
  verificar cuáles están activos en la versión concreta antes de dar por
  buena una evidencia.

**Entregable de fase 3:** `scripts/autopilot-sitl.sh` (levanta SITL, ejecuta
los casos, guarda la traza) + `docs/SITL.md` con recetas repetibles por
firmware y versión.

### 5.7 HITL/banco y VLOS (fases 5–6; puertas del README)

Hélices fuera → atado → VLOS cronometrado, **por firmware**, con autorización
específica de José para ese equipo y maniobra. Ningún resultado en un equipo
habilita otro. El P0 del informe de campo (15-dic) se investiga en paralelo
pero **no bloquea** las fases 0–3 (todo simulación); sí bloquea cualquier
extensión a hardware real.

### 5.8 Checklist de release (adoptado de openpilot)

openpilot publica con un checklist largo (`tools/release/README.md`: actualizar
desde 2 releases atrás, conservar params/pairing, UI diff en los siete
idiomas, taps repetidos, estado con pantallas abiertas…). Cometa ya tiene
ensayo de actualización y `verify_release.py`; se añaden ahí los ítems de
autopiloto: referencia de replay intacta, mutantes cazados, catálogo E2E en
verde, matriz de abortos 100 %, y **ningún modo «disponible» sin sus tests +
banco** (puerta de oferta, rev. 4 §9.2).

---

## 6. Hoja de ruta (fases 0–6 con puertas de evidencia)

| Fase | Entregable | Puerta de evidencia antes de avanzar |
|---|---|---|
| **0. Contratos y árbitro** | `StickFrame`/`StickSemantics` y árbitro puro con generación/expiración y **reloj inyectado** (§2, §13.3); conversión pura por driver (sin reutilizar `pilot_axes` en la ruta IA); señalización de sysid ajeno/cambio de modo e ingesta `RC_CHANNELS`; `Capabilities`/frescura/batería normalizados; guarda `MAIN_PANICKED` en los 4 drivers (hoy solo Neo) y correcciones de guardas CRSF/MAVLink (§13.4); compuerta Betaflight de solo lectura reutilizando `bench` (§13.2); máquina de engagement y `IA_autorizada` (false por defecto). Sin IA en vuelo. | Tests unitarios/mocks por driver: signos, extremos e invariancia con modo/invert/gain/expo; secuencias deterministas del árbitro (frontera 299/300 ms, override 15 % ±ε, pánico/dry en el mismo tick, generación vieja); `dry`/pánico en los 4; casos basura de ingesta. Sin depender de mando físico ni hardware. |
| **1. Piloto virtual puro** | `pilot/control.rs`: lazos, anti-windup, rampas, calibración; `demo_sim` + planta independiente; `Hover`/`Goto` en simulación; **replays deterministas** (§5.1) sobre las primeras trazas. | Monte Carlo §5.5 pasa; deriva <3 m/60 s; sin divergencia; replay bit a bit reproducible. |
| **2. Supervisor, seguridad y UI** | Estados/eventos §1 con baseline y takeover ≤100 ms; postura segura por modo; watchdogs; caja negra; panel Autopilot real + **etiqueta BETA** (§9); checklist por driver. | **Mutación de compuertas** (§5.3): cada mutante cazado; matriz de abortos 100 %; takeover ≤100 ms; cero frames fuera de límites. |
| **3. Navegación, retorno y SITL** | `Goto`/`Return`/`Land`; RTH nativo si verificado; **SITL ArduPilot/PX4** con las recetas §5.6; catálogo E2E (§5.2); `docs/SITL.md`. | Goto/Return/Land en `demo_sim` **y SITL**; casos de pérdida (GPS/enlace/batería) con respuesta del FC verificada; `Land` no cancelable por IA. *Primera evidencia de vuelo simulado.* |
| **4. Seguir y Vigilar** | `Follow`/`Watch`, selección de objetivo; pruebas de salto/ruido/pérdida. | Convergencia sin sobrepaso >15 %; pérdida → Hold ≤2 s; nunca sale de geocerca/AGL; E2E con semilla. |
| **5. Buscar, visión y voz** | `Search` con FOV/solape, presupuesto de energía, `TargetTracker`, orden natural (LLM) con esquema estricto. | Cobertura en simulación; pausa con falsos positivos; tests de prompt injection y salida malformada. |
| **6. Hardware y publicación** | Validación por firmware (banco/atado/**VLOS**), calibración real, docs ES/EN, versión. | Checklist §5.8 firmada por driver/firmware; **HITL con autorización específica** antes de VLOS; no se publica ningún modo sin evidencia. |

**Puerta de vuelo real (transversal).** Ninguna fase 3+ toca un dron real sin:
(1) SITL del firmware concreto en verde; (2) HITL/banco atado con autorización
específica de José para ese equipo y maniobra; (3) VLOS con piloto en
disposición de intervenir y contacto visual. Un resultado en un equipo no
habilita otro (README fase E).

---

## 7. Invariantes de seguridad (no negociables)

Herencia de rev. 4/5 y del README; openpilot las refuerza pero no las relaja:

- **Takeover siempre** (§0.3).
- **`dry`/SEGURO y pánico** afectan a **todos** los drivers: postura segura
  real y salida atómica de `Activo`.
- **La IA no arma, no despega, no cambia de modo**, no toca parámetros del FC
  sin acción explícita, y no sustituye los failsafes nativos.
- **Failsafes nativos intactos** y verificados por firmware; si Cometa
  desaparece, el dron debe tener respuesta comprobada (enlace/perdida de
  proceso).
- **Límites legales** (§8).
- **No-objetivos:** autonomía sin piloto, despegue/armado por IA, control de
  sticks por LLM/VLA, BVLOS, obstáculos sin sensores.

---

## 8. Legal y privacidad (EASA/AESA, España)

- Categoría abierta: **VLOS**, ≤120 m **sobre el terreno** (AGL con DEM; el
  límite se refiere al punto más próximo de la superficie y admite condiciones
  específicas según AESA), no sobre personas/aglomeraciones, zona permitida y
  registro/seguro/clase según subcategoría.
- `Follow`/`Watch`/detección con cámara implican **privacidad (GDPR)**:
  finalidad explícita, retención definida, borrado; recomendaciones
  [AEPD sobre drones](https://www.aepd.es/guias/guia-drones.pdf).
- Sin BVLOS ni evitación de obstáculos sin sensores. Si se comercializa con
  autonomía fuera de categoría abierta, valorar Specific (SORA/STS).
- EASA distingue vuelo automático (piloto interviene) de autónomo; Cometa
  permanece en el primero por diseño (§0).

---

## 9. Etiqueta BETA (decisión implementada)

A semejanza del «ALPHA QUALITY» de openpilot y sus *alpha levels*:

- **Dónde:** chip pequeño (`Tone::Warn`, `FONT_SMALL`) junto al título
  «Autopilot» del panel F10 (página Misión), implementado con
  `studio::heading_tag` en [autopilot.rs](../../crates/cometa/src/autopilot.rs);
  `heading` delega con `None`, los demás llamantes intactos.
- **Qué NO dice:** la etiqueta no habilita nada. El vuelo real sigue cerrado
  (README) y manda el gating §1.4. Es señal de calidad, no de permiso.
- **Pendiente (si se pide):** repetir la marca en la pestaña «Autopilot» del
  menú lateral y en la maqueta externa `cometa-diseno/Autopilot/index.html`.

---

## 10. Riesgos y supuestos a validar con hardware (no dar por hechos)

- **Riesgos principales:** inestabilidad del lazo con latencia real; error de
  modelo por modo; fallo de batería/frescura; pérdida de pad/ARM; MSP
  congelado en Betaflight viejo; confusión de datum altitud; falsos positivos
  de IA. Cada uno tiene test/mitigación en §2–§5 y se cierra con la matriz de
  fallos de rev. 2 (20 condiciones, detección + acción + última red + test).
- **Supuestos a validar:** tasa/latencia real y signos de OSD/sticks de Neo;
  altitud relativa/home de CRSF; configuración MSP OVERRIDE y comportamiento de
  firmware de Betaflight; mapeo real de `MANUAL_CONTROL` y `RC_OPTIONS`/
  override de ArduPilot/PX4; `AxisResponse` por dron/modo; `hover_throttle` vs
  batería/carga; flag `soc`/voltaje bajo carga; dos mandos a la vez; geocerca/RTH
  nativos en vuelo real.
- **Trazabilidad P0/P1:** la tabla del README §6 asigna a cada riesgo la fase y
  la evidencia mínima; este plan no cierra ninguno por estar documentado.

---

## 11. Fuentes

**Adoptadas en esta revisión (nuevas):**
- openpilot — [process replay](https://github.com/commaai/openpilot/blob/master/openpilot/selfdrive/test/process_replay/README.md)
  (replays deterministas por daemon), [blog 0.9.8](https://blog.comma.ai/098release)
  (test E2E en MetaDrive en CI), [blog 0.11](https://blog.comma.ai/011release)
  (runner de mutación propio en 30 s; tests de umbral en frontera),
  `tools/release/README.md` (checklist de release), `common/fuzzy.py` (fuzzing).
- opendbc — [safety + mutation tests en CI](https://github.com/commaai/opendbc/blob/master/.github/workflows/tests.yml).
- PX4 — [MAVSDK integration tests](https://docs.px4.io/main/en/test_and_ci/integration_testing_mavsdk)
  (catálogo de casos SITL), [Pre-built SITL packages](https://docs.px4.io/main/en/simulation/px4_sitl_prebuilt_packages)
  (Docker `px4io/px4-sitl`, puertos 14550/14540),
  [MAVROS offboard](https://docs.px4.io/main/en/ros/mavros_offboard_cpp)
  (trampa: setpoints antes del cambio de modo).
- ArduPilot — [Tools/autotest `arducopter.py`](https://github.com/ardupilot/ardupilot/blob/master/Tools/autotest/arducopter.py)
  (casos Guided con `SET_POSITION_TARGET_*`),
  [Copter SITL/MAVProxy tutorial](https://ardupilot.org/dev/docs/copter-sitl-mavproxy-tutorial.html)
  (parámetros `sim*` para viento/GPS/fallos),
  `ArduCopter/mode_guided.cpp` (timeout de Guided),
  [Copter commands in Guided mode](https://ardupilot.org/dev/docs/copter-commands-in-guided-mode.html)
  (type masks y marcos).

**Base:**
- openpilot — SAFETY.md, `selfdrive/selfdrived/state.py`, `events.py`, panda
  (`controls_allowed`, override por flanco), opendbc (`MAX_STEER`/límites).
- MAVLink — [Offboard Control](https://mavlink.io/en/services/offboard_control.html),
  [Manual control](https://mavlink.io/en/services/manual_control.html).
- Internos — [rev. 4](2026-12-15-autopilot-plan-perfecto.md),
  [rev. 5](2026-12-17-autopilot-vuelo-completo.md),
  [rev. 2 investigación](2026-12-15-autopilot.md),
  [mapa técnico](autopilot-implementacion.md),
  [revisión hostil](autopilot-revision-hostil.md),
  [README vigente](README.md).

---

## 12. Investigación profunda (anexo rev. 7)

La investigación a fondo vive en
[`autopilot-investigacion-profunda.md`](autopilot-investigacion-profunda.md)
(fuentes primarias y desarrollo completo). Lo que cambia en este plan:

1. **Betaflight:** lectura de la config MSP del FC como compuerta de habilitación
   (ARM en canal MSP o config RX_MSP con dron montado → IA fuera), y briefing de
   versión del retención de MSP (§4 y anexo §3.1). El driver actual arma vía
   AUX por MSP, que solo es válido en banco.
2. **Piloto:** clamp del error de posición (leash/square-root de `AC_PosControl`),
   feedforward de hover con `imax ≥ hover_throttle`, reset del integrador al
   reactivar, continuidad ante reset del EKF y degradación a feedforward si la
   telemetría viene vibrada (anexo §2.1).
3. **Árbitro:** tolerancia corta (1–2 ticks) a telemetría rancia antes de cortar,
   contador heartbeat de 3 ticks, redundancia barata driver↔árbitro y límite
   cuantitativo de tasa de eje (≈0,9 s por 1 m de desviación, análogo ISO
   11270/15622 de openpilot) (anexo §1).
4. **Matriz de fallos:** reglas diagnósticas de los flyaways reales («GPS
   glitch» suele ser vibración o brújula; innovaciones EKF/MAG como señal
   temprana; failsafe a alta velocidad puede ser peor que el flyaway; modo
   vibración del FC) y campos de caja negra para auditar como un BIN de
   ArduPilot (anexo §4).
5. **Follow:** radio predeterminado respecto al piloto (definición EASA de
   follow-me) como límite duro y visible (anexo §2.3 y §5).
6. **Legal:** registro/seguro/formación y remote ID directo como contexto de
   producto (la UI no promete «sin trámites»); vigilar la opinión EASA 06/2026
   (umbral 250 g → 100 g) (anexo §5).
7. **Verificación:** recetas concretas — `cargo mutants --in-diff` en PRs para
   las compuertas, `proptest` con `proptest-regressions/` commiteado para la
   ingesta de drivers, `cargo-fuzz` (smoke en CI) para los parsers MAVLink/DUML/
   CRSF/MSP (anexo §6).
8. **Vía B:** confirmado contra código y tests que `DO_SET_MODE` está rechazado
   por la whitelist actual, así que activar Offboard/Guided exige ampliarla con
   autorización de fase 6; la tasa de setpoints se pide con `SET_MESSAGE_INTERVAL`
   en vez de suponerse (anexo §3.4).

---

## 13. Auditoría del plan contra el código (rev. 8)

Contraste de agentes (solo lectura) sobre el árbol de la 1.7.1/1.8.0. Cambia lo siguiente:

### 13.1 Lo que ya está hecho (sale de la fase 0)

- `MANUAL_CONTROL` ya envía x=pitch, y=roll, z=0..1000, r=yaw, target=peer.system (`mavlink.rs:961-988`, test `mapped_axes_and_commands_address_the_selected_vehicle`). La fase 0 no lo «arregla»: añade una conversión pura `StickFrame → MANUAL_CONTROL` que no pase por `pilot_axes`.
- El filtro de sysid ya existe en la ingesta (`Peer::from_frame`, `datagram`). Falta **señalizar** el sysid ajeno o el cambio como evento y consumir `RC_CHANNELS` para el takeover físico.
- `dry` existe en los 4 drivers. El pánico (`MAIN_PANICKED`) solo se comprueba en Neo (`neo.rs:931,2957`): falta la guarda en Betaflight, CRSF y MAVLink.
- El bench USB (`bench/proto.rs`, `bench/mod.rs`) ya lee FEATURE_CONFIG, RX_CONFIG, FAILSAFE_CONFIG, MODE_RANGES y el box 50 MSP OVERRIDE: la compuerta de Betaflight reutiliza esos decoders en lectura, sin duplicarlos.

### 13.2 Betaflight: lo legible por MSP y lo que exige checklist

- Legible por MSP: versión (`MSP_API_VERSION`/`FC_VERSION`), features (`RX_MSP` vs `RX_SERIAL`), `MODE_RANGES` (box 50) y `FAILSAFE_CONFIG`.
- No legible con los comandos MSP presentes: `msp_override_channels_mask` y `msp_override_failsafe` (solo CLI/MSP2_CLI). El plan fija **checklist guiada en banco** para la máscara (mover sticks con override on/off) en lugar de un «leer mask» no verificable.
- Regla: con `RX_MSP` activo, sin interruptor físico de override o ARM en canal MSP documentado, la IA no está disponible y se muestra el motivo. Con armado por MSP la ruta IA no se ofrece (el armado manual sigue siendo del piloto). El briefing de versión del §4/§12.1 se mantiene: 4.5.x/2025.12 retiene el último MSP; 2026.6+ vuelve al receptor a 300 ms.

### 13.3 Estados y transiciones canónicas

Un solo enum: `NoDisponible, EnTierra, Listo, Activo, Abortando, Takeover`. **Sin auto-reanudación**: `Abortando` y `Takeover` cierran la activación actual; volver a `Activo` exige una nueva activación explícita del piloto (soltar sticks + confirmar), nunca automática. Los `disabled` de §1.2 se mapean a `EnTierra` (en tierra) o `NoDisponible` (sin capacidades/compuerta cerrada), no son un estado aparte.

### 13.4 Fallos reales en los drivers (entran como P0/P1 de fase 0, con test)

- **CRSF:** con slot activo no se revalida `confirmed` (enlace caído sigue transmitiendo); `dry` se queda fijado por un fallo transitorio; mando congelado (último `latest`) puede armar; `unreachable!` en `ingest`; `arm_channel` sin clamp; deriva de cadencia 100 Hz; corriente/mAh descartados. El armado por CH5 existe en el camino manual: «la IA no arma» aplica a la ruta IA (se retira el ARM automático en fase 2).
- **Neo:** el pánico devuelve neutral antes del bloque de aterrizaje activo (cambia gas mínimo por centro); el failsafe de enlace oscila con gas > 0,25 si el enlace sigue muerto; un retry neutralizado se cuenta como enviado; `safe_controls` y cadencia de 20 Hz/gimbal. Corregir con tests de secuencia.
- **MAVLink:** heartbeat del puente ignorado si el vehículo fijó el peer; failsafes de batería/geocerca no aplicados en vuelo; `Disarm` bloqueado en SEGURO; comandos descartados sin respuesta; guardia de puente solo en Takeoff.
- **Betaflight:** compuerta de config en preflight; versión 4.5.x/2025.12 retiene el último MSP (briefing obligatorio en UI/checklist).

### 13.5 Criterios verificables sin hardware

- La fase 0 no depende de mando físico: tests unitarios y mocks por driver, signos y extremos, invariancia de `StickFrame` frente a modo/invert/gain/expo, y secuencias del árbitro con `now_ms` inyectado (caducidad en 299/300 ms, override 15 % ±ε, pánico/dry en el mismo tick, generación vieja rechazada). La compuerta Betaflight se prueba con fixtures MSP en código; el checklist físico de la máscara en banco (mover sticks con override on/off) pertenece a la validación de producto/fase 6, no bloquea la puerta de código de la fase 0.
- «Takeover ≤100 ms» se formula como **≤1 tick del driver (≤50 ms a 20 Hz) + procesado y entrega al driver ≤50 ms**, medido con el reloj inyectado; la latencia radio-aire del dron queda fuera del presupuesto y se mide en fase 6.
- Planta: `demo_sim` es planta Neo/Whoop 4.5.3 con viento fijo WSW 3 m/s; la fase 1 declara el adaptador `StickFrame → SimInput` y no la presenta como planta genérica.

### 13.6 Matriz de fallos (esquema; detalle por driver en el anexo)

Columnas obligatorias: condición, driver/fuente, umbral/histéresis, detección, acción del árbitro, acción del driver, última red (FC/RC), test. Filas nuevas del anexo §4 (glitch ≠ GPS, innovaciones EKF/MAG, failsafe a alta velocidad, modo vibración) y del repo: pérdida de peer MAVLink, `dry` en caliente, pánico, caída de hilo, proceso muerto con Betaflight 4.5 reteniendo MSP, módulo CRSF mudo, retry neutralizado, pánico durante aterrizaje activo.

### 13.7 Caja negra (JSONL versionado)

Esquema JSONL con `v`, reloj monótono y UTC, tipo de evento o frame; campos: vibración/clipping, GPS/precisión, innovaciones EKF/MAG y yaw resets, transiciones de modo, failsafe, enlace/batería, frames y eventos del árbitro con motivo; escritura en hilo aparte con canal acotado y descarte contado; ruta/rotación/retención; redacción de secretos; replay determinista desde el JSONL. Sin este esquema la verificación de la fase 2 no es repetible.

### 13.8 Dependencias y alcance realista de 1.8.0

- `cargo-mutants`, `proptest` y `cargo-fuzz` no están hoy en `Cargo.toml`/CI: añadirlos exige aprobación y coste de CI. Mientras tanto, casos dirigidos y mutantes manuales sobre las compuertas del árbitro.
- Alcance P0 realista de 1.8.0 sin tocar hardware: fase 0 completa (contratos y árbitro puros, conversiones, guardas y correcciones de driver con tests, compuerta Betaflight de lectura + checklist) y primer tramo de fase 1 en simulación. SITL, firmas reales y HITL/VLOS quedan fuera de 1.8.0.
- UI: la maqueta F10 no cambia salvo el chip BETA ya implementado y el motivo visible de «no disponible».

---

## 14. Vía paralela: panel web

No es una fase de vuelo y no relaja la §7. La ampliación del panel está en el
[plan del panel](2026-12-17-panel-web-galeria.md) y la forma sale de
`cometa-final.figcraft` (en `docs/mockups/` del workspace, fuera de este repo;
página 20 y kit de las páginas 14 y 15): Historial y Vuelo ya dibujados, dos pestañas en el
teléfono, y la galería como tercera fila del lateral, no como un mando. El
navegador sigue sin volar, sin grabar y sin escribir la carpeta de vuelos.

---

**Estado:** plan definitivo (rev. 8) para aprobación de José, con investigación
profunda integrada y auditoría contra el código real. No hay código de vuelo
autónomo implementado todavía (solo la etiqueta BETA, ya en la UI y verificada
con tests). La siguiente acción de vuelo, si se aprueba, es la **Fase 0**
(contratos + árbitro con reloj inyectado y máquina de engagement, incluida la
compuerta de config MSP de Betaflight), sin IA en vuelo ni comandos nuevos al
FC. El vuelo real permanece cerrado hasta las puertas de evidencia de la §6. La
galería del panel se construyó en paralelo para la 1.8.0: no espera a la Fase 0
y no la sustituye.