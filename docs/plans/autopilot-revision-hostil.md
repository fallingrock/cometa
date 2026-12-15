# Revisión hostil del plan «Autopilot IA Universal» (rev. 3)

> **Registro de riesgos.** El [plan vigente de Cometa Autopilot](README.md) relaciona cada P0 y P1 con la evidencia necesaria para cerrarlo.

> Revisión independiente, solo lectura, sobre `cometa-rs` a 2026-12-15.
> Objeto: `docs/plans/2026-12-15-autopilot-final.md` y la investigación previa
> `docs/plans/2026-12-15-autopilot.md`.
> Criterio: seguridad de vuelo primero; nada se da por bueno si el código o la
> documentación oficial lo contradicen. Cada hallazgo lleva severidad, evidencia
> (archivo:línea o cita) y corrección concreta para el plan.

## Veredicto ejecutivo

La arquitectura (intención → piloto virtual → supervisor → árbitro) es razonable,
pero **el plan no es ejecutable de forma segura tal como está**. Los bloqueos
principales son contratos entre capas sin definir (marco de ejes y punto de
inyección, permisos de armado, modo de vuelo), contradicciones con el código actual
(`MANUAL_CONTROL` con ejes mal mapeados, armado por CRSF/Betaflight, frescura y
batería inconsistentes) y supuestos de control que no se cumplen en todos los
drivers (hover throttle fijo, altitud, SOC, latencia). Cualquiera de ellos puede
producir un flyaway o un desarme en vuelo.

**No autorizar vuelo real con IA hasta cerrar todos los P0.**

---

## P0 — Bloqueantes de seguridad

### P0-1. Marco de ejes, throttle y punto de inyección: contradictorio

- **Plan:** `StickFrame.axes` son «ejes normalizados [-1,1] en marco del piloto»
  (final.md:104-111) y a la vez el piloto virtual produce `roll, pitch, throttle,
  yaw` canónicos «los mismos ejes que escribe el mando» (final.md:34-36, 211-214);
  dice que el árbitro sustituye la lectura de ejes de cada driver (final.md:42-48,
  139-142) y que el mapeo de modo/inversiones/gain/expo «no se toca» (final.md:211-214).
- **Código:** cada driver aplica una cadena distinta después de leer el mando:
  - Neo: `compute_controls` lee `lx,ly,rx,ry` (neo.rs:2616-2631) y luego
    `pilot_channels` aplica zona muerta, modo 1/2/3/4, inversiones, expo y ganancia
    antes de `mode2_to_channels` (flight.rs:102-117, 139-180).
  - CRSF: `build_channels` lee el pad (crsf.rs:225-236) y aplica modo, inversiones,
    deadzone, ganancia y expo en crsf.rs:237-258.
  - Betaflight: lee pad/teclado y `stick_channels` aplica deadzone, ganancia
    (solo actitud), inversiones y no aplica expo ni modo (betaflight.rs:688-715,
    768-815).
  - MAVLink: lee pad/teclado y mapea a `MANUAL_CONTROL` (mavlink.rs:646-670).
- Si la IA se inyecta antes de ese procesado, un mando con modo 1, inversiones o
  ganancia 0.6 escala/invierte los ejes de la IA; si se inyecta después, hay que
  saltar explícitamente los gates de mando (neutral, `ready_to_arm`) pero no los de
  botones. El plan no fija el punto exacto ni el significado de `throttle`
  (Neo/CRSF: centrado -1..1; MAVLink: 0..1; Betaflight: min -1).
- **Corrección:** definir un `StickFrame` canónico `[roll, pitch, yaw, thrust]` con
  rango y centro únicos, y una función pura por driver `canonical_to_channels()`
  que NO pase por deadzone/expo/ganancia/inversiones/modo del piloto. Inyectar
  justo después de leer el mando físico y antes de la conversión, pero conservando
  los gates de armado/neutral/botones sobre el mando físico. Test por driver con
  `mode` 1..4, `invert` y `gain` no por defecto: el mismo `StickFrame` debe dar
  exactamente el mismo canal físico. Especificar en el plan la tabla de signos por
  eje y driver (roll derecha, pitch adelante, yaw derecha, gas arriba).

### P0-2. `MANUAL_CONTROL` de MAVLink tiene los ejes mal mapeados en el código actual

