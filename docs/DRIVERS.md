# Drivers

Qué drones y enlaces sabe manejar Cometa, en qué estado está cada uno y cómo encaja un driver en el controlador. Se indica qué falta por probar con hardware real.

[Portada en castellano](../README.es.md) · [English compatibility guide](COMPATIBILITY.md) · [Pruebas simuladas](SITL.md) · [Arquitectura](arquitectura.md)

Las pruebas con equipos reales corresponden a comprobaciones anteriores en tierra. El rediseño de Cometa 1.2.0 se probó en el simulador. En la 1.13.4 siguen pendientes las pruebas con mando físico y pantalla táctil de la Legion Go, incluido el zoom con dos dedos en el mapa, y un p95 con PiP y emisión. Los [ensayos de Autopilot y emisión](grafito-salida.md) no controlan aeronaves ni abren un socket. La publicación consentida solo admite `rtmp://127.0.0.1`; consulta [emisión](EMISION.md).

## Estado de un vistazo

| Driver | Enlace | Estado | Conectable desde la app |
|---|---|---|---|
| DJI Neo (primera generación) | Wi-Fi + UDP (BLE para emparejar) | Compatible y probado con hardware en tierra | Sí (CONEXIÓN › DJI Neo) |
| ELRS / CRSF | Interfaz serie CRSF | Experimental. Enlace, telemetría y armado probados en banco sin hélices el 2026-12-18 (Micro TX 1 W + Meteor75 Pro P1); vuelo sin validar | Sí (F1 → BETAFPV) |
| Capturadora HDMI | Entrada de vídeo de Windows o macOS | Conversión de imagen y negociación simulada, pendiente de hardware | Sí (F1 → BETAFPV y F7 → Enlaces) |
| FPV con Betaflight (MSP), incluidos modelos BETAFPV con ese firmware | USB serie | En desarrollo. Banco USB de solo lectura completo (estado, sensores, ejes, configuración, caja negra), probado contra capturas y mock; pendiente de hardware. Driver de vuelo probado en simulación | Banco USB en CONEXIÓN › Betaflight (vuelo: aún no) |
| MAVLink (ArduPilot / PX4) y DroneBridge | UDP `udpin` / `udpout:ip:14550` | Telemetría y subida de misión en fase experimental. Lista blanca, vuelta a SEGURO si falta la entrada fiable, y neutro de 0,25 s. La valla no se sube. Sin banco físico | Sí (F1 → MAVLink) |

