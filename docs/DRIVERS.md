# Drivers

Qué drones y enlaces sabe manejar Cometa, en qué estado está cada uno y cómo encaja un driver en el controlador. Se indica qué falta por probar con hardware real.

[Portada en castellano](../README.es.md) · [English compatibility guide](COMPATIBILITY.md) · [Pruebas simuladas](SITL.md) · [Arquitectura](arquitectura.md)

## Estado de un vistazo

| Driver | Enlace | Estado | Conectable desde la app |
|---|---|---|---|
| DJI Neo (primera generación) | Wi-Fi + UDP (BLE para emparejar) | Compatible y probado con hardware en tierra | Sí (CONEXIÓN › DJI Neo) |
| ELRS / CRSF | Interfaz serie CRSF | Módulo simulado, pendiente de hardware | Sí (F1 → BETAFPV) |
| Capturadora HDMI | Dispositivo de vídeo de Windows | Conversión de imagen y negociación simulada, pendiente de hardware | Sí (F1 → BETAFPV y F6 → Enlaces) |
| FPV con Betaflight (MSP), incluidos modelos BETAFPV con ese firmware | USB serie | En desarrollo. Banco USB de solo lectura completo (estado, sensores, ejes, configuración, caja negra), probado contra capturas y mock; pendiente de hardware. Driver de vuelo probado en simulación | Banco USB en CONEXIÓN › Betaflight (vuelo: aún no) |
| MAVLink (ArduPilot / PX4) | UDP | En desarrollo. Driver probado con un vehículo simulado en proceso | Aún no |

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

El controlador (`crates/cometa/src/controller.rs`) elige el camino según `ConnectKind`, que hoy solo tiene cuatro variantes: BLE, Wi-Fi, UDP y CRSF.

- **DJI Neo**: el controlador abre la sesión del motor del Neo directamente (`drivers/neo.rs`), con reintento en frío (2 reintentos, 2 s de pausa). El tipo `NeoDriver` existe, pero la app no pasa por él.
- **ELRS / CRSF**. `start_crsf_session` interrumpe la sesión anterior e inicia el driver en modo SEGURO. Los datos válidos del módulo y la controladora se procesan por separado.
- **Betaflight y MAVLink**: no hay variante de `ConnectKind`, ni indicador de línea de órdenes, ni ruta en el controlador. Los ajustes `betaflight_serial` y `mavlink_endpoint` existen en `settings.json` (se cargan y se guardan en `settings.rs`), pero ningún driver ni pantalla los usa.
- La barra superior identifica la sesión activa. Muestra DEMO en sesiones simuladas, ELRS para CRSF y el driver correspondiente para BLE, Wi-Fi, UDP, MSP y MAVLink. Sin sesión muestra SIN DRON.

Para añadir un driver nuevo: implementar `DroneDriver` y `DriverSession`, añadir una variante a `ConnectKind`, una rama en el controlador y un panel en CONEXIÓN. Los gates de despegue de la UI (`format.rs`) saltan las comprobaciones de home y GPS cuando el método es `msp` o `mavlink`.

## DJI Neo

Es el único driver verificado con el dron real.

**Capacidades declaradas**: todas (telemetría, sticks, comandos, vídeo, RTH, gimbal, grabación). Declaradas no significa validadas en vuelo libre; ver [primer-vuelo.md](primer-vuelo.md).

**Protocolo**:

- **Emparejado por BLE** (QuickConnect): servicio GATT `0xFFF0`, notificación en `0xFFF4`, escritura en `0xFFF5`. El dron devuelve SSID, clave y BSSID del AP oculto. En Windows va por WinRT propio (MTU negociada hasta 510); en macOS y Linux, por `btleplug`.
- **Wi-Fi**: AP oculto de red 192.168.2.x. En Windows se gestiona con `netsh wlan` (perfil sin administrador, pausa y restaura los perfiles automáticos). En macOS, `networksetup`. En Linux no hay Wi-Fi automático: hay que usar `--no-wifi`.
- **Transporte**: SWUDP, UDP contra 192.168.2.1:9003 con cabecera de 8 bytes y retransmisión propia. Encima van tramas DUML v1 (SOF `0x55`, CRC-8 y CRC-16).
- **Sesión**: HELLO, INIT de 8 tramas, serial del dron y enganche WLM. Después, un lazo con ACK a ~30 Hz, keepalive a 2 Hz, presencia a 5 Hz y sticks a 20 Hz (canales de 11 bits, rango 364–1684, centro 1024).
- **Vídeo**: HEVC Annex-B por UDP, reensamblado y decodificado con FFmpeg (D3D11VA en Windows con caída a software).
- **Aterrizaje**: el Neo 1 no desciende con el comando de aterrizaje automático, así que Cometa mantiene throttle mínimo (hasta 15 s). No es una orden de aterrizaje del dron.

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
- La interfaz distingue el estado de control de los datos medidos. **Gas mínimo** (L) mantiene el gas al mínimo hasta cerrar la sesión. No hay aterrizaje automático, despegue, geocerca, gimbal, retorno ni grabación de vídeo en este driver.
- Las pruebas de `drivers/crsf.rs` y `tests/crsf_sim.rs` usan datos locales y un módulo simulado. No validan el módulo, receptor, firmware o configuración del aparato real.

## Capturadora HDMI (vídeo externo)

**F1 → BETAFPV** o **F6 → Enlaces**. En Windows se actualiza en segundo plano mientras el equipo está inactivo. Pulsa **Buscar** para repetir la detección. **Laboratorio** muestra los tiempos de apertura y de presentación de fotogramas. Una coincidencia única de nombre puede sugerirse, pero la captura requiere pulsar **Abrir vídeo externo**. DirectShow se enumera mediante la biblioteca de FFmpeg de Windows. Si la lista está vacía, puede probarse el nombre de dispositivo que muestra Windows.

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

## MAVLink (ArduPilot / PX4) — no cableado a la UI

El driver existe (`drivers/mavlink.rs`), pero la ficha de CONEXIÓN dice «En desarrollo» y no hay camino para conectarlo: ni variante en el controlador, ni indicador de línea de órdenes. El ajuste `mavlink_endpoint` (`udpin:127.0.0.1:14550` por defecto) no lo lee nadie.

- **Enlace**: UDP, endpoint configurable en el driver.
- **Lazo**: tick de 50 ms; HEARTBEAT de la estación a 1 Hz, solo con el enlace vivo; `MANUAL_CONTROL` con intervalo mínimo de 50 ms (hasta ~20 Hz; el comentario del código dice ~10 Hz y está desfasado); enlace perdido a los 4 s sin telemetría; espera de `COMMAND_ACK` de 3 s.
- **Comandos**: ARM siempre envía `param2 = 21196` (salta las comprobaciones previas del piloto automático); aterrizar es `MAV_CMD_NAV_LAND` en la posición actual. Desarmar no es alcanzable desde las acciones de la UI.
- **Pendiente antes de exponerlo**: el motor envía `MANUAL_CONTROL` aunque SEGURO esté activo (hoy es latente porque el driver no se conecta); `target_system` está fijado a 1.
- **Capacidades**: telemetría, sticks y comandos.
- **Tests**: 5: 3 contra un vehículo simulado por UDP (telemetría, ida y vuelta de COMMAND_ACK, parada con streaming), uno sin vehículo (`fly()` es false) y uno de etiquetas de modo. No hay ejecución contra ArduPilot SITL en el repo; la guía de [SITL.md](SITL.md) describe una ruta que la app aún no puede recorrer.

## Hoja de ruta

Betaflight y MAVLink en la interfaz son una fase planificada, no una promesa de fecha. El orden previsto:

1. Pruebas en banco con hardware real (controladora de vuelo por USB con las hélices quitadas; ArduPilot SITL), antes de tocar la UI.
2. Corregir lo anotado arriba: SEGURO y ganancia en las sesiones que no son del Neo, y el comportamiento de `MANUAL_CONTROL` en SEGURO.
3. Cablear `ConnectKind`, el controlador y el panel de CONEXIÓN, y solo entonces retirar el «En desarrollo».
4. Verificar ELRS con un módulo real antes de llamarlo verificado.

Las pruebas con hardware del DJI Neo se hicieron en tierra. El perfil ELRS aún no se ha probado con un módulo real. Consulta las [limitaciones de la prueba de banco](field-preview.md#vídeo-y-mando-por-separado) y el [historial de cambios](../CHANGELOG.md).