- **Evidencia:** mavlink.rs:661-668 envía `x: lx * 1000` (roll del pad),
  `y: -ry * 1000` (pitch), `z: (ly+1)*500`, `r: rx*1000` (yaw), y el comentario de
  mavlink.rs:658-660 lo da por bueno. La especificación MAVLink y la guía de
  ArduPilot definen `x = pitch`, `y = roll`, `z = thrust 0..1000`, `r = yaw`
  (<https://mavlink.io/en/services/manual_control.html>,
  <https://ardupilot.org/dev/docs/mavlink-rcinput.html>). Además `target: 1` y
  `target_system: 1` están fijos (mavlink.rs:539, 667) en vez de `tele.sysid`.
- Consecuencia: roll y pitch intercambiados y signos no verificados; el piloto
  manual actual ya vuela con ejes cruzados en MAVLink y el piloto virtual heredaría
  el error hasta que alguien lo note en vuelo.
- **Corrección:** corregir el mapeo antes de tocar la IA, usar `target =
  tele.sysid`, y añadir test de integración con el mock que parsee
  `MANUAL_CONTROL` y compare campo a campo (x=pitch, y=roll, z, r) y test SITL S1.
  Documentar que `z` es 0..1000 y que el signo de pitch/yaw se valida en banco.

### P0-3. Takeover en MAVLink: el piloto físico no es el gamepad de Cometa

- **Plan:** afirma que el piloto «recupera el control con el interruptor de modo de
  su RC; el supervisor detecta el cambio de modo y sale de `Activo`» (final.md:151,
  298-302) y que «un gesto manual (stick > 15 %…) anula la IA» (final.md:365-366).
- **Contradicción:** el árbitro solo lee el mando/teclado conectado a Cometa
  (final.md:126-137). La emisora RC real del piloto no pasa por Cometa; sus sticks
  no son visibles salvo leyendo `RC_CHANNELS`/`RC_CHANNELS_OVERRIDE` del FC. Además,
  según ArduPilot, el RC por MAVLink sobrescribe la RC real y, al dejar de enviarse,
  ArduPilot vuelve a la RC real tras `RC_OVERRIDE_TIME`; y el propio `MANUAL_CONTROL`
  puede pisar el canal de modo si los mensajes incluyen canales 5/8
  (<https://ardupilot.org/dev/docs/mavlink-rcinput.html>; la guía cita el switch
  auxiliar «RC Overrides Enable» y `RC_OPTIONS` «Ignore MAVLink Overrides» como
  mecanismo real de recuperación del piloto, y el issue citado en final.md:544
  sobre el canal de modo). El plan no define si se usa `RC_CHANNELS_OVERRIDE` con
  máscara que excluya el canal de modo ni cómo se detecta el stick real.
- **Corrección:** (a) fijar una política explícita: `MANUAL_CONTROL` solo o
  `RC_CHANNELS_OVERRIDE` con canales 1-4 y canal de modo intacto; (b) ingerir
  `RC_CHANNELS` y detectar takeover por stick real del piloto (>15 % sostenido) y
  cambio de `custom_mode`; (c) exigir en preflight `RC_OPTIONS`/switch «RC Overrides
  Enable» accesible y documentar el gesto físico exacto de recuperación; (d) probar
  en SITL con RC simulado dos fuentes (gamepad y RC) peleando; (e) añadir caso de
  doble mando en la matriz de abortos.

### P0-4. CRSF: el driver arma solo y desarma/derrumba si desaparece el mando

- **Evidencia:** `build_channels` pone `ch[arm_channel] =
  axis_to_channel(1.0)` en cada tick mientras hay control (crsf.rs:259), y el
  armado depende de `ready_to_arm` sobre el pad (crsf.rs:228-235, 270-279). El
  plan dice que «la IA no puede armar» y que armado/neutral/`ready_to_arm` siguen
  mirando solo el mando físico (final.md:148-149, 273-284), pero en CRSF el canal
  ARM lo emite Cometa, no un switch físico del piloto. Si el pad se desconecta o
  cambia de `slot`, `build_channels` pone `dry = true` y devuelve `safe_channels`
  (throttle mínimo y ARM abajo) a 100 Hz (crsf.rs:227-234, 263-267, 548-558):
  **en vuelo con IA eso es un desarme/descenso inmediato**, y el plan no lo menciona.
- **Corrección:** separar el canal ARM del canal de la IA: exigir que el canal de
  armado venga de un switch físico del mando/receptor o, si Cometa es la emisora,
  documentar que Cometa sí arma y quitar la afirmación «la IA no arma»; prohibir
  que un fallo transitorio de pad active `dry` en vuelo (mantener ARM y pasar a
  postura segura/takeover, o fallo explícito con aviso); probar pérdida de pad,
  cambio de slot y reconexión con dron armado y con IA activa.

### P0-5. Betaflight MSP: contradice la configuración que el propio plan exige

- **Plan:** exige configuración 2 (MSP OVERRIDE), máscara 15, ARM y kill en
  canales del receptor fuera de la máscara, «la IA no puede armar» (final.md:247-271).
- **Código actual:** el driver arma enviando AUX1 arriba por `MSP_SET_RAW_RC`
  (betaflight.rs:52-55, 826-847), y en cada tick manda 5 canales con el 5.º
  (`AUX_ARM_CHANNEL`) a 1900 si `tele.armed` (betaflight.rs:52, 813, 689-715).
  Eso es el modelo de configuración 1 (MSP como único receptor), justo el prohibido
  para volar; además el plan no cambia este comportamiento en la tabla de cambios
  por driver (final.md:150).
- La guía oficial añade dos trampas que el plan no recoge: Betaflight **borra
  automáticamente el bit de la máscara** del canal AUX asignado a MSP OVERRIDE (y
  si queda 0 elimina el modo) y hay que releer la máscara tras guardar; y un
  payload MSP más corto que el canal más alto de la máscara deja los canales
  restantes a cero/`rx_min_usec` (mínimo de gas), también en 4.5.x/2025.12.x
  (<https://betaflight.com/docs/wiki/guides/current/MSP-Companion-Computer-Control>).
- **Corrección:** en modo vuelo solo aceptar configuración 2 leída por MSP
  (`msp_override_channels_mask == 15`, ARM/kill/override fuera de la máscara);
  eliminar el armado por AUX desde Cometa o aislarlo tras una bandera de banco;
  enviar siempre un payload de al menos 5 canales con AETR y dejar los no
  controlados a centro; comprobar en preflight con `MSP_RC` y con el mando real
  (hélices fuera) que apagar MSP OVERRIDE devuelve el control al instante y que
  ARM por MSP no tiene efecto; documentar que no hay «alt-hold» en Betaflight
  clásico (2025.12 trae Position Hold experimental, a validar).

### P0-6. «Postura segura = throttle hover_throttle» es insegura fuera de modos con altitud retenida

- **Plan:** la postura segura devuelve roll/pitch/yaw a centro y «throttle a
  `hover_throttle` (no a cero)» (final.md:133-136), aprende `hover_throttle` en
  vuelo manual con valor inicial 0.5 y lo usa en `Hold`/`SafePosture` (final.md:198-206,
  242-245, 418-419), permitiendo modos «STABILIZE» y «stabilizado/alt-hold» para
  MAVLink/CRSF/Betaflight (final.md:408-410).
- **Problema:** en STABILIZE/ACRO/Betaflight Angle o Whoop el gas es empuje directo;
  un 0.5 no es hover (depende de peso, batería, viento, carga) y la deriva típica
  de hover_throttle aprendida es de decenas de por ciento; en AltHold el centro del
  stick es hold de altitud del FC y en Loiter el stick mapea velocidad, no
  inclinación. El propio `demo_sim` modela perfiles Whoop Angle/Acro con empuje
  no lineal y hover ~35 % (demo_sim.rs:705-760), y el plan no exige volar en modo
  con altitud retenida. Un fallo a los 300 ms puede convertirse en subida o caída
  sostenida.
- **Corrección:** activar IA solo en modos donde el FC o el dron retienen altitud
  (Neo GPS normal, ArduPilot AltHold/Loiter/POSHOLD, PX4 Altitude/Position,
  Betaflight Position Hold 2025.12 solo si se valida), o prohibir `SafePosture` a
  gas fijo en modos sin altitud; en su defecto, postura segura = gas mínimo
  controlado + descenso o RTL nativo, nunca gas desconocido. Aprender
  `hover_throttle` por batería/voltaje/carga y acotar la integral; test de error
  de ±20 % de hover_throttle en simulación y banco.

### P0-7. El piloto virtual no es independiente del modo del FC y el lazo se vuelve inestable con latencia

- **Plan:** usa un modelo único `AxisResponse` con `k_tilt = 0.4g/stick`,
  `k_v = 1.2 s^-1`, `k_p = 0.35 s^-1`, `k_z/k_thr/k_yaw` y «rotar por yaw»
  velocidades (final.md:183-214), asumiendo Hover/Goto/Watch sobre telemetría de
  hasta 250 ms (final.md:178-181, 229-230).
- **Problemas:** (1) en Loiter/POSHOLD/AltHold el stick no es inclinación: el FC
  ya tiene un lazo de posición/velocidad; meter otro lazo de posición por fuera
  genera pelea y sobrepaso; en STABILIZE sí es inclinación pero sin altitud;
  (2) `vgx/vgy` de MAVLink son velocidad NED **tierra** (mavlink.rs:160-162) y
  `demo_sim` también las escribe como norte/este del mundo (demo_sim.rs:1240-1242);
  el plan dice «marco cuerpo tras rotar por yaw» (final.md:190-191): rotar una
  velocidad ya terrestre es un error de marco; en Neo el signo/frame de `vgx/vgy`
  no está verificado en hardware;
  (3) 250 ms de retardo puro con lazos en cascada a 20 Hz y `k_v = 1.2`/`k_p =
  0.35` no tiene margen de fase garantizado; no hay análisis de retardo, ruido de
  GNSS/baro, saturación de actuador ni anti-windup vertical;
  (4) `FlightIntent` está en NED pero `yaw`/velocidad de yaw no tienen signo
  definido y cada driver usa otro convenio (OSD yaw grados, ATTITUDE rad).
- **Corrección:** fijar modo de FC por fase (p. ej. solo AltHold/Stabilize para
  control por inclinación, o solo Loiter si se delega posición al FC), un
  `AxisResponse` por (driver, firmware, modo) y validación explícita de marcos con
  movimiento conocido; usar velocidad terrestre sin rotar por yaw, o derivar
  posición con filtro; especificar lazo discreto en `dt`, anti-windup horizontal y
  vertical, reset de integradores, límites de stick y de tasa; exigir márgenes de
  estabilidad simulados con latencia 100–500 ms, ruido GNSS 1–5 m, viento 0–8 m/s,
  error de hover ±20 % y pérdida de 1–2 paquetes; si no hay margen, bajar ganancias
  y velocidad máxima.

### P0-8. Watchdog de hilo/proceso: el plan promete una postura que un proceso muerto no puede enviar

- **Plan:** «Cierre de app o hilo muerto | watchdog de latido | Postura segura por
  driver (Betaflight seguirá enviándola) → failsafe nativo» (final.md:427) y
  «Nunca callar en caliente: ante fallo interno, emitir de forma continua postura
  segura» (final.md:244).
- **Contradicción:** si el hilo del driver o el proceso mueren, **nadie emite**;
  solo sobrevive el failsafe nativo del dron. En Betaflight 4.5.x/2025.12.x con
  MSP OVERRIDE activo el FC congela el último comando indefinidamente si el
  companion muere (confirmado en la guía oficial arriba); el plan lo cita para
  «no callar» pero lo contradice al prometer postura continua tras cierre de app.
  Además el plan no define cómo detecta un hilo moribundo antes de morir ni quién
  envía si el hilo emisor está bloqueado (I/O serie, lock).
- **Corrección:** distinguir tres fallos: (a) fallo del supervisor/IA con driver
  vivo: el driver entra en postura segura local y sigue enviando; (b) muerte del
  hilo emisor con proceso vivo: un watchdog independiente solo puede **cambiar de
  modo/aterrizar** o asumir el envío si el diseño lo permite; (c) muerte del
  proceso: solo failsafe nativo/RC; documentar que Betaflight requiere el switch
  MSP OVERRIDE en manos del piloto y briefing explícito. Retirar la promesa
  «seguirá enviándola» tras cierre de app; añadir prueba de matar hilo y proceso
  en cada driver y exigir que el plan diga el resultado real esperado.

### P0-9. Batería: `soc` no tiene el mismo significado ni está disponible en todos los drivers

- **Plan:** compuerta de batería «≥ `rtl_batt_pct` + 10 %» y abortos por
  `batt.soc`/voltaje (final.md:404-405, 420, 433-435, 1157-1162).
- **Código:** Betaflight publica `soc: 0` fijo (betaflight.rs:320-332) aunque haya
  `MSP_ANALOG` (solo voltaje); el gate de despegue por eso ignora el SOC
  (`b.soc > 0 &&` betaflight.rs:447-452) mientras el supervisor del plan lo
  exigiría; MAVLink hace `battery_remaining.clamp(0, 100)` y convierte el -1
  «desconocido» de `SYS_STATUS` en 0 % (mavlink.rs:176-186); CRSF usa el porcentaje
  que dé el módulo; Neo usa `soc` del paquete de batería. El voltaje bajo carga
  (sag) no es SOC real, y no hay celdas/mAh en MAVLink ni Betaflight.
- **Corrección:** normalizar `BatteryStatus { voltage, current, consumed_mah, soc:
  Option<u8>, cells: Option<u8>, source, age_s }` por driver; tratar SOC ausente
  como desconocido y usar umbrales por celda bajo carga (media filtrada) + mAh
  cuando existan, con margen conservador; el gate falla cerrado con motivo visible
  («SOC no disponible en este driver»); tests de SOC desconocido, sag y % falso;
  no usar `soc == 0` como batería vacía sin bandera de validez.

### P0-10. Frescura de telemetría y validez por campo: `osd_age_s` significa cosas distintas en cada driver

- **Plan:** exige «telemetría fresca (`osd_age_s ≤ 250 ms`, `link_age_s ≤ 1 s`)»
  (final.md:181, 402) y aborta por `link_age_s`/`osd_age_s` (final.md:418).
- **Código:** MAVLink pone `osd_age_s` a la edad de `GLOBAL_POSITION_INT`
  (mavlink.rs:954-957) y `to_osd` rellena actitud con ceros si falta, y `home`
  caduca a los 60 s (mavlink.rs:965-970); CRSF lo saca de la actitud y tiene
  edades separadas de GPS/batería (crsf.rs:700-760); Betaflight lo saca de
  actitud, pero el sondeo round-robin pide cada sensor cada 5 ticks de 50 ms =
  4 Hz (betaflight.rs:672-680), así que `osd_age_s` roza los 250 ms por diseño y
  GPS/altura/batería pueden tener hasta 250 ms + tiempo de respuesta; `link_age_s`
  de CRSF es la última trama del **módulo**, no del dron; MAVLink acepta
  telemetría de cualquier sysid (mavlink.rs:737-788; el plan lo menciona en
  4.5 pero no en los gates).
- **Corrección:** definir `TelemetryFreshness` por campo (posición, altitud,
  actitud/rumbo, velocidad, batería, home, GPS) con umbrales mínimos por driver y
  rate real, y usarla en todas las compuertas y en el lazo. Prohibido rellenar con
  ceros (actitud cero es una orden válida: «nivelado»). Añadir tests de contrato por
  driver con edades inyectadas y documentar el peor caso de cada enlace.

### P0-11. Activación/takeover: el umbral de 15 % y el throttle en reposo hacen que la IA se cancele sola o no se pueda activar

- **Plan:** «cualquier desviación del piloto por encima del 15 %… devuelve la
  lectura manual en el mismo tick» (final.md:46-48, 128-137); takeover por stick
  >15 % durante 150 ms y criterio «takeover ≤ 200 ms» (final.md:416-417, 434, 501);
  activación manteniendo 1,2 s sin exigir sticks centrados (final.md:397-411,
  451-453).
- **Problemas:** (1) al activar en vuelo el gas del mando físico suele estar en
  ~0.5 (hover), muy por encima del 15 %: el árbitro cancelaría la IA en el primer
  tick, o si se compara contra la posición de activación hay que decirlo y evitar
  que un movimiento mínimo de gas cancele; (2) 150 ms de persistencia + tick de
  50–100 ms + latencia UI→Shared supera los 200 ms; además «en el mismo tick» y
  «150 ms» se contradicen; (3) no se define qué pasa si el mando está desconectado
  al activar o se desconecta en vuelo (en Neo cae a teclado; en CRSF `dry`); (4)
  botón Y mantenido 1,2 s para activar y Y de un toque para tomar control es
  ambiguo: al soltar tras 1,2 s puede interpretarse como takeover; (5) cambio de
  `slot`/piloto en vuelo no definido.
- **Corrección:** exigir en la compuerta de activación sticks centrados y sin
  botones (como `awaiting_neutral`) y guardar la línea base de ejes al activar;
  takeover inmediato (passthrough manual en el mismo tick sin esperar 150 ms) con
  histéresis para **no reactivar** la IA hasta que el piloto suelte y confirme;
  medir el tiempo desde el flanco físico real hasta el frame sin ejes IA (no desde
  el supervisor), con objetivo realista ≤100 ms y test de reloj; exigir mando
  presente para activar y definir fallo de mando en vuelo; separar gestos de
  activar (mantener) y tomar control (un toque) con máquina de estados y tests de
  flancos; probar cambio de slot/pad/teclado con IA activa.

### P0-12. Geocerca, altitud y flyaway: faltan terreno, AGL y coherencia de sensores

- **Plan:** límites por defecto `max_alt_m = 60`, `max_dist_m = 200`, geocerca
  cilindro centrada en home y compatibilidad `max_dist+20 ≤ FENCE_RADIUS`,
  `max_alt+10 ≤ FENCE_ALT_MAX` (final.md:430-437, 1142-1155), acción por borde
  (final.md:421), con altura del OSD y `rth_alt` (final.md:343, 1121-1125).
- **Problemas:** (1) 60 m sobre **home** no garantiza ≤120 m sobre el **terreno**
  en una ladera; el plan no usa DEM/terrain_profile en el supervisor (solo en
  Search/misión, final.md:342, 505) ni define si `height_m` es AGL, sobre home o
  AMSL (MAVLink `relative_alt` es sobre home, mavlink.rs:126-130; CRSF GPS alt es
  AMSL y DRIVERS.md:85 ya avisa que no es altura de despegue); (2) `home` caduca a
  los 60 s en MAVLink (mavlink.rs:965-970) aunque no haya RTL en curso; (3) no hay
  chequeo de coherencia baro vs GNSS vs ultrasonido, ni de rumbo/brújula, ni de
  varianza EKF más allá de «EKF sano»; (4) la geocerca virtual se evalúa con
  posición ruidosa y sin histéresis/predicción de viento documentada; (5) RTL se
  permite siempre (final.md:343, 714) pero puede trepar a `RTL_ALT` del FC por
  encima del techo de sesión si no se limita/valida.
- **Corrección:** especificar datum de cada telemetría y convertir todo a
  posición local + AGL/AMSL validada; usar DEM/terrain_profile en el supervisor
  para techo AGL y margen de suelo; fijar `RTL_ALT`/`FENCE_ALT_MAX`/`FENCE_RADIUS`
  verificados y acotar el RTL nativo al techo; añadir plausibilidad y timeout de
  baro/GNSS/yaw, umbral EKF/GPS glitch, histéresis y predicción con margen;
  pruebas de ladera, viento, home antiguo, GPS a saltos y RTL desde el borde.

---

## P1 — Riesgos altos, contradicciones y huecos importantes

### P1-1. Doble mando y propiedad del control

No hay modelo de «quién manda» entre el gamepad de Cometa, el teclado, la emisora
RC real (MAVLink/Betaflight) y el LLM. En MAVLink el piloto real puede tocar la
emisora mientras Cometa cree que la IA está activa; en CRSF/Neo el piloto es el
gamepad de Cometa; en Betaflight el piloto real usa el switch MSP OVERRIDE. El
plan debe definir una fuente propietaria única, transiciones atómicas, y un
«botón/salto de pánico» redundante en cada canal; los tests deben incluir dos
fuentes simultáneas y cambio de piloto a mitad de vuelo.

### P1-2. Supervisión y árbitro: estado sin dueño claro ni orden de prioridades ejecutable

`Shared` propone `ai: Mutex<Option<StickFrame>>`, `safe`, `takeover_axes` etc.
(final.md:115-124) pero no hay dueño único del commit de estado ni generación
atómica (el campo `generation` no tiene semántica). La máquina de estados vive en
el supervisor (¿UI/hilo?), el driver envía a 20–100 Hz y la UI dibuja a otra
frecuencia; el «mismo tick» no se puede garantizar. Corregir: un único
`pilot_frame` calculado dentro del hilo del driver con datos inmutables
(generación, expiración, estado supervisor); el driver manda; la UI solo publica
intenciones y estado deseado con confirmación; tests concurrentes de carreras y
de supervisor caducado. La prioridad «pánico > supervisor > piloto > IA»
(final.md:346-347) debe traducirse en una tabla determinista de precedencias.

### P1-3. Failover y GCS heartbeat: Cometa mantiene vivo el enlace mientras no controla

El motor MAVLink envía `HEARTBEAT` GCS a 1 Hz mientras `live` (mavlink.rs:624-641)
aunque el supervisor/IA haya muerto o esté en `Fallo`. Así el GCS failsafe del FC
no se dispara nunca por un fallo interno de Cometa. Corregir: al entrar en fallo
interno, o se envía orden explícita de modo seguro/RTL/Land y se deja de emitir,
o se deja de mandar heartbeat/telemetría para que el FC aplique `FS_GCS_*`; nunca
seguir latiendo como si todo fuera bien. Igual para el failsafe de enlace: definir
si «silencio» incluye heartbeats.

### P1-4. Fallos de hilo y bloqueos de I/O

El bucle del driver hace `write_all` 100 Hz (CRSF), serial con timeouts y logs;
el plan pide caja negra JSONL «síncrona en transiciones» (final.md:441-443) sin
definir hilo ni backpressure. Un bloqueo de disco/serie en el hilo de control
retrasa los frames y puede convertir la «postura segura continua» en un hueco de
segundos (en Betaflight 4.5.x el FC congela). Corregir: caja negra en hilo
aparte con canal acotado y pérdida controlada (nunca bloquear el lazo), watchdog
de heartbeat por hilo con timestamp monotónico, y tests de disco lento/puerto
bloqueado. El `Mutex` de `Shared` no debe sostenerse durante I/O ni formateo.

### P1-5. Semántica de `dry`/SEGURO y `main_panicked` incompleta

Neo comprueba `MAIN_PANICKED` y devuelve neutral (neo.rs:2609-2611), pero CRSF,
Betaflight y MAVLink no tienen ese gate; el plan dice «`dry` sigue vetando todo»
(final.md:139-142, 474) pero no que el pánico de UI obligue a postura segura en
todos los drivers. Además `set_dry` en caliente durante IA debe sacar al
supervisor de `Activo` de forma atómica y registrar motivo; `dry` en Neo devuelve
`NEUTRAL_STICKS` (gas centrado, flight.rs:10, neo.rs:2822-2825), no gas mínimo.
Definir por driver el estado seguro real (gas mínimo/hold/descenso) y probar
`dry`+IA en todos los drivers y el pánico de UI.

### P1-6. Neo: supuestos no verificados y acoplamiento con su failsafe de 8 s

`compute_controls` ya tiene su propia máquina de aterrizaje, cancelación por gas,
failsafe de enlace >8 s y fallback a teclado (neo.rs:2684-2830); el plan dice que
la IA «no toca» esa lógica pero inyecta ejes en el mismo punto y asume que la
telemetría OSD y el keepalive bastan. En hardware, los failsafes del Neo solo se
han probado en banco simulado y `ATERRIZAR`/ATERRIZAR YA no se ha probado en vuelo
(DRIVERS.md:57-65). Corregir: especificar exactamente dónde entra el árbitro en
`compute_controls` sin alterar `landing_active`, la puerta de neutral ni los
botones; validar en banco real con OSD real que la latencia y la cadencia de
`vgx/vgy/height_m/yaw` permiten el lazo; no llamar «verificado» al Neo para IA
hasta vuelo atado/VLOS documentado.

### P1-7. CRSF: altitude y home no sirven para vuelo posicional

`ingest` de CRSF pone `osd.height_m = alt` del mensaje GPS, que es altitud GPS
(AMSL) y no altura relativa de despegue; DRIVERS.md:85 lo advierte y no hay
captura de home en el driver CRSF (crsf.rs:640-680). El plan lo declara `Full`
«si telemetría completa» (final.md:375-382) y usa `FlightIntent` en NED relativo al
home (final.md:165-173). Corregir: fijar datum y capturar home al despegar; sin
altura relativa fiable, limitar CRSF a `Assist` o exigir baro/altímetro del FC y
verificarlo en preflight; validar cadencia real de GPS/batería/actitud del módulo
y firmware ELRS antes de ofrecer modos posicionales.

### P1-8. Betaflight: sin GPS/baro no hay `Full`; telemetría lenta y ARM/kill

El driver asume que `MSP_ALTITUDE` existe si hay baro; `height_m` sale de `alt`
(betaflight.rs:280-305), `batt.soc` es 0 y el round-robin de 5 sensores a 20 Hz
da 4 Hz por sensor (betaflight.rs:672-680), incompatible con gates de 250 ms y
control de 20 Hz. El plan ofrece `Full` con GPS y «checklist MSP» (final.md:375-382)
pero no define qué ocurre sin baro, con GPS de 1–5 Hz, ni cómo se verifica la
máscara por MSP en un driver que hoy no lee configuración. Corregir: nivel
`Assist`/`None` por defecto hasta validar hardware; leer y verificar
`msp_override_channels_mask`, `msp_override_failsafe`, `failsafe_*` y modo actual
por MSP; tasa de telemetría mínima por campo; tests de banco con el firmware
objetivo (4.5.x/2025.12.x y 2026.6+) y prueba de muerte del emisor.

### P1-9. Modelo de seguridad por fases incompleto: `Return`/`Land` y objetivo perdido

`Land` en Neo/CRSF es «gas mínimo sostenido» y en Neo puede cancelarse con gas
arriba del piloto (neo.rs:2725-2740); el plan dice que la IA no puede cancelarlo
pero la caja de `compute_controls` evalúa el gas físico antes del árbitro. En
`Follow`/`Watch` el plan mezcla pérdida de objetivo con salto y con GNSS del piloto
sin umbrales únicos (final.md:340-344, 409-412, 510-512); `Search` pausa pero no
define qué pasa si el piloto no responde (batería/tiempo). `Land` sin medición de
descenso fiable (baro ausente) es peligroso. Corregir: una tabla única de pérdida
(timeout, saltos, incertidumbre), fallback automático a `Return`/`Land` con
timeouts de decisión humana y límites de batería/tiempo, y pruebas de que la IA
no puede cancelar un aterrizaje iniciado por el piloto.

### P1-10. Búsqueda y presupuesto de energía: falta cobertura real de batería

El anexo A.3 usa `drenaje_ema` de `-d(soc)/dt` y `necesario_pct = t·drenaje_ema`
(final.md:1131-1135) pero muchos drivers no dan SOC (Betaflight 0, MAVLink -1 →
0) y el consumo depende de viento, peso y altitud; no hay margen de error ni
estimador cuando el SOC no existe. Corregir: presupuesto en mAh/energía con
voltaje por celda + modelo conservador, o prohibir `Search` con batería sin
SOC/consumo fiable; validar cobertura W/S con FOV real de cámara y DEM; definir
criterio de aborto si la ruta de vuelta estimada ya no cabe con margen.

### P1-11. LLM y lenguaje natural: falta modelo de amenazas y de datos

El plan permite traducir una frase a una propuesta estructurada y que el piloto
la confirme (final.md:348-358), lo cual es correcto, pero no especifica: esquema
estricto y lista blanca de comportamientos/parámetros; prohibición de tocar
límites, ganancias, geocerca, perfil o modo; revalidación completa en supervisor
tras confirmación; resistencia a prompt injection y a texto con coordenadas
maliciosas; confidencialidad (la frase puede contener ubicación/target y se envía
a un servidor LLM); plazo de caducidad de la propuesta; y que el LLM nunca esté en
el hilo de control ni en la caja negra con secretos. Sin esto, «opcional» se
convierte en una superficie de ataque y de expectativa. Añadir sección de
amenazas, tests con salidas malformadas/contradictorias y aviso visible de que la
propuesta no vuela hasta confirmación y compuertas.

### P1-12. Calibración y verificación: no hay criterios cuantitativos ni HITL real

Las fases (final.md:497-505) tienen criterios de salida cualitativos («deriva
<3 m/60 s», «tiempo esperado», «sin sobrepaso >5 m») y la calibración se propone
«en banco/atado» midiendo `k_tilt/tau/k_thr/k_yaw` (final.md:223-227), pero con
hélices fuera no hay respuesta aerodinámica; atado solo da 1 eje; `hover_throttle`
depende de batería/carga; el MSC afirma validar en `demo_sim` con el mismo modelo
de la demo (riesgo de validación circular). El Neo solo está probado en tierra y
CRSF/Betaflight no tienen hardware validado (DRIVERS.md:13-24, 57-65, 79-88,
111-125; SITL.md:9). Corregir: matriz de aceptación por driver/fase con números
medibles (latencia extremo a extremo medida, deriva con IC, tiempo de Goto,
sobrepaso, consumo, takeover en ms desde flanco físico, tasa de falsos positivos,
tasa de abortos), plantas independientes en simulación + pruebas de robustez
Monte Carlo, HITL explícito por firmware, checklist firmada y criterio de «no
ofrecido» si falta hardware/prueba.

### P1-13. Documentación y expectativas: contradice docs vigentes y sobrevende «Universal»

`docs/DRIVERS.md:7` y `docs/grafito-salida.md:3` dicen que Autopilot no controla
aeronaves; `docs/SITL.md:7-9` dice que las pruebas no validan ArduPilot SITL/PX4;
el plan solo actualiza docs en Fase 6 (final.md:505) y declara Neo/CRSF/Betaflight
«Fases 1–5» en la matriz (final.md:373-382) antes de tener hardware. Corregir:
actualizar docs y CHANGELOG en cada fase en que cambie la capacidad, etiquetar
cada driver como experimental/no verificado hasta su banco+vuelo, y no usar «IA
suplanta los controles» sin el matiz de piloto responsable, VLOS y supervisión.

### P1-14. Legal/AESA y expectativa (VLA/IA, BVLOS, obstáculos, privacidad)

El plan cita categoría abierta, VLOS, ≤120 m sobre terreno, no sobre personas
(final.md:524-525) pero: (a) el límite de 120 m es **sobre el terreno**, no sobre
home (ver P0-12); (b) en España hay que comprobar zona permitida AESA/ENAIRE,
registro de operador, seguro y clase/etiqueta C0-C4 según subcategoría A1-A3
(<https://www.easa.europa.eu/en/domains/drones-air-mobility/operating-drone/open-category-low-risk-civil-drones>);
(c) Follow/Watch sobre personas o vehículos y vídeo con IA tocan privacidad/GDPR
y expectativa de vigilancia; (d) el plan no ofrece BVLOS ni evitación de
obstáculos, pero el nombre «Autopilot IA Universal» y VLA/LLM pueden inducir a
creer lo contrario: añadir advertencia explícita en UI/docs, no prometer
autonomía sin piloto, y prohibir modos que salgan de VLOS; (e) si se comercializa
como producto, la autonomía fuera de categoría abierta puede exigir Specific
Category (SORA/STS), no basta el aviso. Corregir con una sección legal con
obligaciones por país, límites operacionales codificados en el supervisor
(no solo defaults) y revisión de cumplimiento antes de publicar.

### P1-15. Caja negra y seguridad de datos

El plan pide JSONL con telemetría e intención (final.md:439-443) sin definir
privacidad (ubicaciones, objetivos, detecciones, posibles imágenes), retención,
cifrado ni integridad; la firma MAVLink es opcional y el `ingest` actual no filtra
sysid (mavlink.rs:737-788) aunque el plan lo mencione (final.md:306-309). La
caja negra no debe bloquear el lazo (ver P1-4), debe ser reproducible y
versionada, y la UI debe avisar de que se graba ubicación/detecciones. Añadir
redacción de secretos y prueba de que la firma MAVLink, si se activa, se usa
también para salientes y se rechazan paquetes de otro sysid/componente.

---

## P2 — Mejoras y deuda del plan

1. **Referencias y citas del plan:** varias líneas citadas no coinciden exactamente
   (`neo.rs:2608`, `crsf.rs:201`, `betaflight.rs:688-721`, `mavlink.rs:646-672`);
   al corregir el código, fijar citas por nombre de función y no solo por línea.
   Corregir la errata «porceso» y el enlace de `mavlink.rs:1020-1271` si cambia el
   mock.
2. **UI:** el plan no define cómo se muestra «IA sin datos»/«telemetría rancia»,
   ni confirmación de activar con el piloto mirando el dron, ni estado accesible
   (lector de pantalla) o pitidos distintos; los textos nuevos van a `ui.tsv` en 7
   idiomas (final.md:459) pero el proyecto también usa `studio.tsv`; concretar
   claves y pruebas de truncado a 200 %.
3. **`F10` y mando:** el panel actual es una maqueta (`autopilot.rs`, docs
   `grafito-salida.md`); el plan no dice qué pasa si se abre un modal o se cambia
   de pantalla con IA activa, ni cómo se dibuja el vector de velocidad con datos
   rancios; los botones RTH/ATERRIZAR deben tener confirmación o doble gesto si
   son destructivos y siempre visibles.
4. **Perfil y calibración:** `ai_profiles` no existe en `settings.rs`; definir
   versión de esquema, validación, compat de ficheros viejos, export/import y
   borrado al cambiar de batería/hélice; no persistir datos de vuelo sensibles.
5. **Rendimiento:** 100 Hz de CRSF con logs y supervisión cada tick; medir coste
   de caja negra y de compuertas; presupuesto de pila y sin asignaciones en el
   lazo; tests de estabilidad temporal.
6. **Futuros drivers:** los flags de `Capabilities` no fuerzan por tipo a usar el
   árbitro; el test de contrato debería ser de integración por driver y el nivel
   `Assist` (sin posición) debe definirse o retirarse (final.md:152).
7. **Simulación:** `demo_sim` tiene perfiles Assisted/Whoop Angle/Acro y viento
   (demo_sim.rs:3-5, 677-860, 1205-1216); validar el piloto virtual contra una
   planta distinta de la usada para calibrar (evitar la validación circular) y
   añadir escenarios de viento racheado, GPS con saltos, latencia y pérdida de
   paquetes.
8. **Ética/ecología de producto:** aviso de que la IA no detecta obstáculos ni
   garantiza seguridad (final.md:521-523), botón de emergencia físico, y no
   presentar modos futuros como disponibles antes de su verificación.

---

## Cambios obligatorios para que el plan sea «perfecto»

1. Definir en `StickFrame` el marco canónico único, unidades, signos y la
   función pura de conversión por driver; fijar el punto exacto de inyección y
   prohibir doble aplicación de modo/expo/ganancia/inversiones. **P0-1**
2. Corregir `MANUAL_CONTROL` (x=pitch, y=roll, z 0..1000, r=yaw) y `target`/
   `target_system` dinámicos; add tests de campos. **P0-2**
3. Política MAVLink de doble mando y takeover: `RC_CHANNELS` + `RC_OPTIONS`/
   switch de override, no pisar modo; política CRSF/Betaflight de ARM y mando
   físico; quitar afirmaciones falsas «la IA no puede armar» o cambiar código.
   **P0-3, P0-4, P0-5**
4. Eliminar el modelo de postura segura con gas fijo fuera de modos con altitud
   retenida; exigir modo FC compatible por driver y validación de
   `hover_throttle`/altitud. **P0-6**
5. Fijar modelo de control por (driver, firmware, modo), marcos de velocidad
   (NED tierra vs cuerpo), anti-windup, límites, y justificar estabilidad con
   latencia/ruido/viento/error de hover; pruebas Monte Carlo. **P0-7**
6. Separar fallo de hilo/fallo de proceso/muerte de app y escribir la matriz real
   por driver; retirar la promesa de postura continua tras cierre de app. **P0-8**
7. Normalizar batería (SOC opcional, voltaje por celda, mAh, edad) y frescura
   por campo con tests de contrato por driver; no usar ceros de relleno. **P0-9,
   P0-10**
8. Diseñar activación/takeover sin el problema del gas en reposo: sticks
   centrados al activar, línea base, takeover inmediato con histéresis de
   reactivación, gestión de mando ausente/cambio de slot, y medición real de
   latencia. **P0-11**
9. Completar geocerca/altitud/terreno: datum, DEM, AGL, coherencia de sensores,
   RTL_ALT acotado, home persistente y pruebas de ladera/viento/GPS a saltos.
   **P0-12**
10. Cerrar P1-1 a P1-15: propiedad del control, estado atómico, GCS heartbeat en
    fallo, I/O no bloqueante y pánico, Neo/CRSF/Betaflight realistas, batería
    para Search, LLM con modelo de amenazas, criterios cuantitativos y HITL,
    docs por fase, legal/expectativas y caja negra segura.
11. Añadir al plan una tabla de **criterios de aceptación medibles** por fase y
    driver (comandos, umbrales, escenarios, datos de test) y una puerta explícita
    «sin hardware validado no se ofrece el modo».
12. Actualizar `docs/DRIVERS.md`, `docs/SITL.md`, `docs/grafito-salida.md` y
    CHANGELOG en la misma fase que cambie el comportamiento, no en Fase 6.

## Supuestos a validar con hardware (no dar por hechos)

- **Neo:** cadencia y latencia reales de OSD/telemetría vs sticks a 20 Hz; frames
  y signos de `vgx/vgy/height_m/yaw`; comportamiento real de hold con gas centrado
  y de la cancelación de aterrizaje; que el keepalive y el failsafe de 8 s no
  interfieren con la IA; que `RTH`/`GOHOME` y aterrizaje por gas mínimo funcionan
  en vuelo real (solo banco simulado según docs).
- **CRSF/ELRS:** que el módulo/firmware envía telemetría de actitud, GPS y batería
  con la tasa y datum esperados; que `active_slot`/neutral y el armado por canal
  AUX son aceptados por el receptor/FC; failsafe del receptor al cortar la app;
  mapeo AETR y signos; comportamiento al desconectar el gamepad en vuelo.
- **Betaflight:** firmware y objetivo reales; lectura/escritura de
  `msp_override_channels_mask`, `msp_override_failsafe` y modo; que el bit de
  MSP OVERRIDE se limpia al guardar; comportamiento con payload corto y con
  emisor muerto en 4.5.x/2025.12.x vs 2026.6+; que ARM por MSP no tiene efecto;
  disponibilidad real de baro/GPS/Position Hold; tasa de 4 Hz por sensor.
- **MAVLink:** ArduPilot SITL/PX4 SITL y FC real: mapeo real de `MANUAL_CONTROL`
  en cada modo, `RC_OPTIONS`/override, `FS_GCS_*`, `FENCE_*`, `RTL_ALT`,
  `EKF_STATUS_REPORT`, latencia y pérdida UDP; PX4: si `MANUAL_CONTROL` sirve o
  hace falta `RC_CHANNELS_OVERRIDE`/OFFBOARD; firma MAVLink con clave real.
- **Control:** `AxisResponse` real por dron/modo (inclinación, tau, ganancia de
  gas), hover_throttle vs voltaje/carga/viento, comportamiento con viento real y
  batería descargada, saturación de sticks y tiempos de respuesta.
- **Sensores/seguridad:** datum y deriva de baro/GNSS/rumbo, comportamiento sin
  GPS/baro, geocerca y RTH nativos reales, autonomía de batería bajo carga,
  recuperación manual con emisora real (MAVLink/Betaflight) y con gamepad
  (Neo/CRSF), y comportamiento con dos mandos a la vez.
- **Legal/operación:** zona permitida AESA/ENAIRE, registro/seguro/clase del dron,
  VLOS real con piloto y observador, privacidad de Follow/Watch y requisitos de
  categoría si se publica como producto.

## Fuentes oficiales consultadas

- Betaflight — MSP companion / MSP OVERRIDE, versión de firmware, máscara y
  payload corto: <https://betaflight.com/docs/wiki/guides/current/MSP-Companion-Computer-Control>
- ArduPilot — RC Input (`MANUAL_CONTROL` x=pitch/y=roll/z/r, RC override,
  `RC_OVERRIDE_TIME`, switch y `RC_OPTIONS`): <https://ardupilot.org/dev/docs/mavlink-rcinput.html>
- MAVLink — Manual Control Protocol:
  <https://mavlink.io/en/services/manual_control.html>
- PX4 — Offboard (prueba de vida ≥2 Hz, `COM_OF_LOSS_T`):
  <https://docs.px4.io/main/en/flight_modes/offboard>
- EASA — Categoría abierta (VLOS, 120 m, clases C0-C4/A1-A3):
  <https://www.easa.europa.eu/en/domains/drones-air-mobility/operating-drone/open-category-low-risk-civil-drones>
- Investigación previa y fuentes de failsafes/EKF/geocerca: ver
  [`2026-12-15-autopilot.md`](2026-12-15-autopilot.md) secciones 3 y 15.