BETAFPV es un fabricante. Betaflight es el firmware que usan algunos de sus modelos, como el [Air65 Racing](https://support.betafpv.com/hc/en-us/articles/32980449219865-CLI-and-Firmware-for-Air65-Racing). Cometa aún no ha validado ese dron ni otros modelos Betaflight con hardware.

Cómo leer la tabla:

- **Verificado en campo**: se ha usado con el dron real. Solo el DJI Neo, y aun así los vuelos libres siguen pendientes de validar; ver [primer-vuelo.md](primer-vuelo.md).
- **Probado en código**: hay tests automáticos, pero ninguno con el aparato real.
- **No cableado a la UI**: el driver existe en `cometa-core`, pero la aplicación no tiene camino para conectarlo.

## Cómo encaja un driver en el controlador

El contrato está en `crates/core/src/driver.rs`:

- `DroneDriver` describe el aparato: modelo, nombre visible y `Capabilities` (telemetría, sticks, comandos, vídeo, RTH, gimbal, grabación).
- `DriverSession` es la sesión viva. La UI solo habla con ella a través de un `Snapshot` y de los métodos del trait (SEGURO, ganancia, perfil de mando, límites de seguridad, despegar, aterrizar, ATERRIZAR YA, grabar, CSV, pcap, gimbal, RTH…).
- Solo `request_takeoff`, `snapshot`, `shared`, `start`, `stop` e `is_running` son obligatorios; el resto tiene valor por defecto (vacío; `set_record_path` devuelve false).

El controlador (`crates/cometa/src/controller.rs`) elige el camino según `ConnectKind`, que tiene cinco variantes: BLE, Wi-Fi, UDP, CRSF y MAVLink.

- **DJI Neo**: el controlador abre la sesión del motor del Neo directamente (`drivers/neo.rs`), con reintento en frío (2 reintentos, 2 s de pausa). El tipo `NeoDriver` existe, pero la app no pasa por él.
- **ELRS / CRSF**. `start_crsf_session` interrumpe la sesión anterior e inicia el driver en modo SEGURO. Los datos válidos del módulo y la controladora se procesan por separado.
- **F1 → Betaflight** abre el banco USB de solo lectura, sin pilotaje. **F1 → MAVLink** ofrece telemetría y misiones por UDP en fase experimental. Con un perfil DroneBridge o SITL y telemetría de vehículo se puede quitar SEGURO: tras 0,25 s de neutro los sticks pilotan por `MANUAL_CONTROL`, y el despegue y el aterrizaje son órdenes explícitas. Sin ese perfil se queda en SEGURO. No está validado en vuelo.
- La barra superior identifica la sesión activa. Muestra DEMO en sesiones simuladas, ELRS para CRSF y el driver correspondiente para BLE, Wi-Fi, UDP, MSP y MAVLink. Sin sesión muestra SIN DRON.

Para añadir un driver nuevo: implementar `DroneDriver` y `DriverSession`, añadir una variante a `ConnectKind`, una rama en el controlador y un panel en CONEXIÓN. Los gates de despegue de la UI (`format.rs`) saltan las comprobaciones de home y GPS cuando el método es `msp` o `mavlink`.

## DJI Neo

Es el único driver verificado con el dron real.

**Capacidades declaradas**: todas (telemetría, sticks, comandos, vídeo, RTH, gimbal, grabación). Declaradas no significa validadas en vuelo libre; ver [primer-vuelo.md](primer-vuelo.md).

**Protocolo**:

- **Emparejado por BLE** (QuickConnect): servicio GATT `0xFFF0`, notificación en `0xFFF4`, escritura en `0xFFF5`. El dron devuelve SSID, clave y BSSID del AP oculto. En Windows va por WinRT propio (MTU negociada hasta 510); en macOS y Linux, por `btleplug`.
- **Wi-Fi**: AP oculto de red 192.168.2.x. Antes de aceptar la IP se valida el SSID y el BSSID asociados contra las credenciales emparejadas; si falta la MAC hay que reemparejar. En Windows se gestiona con `netsh wlan` (perfil sin administrador, pausa y restaura los perfiles automáticos). En macOS se asocia con CoreWLAN (clave en memoria, nunca argv), se guarda la red anterior y se restaura al cerrar. En Linux no hay Wi-Fi automático: hay que usar `--no-wifi`.
- **Transporte**: SWUDP, UDP contra 192.168.2.1:9003 con cabecera de 8 bytes y retransmisión propia. Encima van tramas DUML v1 (SOF `0x55`, CRC-8 y CRC-16).
- **Sesión**: HELLO, INIT de 8 tramas, serial del dron y enganche WLM. Después, un lazo con ACK a ~30 Hz, keepalive a 2 Hz, presencia a 5 Hz y sticks a 20 Hz (canales de 11 bits, rango 364–1684, centro 1024).
- **Vídeo**: HEVC Annex-B por UDP, reensamblado y decodificado con FFmpeg (D3D11VA en Windows con caída a software).
- **Aterrizaje**: el Neo 1 no desciende con el comando de aterrizaje automático, así que Cometa mantiene throttle mínimo hasta 2 s de OSD con motores parados o cancelación por gas armado. No es una orden de aterrizaje del dron. Solo se ofrece con OSD que indique motores o en aire.

**Seguridad**: SEGURO arranca siempre activo, la interfaz bloquea el despegue por GPS, batería y enlace, y el motor aplica los failsafes (enlace, batería, geocerca), que solo se han comprobado en banco simulado, no en vuelo. Detalle y límites en [primer-vuelo.md](primer-vuelo.md).

**Sin verificar con el dron**:

- ATERRIZAR YA (FORCE_LANDING; ver también `neo.rs:716`): no se ha probado en vuelo con el dron real.
- El arranque en frío (conmutación Wi-Fi WLM desde modo SDR) está implementado pero no se ha probado con el dron real.
- Los failsafes se han comprobado solo en el banco simulado (`--firefight`) y en tests de loopback, no en vuelo.

**Tests**: 35 unitarios en `neo.rs`, 5 casos del banco `--firefight`, y tests de integración `e2e_loopback`, `real_captures` y `video_reassembly`.

## Puertos serie: una sola puerta

Todo puerto serie se abre con `cometa_core::ports::abrir` (`crates/core/src/ports.rs`), que antes de abrir busca el VID:PID USB del puerto. Un test de fuente (`crates/core/tests/serial_gate.rs`) falla si aparece otra apertura fuera de esa puerta, del driver MSP sin cablear y del futuro banco USB.

**Por qué.** El VCP USB de una controladora Betaflight es su puerto MSP. Un byte `R` (0x52) seguido de 100 ms de silencio la reinicia al bootloader (DFU), salvo que llegue otro byte antes. Un `#` (0x23) seguido de 100 ms de silencio la mete en el CLI. Una trama CRSF lleva esos bytes, y basta con que la sesión se cierre justo después. Por eso:

- El VCP de una controladora (STM32 `0483:5740`, AT32 `2e3c:5740`, GD32 `28e9:018a` y los demás que lista el Configurator de Betaflight) **no se abre nunca**, ni aunque lo elijas en el selector CRSF.
- Los puentes USB-serie (CP210x, CH34x, FTDI, PL2303, USB del ESP32), que usan los módulos ELRS y los GPS, solo se abren si eliges tú ese puerto en el selector CRSF. **Buscar receptor** no los sondea, y un nombre guardado no cuenta como elección, porque Windows renumera los COM. Por eso un receptor GNSS detrás de uno de esos puentes ya no se usa como posición del piloto; los que tienen USB propio (u-blox, Septentrio, NovAtel) siguen funcionando.
- Al abrir, DTR y RTS quedan a falso: los módulos ELRS con ESP32 se reinician con esas líneas.

## ELRS / CRSF

Cometa agrupa la entrada de radio y la de vídeo en **F1 → BETAFPV**. El [perfil Meteor75 Pro P1](field-preview.md#vídeo-y-mando-por-separado) es experimental. Un conector de mantenimiento USB no garantiza una interfaz CRSF. La aplicación tampoco obtiene vídeo de la radio.

- El driver serie espera una interfaz CRSF compatible. Elige el puerto explícitamente cuando hay varios. La conexión arranca en **SEGURO**, aunque ajustes antiguos pidan lo contrario.
- Se aceptan tramas entrantes válidas de actitud, batería, GPS y estadísticas de enlace. El eco de los canales de salida, los paquetes truncados y el ruido no acreditan telemetría.
- Los datos de actitud, GPS y batería caducan por separado. Las estadísticas del módulo no renuevan los datos de la aeronave. Sin actitud reciente se oculta el horizonte. La altitud GPS se identifica como **ALT GPS** y no se usa como altura relativa de despegue.
- El paso inicial a control requiere confirmación, estadísticas recientes con calidad de enlace positiva, telemetría de la controladora, mando presente, gas al mínimo y el resto de ejes centrados. Si cambia o desaparece el mando hay que volver a confirmar.
- **Iniciar subida** habilita el ajuste manual con el gas aún al mínimo. Requiere confirmación reciente de armado de la controladora, el mismo mando y ambas palancas centradas. Arriba aumenta el gas hasta 20 puntos porcentuales por segundo y abajo lo reduce hasta 35. El centro conserva el porcentaje, sin mantener la altura. **Gas al soltar** se aplica solo a Betaflight por MSP.
- Bajar la palanca de gas del todo bloquea el gas al mínimo. **Gas mínimo** (L/F) conserva las comprobaciones de armado, enlace Live, gas mínimo y demás ejes centrados. Para volver a regular el gas hay que centrar ambas palancas y pulsar **Iniciar subida**. No hay despegue, aterrizaje ni retorno automáticos.
- Betaflight indica desarmado con un asterisco al final del modo de vuelo (trama `0x21`). Tras una confirmación de armado, dos avisos recientes y distintos de desarmado devuelven el canal ARM a bajo y el gas al mínimo. Si el armado inicial se rechaza, se aplica una espera de 1,5 s. Se requiere una nueva confirmación. El silencio por sí solo no cuenta como desarmado. Si el módulo deja de responder, se conserva la protección por pérdida del enlace.
- Las pruebas de `drivers/crsf.rs` y `tests/crsf_sim.rs` usan datos locales y un módulo simulado. No validan el módulo, receptor, firmware o configuración del aparato real.
- **Micro TX 2,4 GHz 1 W por USB (Direct USB, sin emisora).** El módulo BetaFPV (ESP32, ExpressLRS 3.3.0 de fábrica; actualizado a 4.1.0 porque el receptor del Meteor75 Pro P1 lleva 4.0.0 y 3.x y 4.x no enlazan entre sí) acepta CRSF en vivo por su USB-C con el DIP en posición de flasheo (1–2 ON, 3–7 OFF), que lleva el puente USB al UART0 del ESP32. En su WebUI de ExpressLRS (`http://10.0.0.1/hardware.html`): CRSF RX = 3, TX = 1, «Enable Backpack» desmarcado y los pines RX/TX del backpack **vacíos** (si se quedan en 3/1, el firmware sigue abriendo ahí el UART del backpack). El puerto es un CP2102 clásico (`10c4:ea60`, `/dev/cu.usbserial-0001` en macOS). Probado en esta unidad el 2026-12-18: a 921 600 y a 115 200 baudios el módulo responde con su sincronismo CRSF (0x3A, 250 Hz); a 400 000 no, porque el CP2102 no genera ese valor (lo convierte en 460 800). Abrir el puerto reinicia el ESP32 (DTR/RTS) y la primera trama llega a los ~4 s; sin receptor enlazado ExpressLRS 3.x solo manda ese sincronismo, sin estadísticas de radio (0x14). Alimentado por USB, mantener 25–50 mW. En Cometa se elige en **F1 → BETAFPV → Micro TX ELRS** (921k por defecto) y la sesión arranca en **SEGURO**, con todos los AUX abajo (ANGLE en el Meteor75). Para pasar a **Live** y poder armar hacen falta receptor enlazado y telemetría de la controladora (`feature TELEMETRY` en el Meteor75). Con TELEM RATIO 1:64 la telemetría llega demasiado despacio y Cometa avisa «telemetría lenta»; con **1:4** (probado el 2026-12-18) llegan actitud, batería y modo de vuelo. Para volver a la emisora: `http://10.0.0.1/reset?hardware` (CRSF 13/13, backpack 3/1 y activado) y DIP 3–4 ON, resto OFF.

**Conectar dron** o **F1** abre el selector sin iniciar Bluetooth. En **BETAFPV** comprueba el puerto que figura en la opción. Si aparecen varios candidatos, selecciona el del Micro TX. Una controladora conectada por USB corresponde al banco Betaflight.

Si el Micro TX muestra «ExpressLRS TX» y «10.0.0.1», revisa el [modo Wi-Fi de ExpressLRS](https://www.expresslrs.org/quick-start/transmitters/firmware-version/). En banco, sin hélices, reinicia el módulo y pulsa **Reconectar** cuando aparezca el puerto. Cometa conserva el vídeo y distingue entre ausencia de respuesta, datos que no reconoce y pérdida de una conexión anterior. La imagen HDMI no confirma el enlace de radio.

## Capturadora HDMI (vídeo externo)

**F1 → BETAFPV** o **F7 → Enlaces**. En Windows se actualiza en segundo plano mientras el equipo está inactivo. Pulsa **Buscar** para repetir la detección. **Laboratorio** muestra los tiempos de apertura y de presentación de fotogramas. Al elegir BETAFPV, se abre una única capturadora reconocible. Si hay varias, elige una y pulsa **Abrir vídeo**. Una cámara integrada por sí sola no inicia la captura. DirectShow se enumera mediante la biblioteca de FFmpeg de Windows. Si la lista está vacía, puede probarse el nombre de dispositivo que muestra Windows.

En macOS, el ayudante FFmpeg 9.1 empaquetado enumera las fuentes AVFoundation. El selector separa el nombre visible de los datos de identificación y excluye audio y pantallas. La aplicación comprueba de nuevo la fuente al abrir y al reconectar. Una cámara ausente o con identificadores distintos exige volver a elegir. Si la biblioteca ignora la opción de identidad, se descarta la entrada. Para comprobar solo la enumeración se puede ejecutar `cargo test --locked -p cometa-core --lib enumerate_avfoundation_without_opening_a_camera -- --ignored --nocapture`. El resultado muestra recuentos sin nombres ni números de serie.

Una apertura que falla durante el sondeo libera el contexto de vídeo. El límite de cuatro segundos por perfil durante la apertura y la interrupción de lectura dependen de que el controlador atienda la petición de cancelación. La interfaz puede cerrarse sin esperar a una llamada nativa bloqueada.

Se negocia 1080p o 720p a 60, 59,94, 50, 30 o 29,97 fps antes de intentar los valores nativos del controlador. El panel muestra los fotogramas recibidos, la resolución y la frecuencia de presentación. Los reintentos de apertura y lectura se ejecutan fuera de la interfaz. La ruta de captura admite imagen, HUD, foto, análisis local y [grabación doble](field-preview.md#hud-y-grabación-doble). El controlador de radio funciona por separado.

Las pruebas convierten fotogramas YUYV, NV12, YUV420P y BGR con distintas resoluciones. Falta medir la cadena completa con una capturadora y un receptor reales. La cadencia observada no mide la latencia.

## Betaflight (MSP) — banco USB (solo lectura) y driver de vuelo

En **CONEXIÓN › Betaflight** vive el **banco USB** (`crates/core/src/bench/` y `crates/cometa/src/banco.rs`), pensado para comprobar una controladora por USB sin riesgo antes de volar.

- **Solo lectura estricto**: `bench/link.rs` filtra cada petición saliente contra una lista blanca constante de comandos MSP GET (`API_VERSION`, `FC_VARIANT`, `FC_VERSION`, `BOARD_INFO`, `BUILD_INFO`, `UID`, `STATUS`/`STATUS_EX`, `RAW_IMU`, `ATTITUDE`, `ALTITUDE`, `ANALOG`, `BATTERY_STATE`, `BATTERY_CONFIG`, `RC`, `MOTOR`, `MOTOR_TELEMETRY`, `SENSOR_CONFIG`, `SENSOR_ALIGNMENT`, `FEATURE_CONFIG`, `CF_SERIAL_CONFIG`, `MSP2_COMMON_SERIAL_CONFIG`, `RX_CONFIG`, `FAILSAFE_CONFIG`, `MODE_RANGES`, `BOXIDS`, `BOXNAMES`, `DATAFLASH_SUMMARY`, `NAME`, `ARMING_CONFIG`). Cualquier otro identificador —incluidos los setters `200–255`, `MSP_SET_*`, `MSP_REBOOT` (68), `MSP_DATAFLASH_ERASE` (72), `MSP_SET_ARMING_DISABLED` (99), `MSP_SET_RAW_RC` (200), `MSP_ACC_CALIBRATION` (205), `MSP_SET_MOTOR` (214) y `MSP_EEPROM_WRITE` (250)— se rechaza antes de llegar al puerto. No entra en CLI ni bloquea el armado: hay que quitar las hélices antes de conectar una batería.
- **Puerto y privacidad**: enumerar puertos no abre ninguno; el único `serialport::new` del banco está en `crates/core/src/bench/link.rs` y solo se llama al pulsar **CONECTAR**. Identifica VCP conocidos (`0483:5740`, GD32, AT32), tolera desconexión/reconexión y solo conserva hashes cortos (enmascarados) del UID de la MCU y del número de serie USB, tanto en pantalla como en los informes Markdown/JSON.
- **Decoders y comprobaciones**: `bench/proto.rs` sigue los layouts reales de Betaflight 4.5.3 (`msp.c` / `runtime_config.h`, con tabla de banderas por recuento y versión de API 1.46 y 1.49) y sustituye a los decoders antiguos de `drivers/betaflight.rs`. `bench/checks.rs` evalúa las reglas B01–B12 y B15–B22 frente al perfil esperado del Meteor75 Pro P1 / HD.
- **Convivencia**: el banco solo abre sin sesión de vuelo activa, se cierra si se inicia una, y bloquea los botones de vuelo del mando mientras está abierto o conectado. Ver la lista de comprobación física en [banco-usb.md](banco-usb.md).

El driver de vuelo antiguo sigue en `crates/core/src/drivers/betaflight.rs`, pero la app no lo instancia:

- **Enlace**: USB serie a 115 200 baudios.
- **Protocolo**: MSP. Handshake `API_VERSION` → `FC_VARIANT` → `FC_VERSION`, con v2 y caída a v1.
- **Lazo**: tick de 50 ms (sticks a 20 Hz) con sondeo de telemetría en turnos de 5, y vigilancia de 500 ms.
- **Armado**: canal AUX índice 4 a 1900 µs (1000 µs para desarmar), con espera de 300 ms por confirmación en STATUS y 3 reintentos. Método de sesión `msp`.
- **Gates de despegue**: SEGURO, telemetría fresca, batería y GPS (mínimo de satélites acotado a 6).
- **Capacidades**: telemetría, sticks y comandos.
- **Tests**: 12: 4 contra un FC simulado por UDP (`MockFc`), 7 de decoders, mapeo de sticks, capacidades y watchdog sin FC, y `never_disarms_while_flying`.

## MAVLink (ArduPilot / PX4)

La interfaz abre una sesión UDP mediante `ConnectKind::Mavlink`. La sesión de la app arranca en **SEGURO**. Recibe telemetría y conserva el intercambio de mensajes de presencia. Mientras dure SEGURO, el transmisor bloquea las órdenes de armado y los ejes del mando; el desarmado nunca se bloquea y el aterrizaje solo pide motores en marcha. SEGURO se quita solo con un perfil DroneBridge (`udpout:<ip>:14550`) o SITL, telemetría de vehículo fresca y la capacidad de sticks. El enlace con telemetría fresca basta para dar la autoridad de control: no depende de SEGURO. Tras 0,25 s de neutro los ejes salen como `MANUAL_CONTROL`, y armar y despegar son órdenes explícitas. Una orden de aterrizar o desarmar sustituye a la operación en curso (por ejemplo, una subida de misión) y se reenvía cada segundo, hasta 5 envíos, hasta que el autopiloto la acepta o la telemetría la confirma. Un rechazo se muestra al piloto, y si el enlace se pierde un momento la orden espera hasta 10 s a que vuelva. Perder el mando no cancela la orden. El aterrizaje por batería o geocerca silencia los ejes; si el autopiloto lo rechaza o no lo confirma, los ejes vuelven tras otros 0,25 s de neutro. La transferencia de misiones tiene sus propias comprobaciones y requiere que el vehículo esté en tierra y desarmado.

La subida de misión envía antes del primer waypoint un `DO_CHANGE_SPEED` con la velocidad de crucero del plan. En ArduPilot (según el `autopilot` del HEARTBEAT) antepone además el elemento 0 de casa, que el autopiloto sobrescribe, y desplaza el resto; en PX4 no hay elemento de casa. `MISSION_COUNT` y las peticiones `seq` cuentan esos elementos, y la respuesta a la interfaz sigue contando solo los waypoints del plan. La altura de retorno, el rumbo de rejilla y el margen de despeje del plan no se envían al autopiloto.

Las [pruebas locales](SITL.md) usan un vehículo simulado. Queda pendiente validar la integración con ArduPilot SITL y con hardware. El vídeo externo se gestiona por separado.

## Validación pendiente

Las pruebas con hardware del DJI Neo se hicieron en tierra. El perfil ELRS se probó en banco, sin hélices, el 2026-12-18 con un Micro TX 1 W y un Meteor75 Pro P1 (enlace, telemetría y armado); falta validarlo en vuelo, con pérdida de enlace incluida. En CRSF, L/F exigen control armado, etapa Live, gas mínimo y resto de ejes centrados; `land_hold` bloquea el gas al mínimo hasta que el piloto centra los mandos y pulsa «Iniciar subida», y nunca consulta un bit de motor. Consulta las [limitaciones de la prueba de banco](field-preview.md#vídeo-y-mando-por-separado) y el [historial de cambios](../CHANGELOG.md).
