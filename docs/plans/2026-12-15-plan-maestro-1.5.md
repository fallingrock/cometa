# Cometa 1.5–1.7 · Plan maestro de campo y producto (final)

**15 de diciembre de 2026 · Base publicada: Cometa 1.4.0 · Revisión hostil: `cursor/grok-4.7`**

## 0. Veredicto de la revisión hostil y tesis final

El primer borrador fue **rechazado como plan de ejecución** (seguridad 5/10, claridad 6/10, viabilidad 4/10, producto 5/10, pruebas 5/10). La tesis de fondo se mantiene: **primero el parche de campo, después las features, y nada nuevo mueve el dron**. El borrador corregido aplica todas las críticas P0/P1/P2 de Grok; este documento es la versión final.

**Orden irreversible:**

1. **Corte 0 (1.4.1): parche de campo.** Corrige control, aterrizaje/SEGURO, Wi-Fi/BLE, altitud, captura bloqueada y diagnóstico F3. Sin fecha artificial de 14 días.
2. **Después, features por olas:** captura + meteorología → ADS-B local → ENAIRE/prevuelo → emisión → voz → valla MAVLink/WHIP-SRT.
3. **Piloto automático real bloqueado.** Ninguna feature recibe el controlador ni un camino a `neo.rs`, `mavlink.rs` o `sticks.rs` que mueva el aparato. IA, voz, zonas, tráfico y tiempo son información de solo lectura.

**Reglas duras (testeables):**

- Mando y teclado se eligen explícitamente. Un mando presente y quieto no inhibe WASD si se eligió Teclado.
- **Fuente de control solo cambia en tierra, desarmado y con 0,25 s de neutro.** Desconectar el mando en vuelo pone neutro y lo anuncia; **no conmuta a teclado**. Con Teclado elegido, Y/B/Vista no despegan ni aterrizan.
- **SEGURO no es un interruptor de descensos:** con OSD positivo de motores, batería, geocerca y pérdida de enlace (>8 s) arman descenso aunque SEGURO esté puesto; SEGURO sigue sin enviar sticks de piloto. Un OSD ausente no cancela un descenso ya armado; solo lo cancela un OSD positivo de motores parados durante 2 s o el gas de cancelación del modo activo. **CRSF no tiene bit de motor**: L/F exigen control armado, stage Live, gas al mínimo y resto de ejes centrados; `land_hold` se cancela al desarmar o al confirmar neutro 0,25 s. Prohibido usar `motors_running()` como puerta CRSF.
- Datos externos (tiempo, ADS-B, ENAIRE, voz) jamás son órdenes de vuelo. Si falta o no es comparable: «sin datos», no un OK inventado.
- Red opt-in por servicio; coordenadas redondeadas; avisos de privacidad; ningún secreto en `settings.json`, logs, diagnósticos, argv ni capturas. Para FFmpeg, secretos por pipe/relay local, nunca en la URL de argv.
- Prohibido «cumple», «libre», «seguro», «anticolisión» o «autorización». Textos legales revisados por una persona y en los siete idiomas.
- Una estable por corte; parche = solo correcciones/empaquetado; `alpha/beta/rc` no los instala el actualizador. Si cambian DLL de FFmpeg, el canal de actualización es ZIP/instalador, **no el `cometa.exe` suelto**.
- **Cualquier cambio que toque el vuelo** demuestra con tests que no envía `MANUAL_CONTROL` ni arma/despega por accidente.

## 1. Estado de partida: lo que hay que arreglar antes

La revisión del código y los 12 informes dejan cuatro verdades incómodas:

1. **Vuelo manual con agujeros reales:** un XInput presente inhibe el teclado aunque esté quieto; `can_land()` deja L/F en tierra; SEGURO y descensos tienen semántica distinta en Neo/CRSF/MAVLink; el ACK de despegue no comprueba `f.seq` ni ventana; Mac no restaura Wi-Fi y Mac/Windows dan por bueno `192.168.2.x` sin mirar SSID/BSSID; `networksetup -setairportnetwork` recibe la PSK en argv; BLE Windows solo prueba `DJI FLY` y Mac también `DJI Fly`.
2. **Altitud rota como contrato:** Neo = relativa al despegue; MAVLink = `relative_alt` sobre home (se tira el AMSL); CRSF = `altitud_gps − 1000` (MSL o elipsoide según GPS). No se unifica en un solo número en 1.4.1: se etiqueta con referencia (`RelativeTakeoff`, `RelativeHome`, `Amsl`, `Ellipsoid`, `Unknown`) y la geocerca no cambia de datum; CSV viejos se leen como `Unknown`.
3. **Captura actual bloqueada en macOS 9.1:** el callback y `EAGAIN`/corte ya existen en Rust (`capture/stream.rs`), pero el demuxer `avfoundation` 9.1 no consulta el callback en la primera lectura; `stop()` solo hace `join` si el hilo ya terminó. El aparato real es MacroSilicon **MS2109 USB 2.0** (AVFoundation ve `420v`/`yuvs`, no MJPEG; pedir `mjpeg` por `pixel_format` falla). Un MS2109 a 1080p60 `420v` ~1,5 Gbit/s no cabe en USB 2.0; el objetivo medido es MJPEG 1080p30/720p30 en Windows o NV12 decodificado de la carga comprimida en Mac; si negociar da `uyvy422` 1080p, se rechaza y baja de modo.
4. **Promesas que superan al código:** `stream.rs` es solo ensayo; ENAIRE no entra en prevuelo/subida; el asistente no ejecuta herramientas; `sensor_link` y descarga de medios del Neo no tienen uso; **los modos 3 y 4 no existen en Ajustes** (solo 1 y 2; el bug de modo 4 queda fuera de 1.4.1). El informe del 15-dic sin traza de control exige cronología real en F3.

## 2. Corte 0 · 1.4.1, parche de campo (sin fecha de 14 días)

**Reparto:** una persona dueña de `app.rs`/cabina/`format.rs`/`neo.rs` (P0.1, P0.2, P0.6 en orden); otra de enlace/vídeo/FFmpeg (P0.3, P0.5); P0.4 altitud se fusiona cuando el tipo esté congelado y con revisión cruzada. Nadie toca la cabina el mismo día en dos ramas. `app.rs`/`neo.rs` tienen un solo dueño por tramo.

| Paquete | Trabajo corregido | Aceptación mínima | Días |
|---|---|---|---:|
| P0.1 Fuente de mando | Selector **Mando / Teclado** en F5 y cabina; cambio solo en tierra y desarmado con 0,25 s neutro; estado en cabina y F3; sin fallback automático en vuelo; con Teclado elegido Y/B/Vista no despegan | XInput presente y quieto + Teclado elegido ⇒ salen ejes WASD al Neo y Y no despega; mando desconectado en vuelo ⇒ neutro y aviso, sin cambio de fuente; Legion con mando integrado presente | 4–6 |
| P0.2 Aterrizaje/SEGURO/ACK | Semántica por driver del bloque de reglas; `can_land` Neo/MAVLink exige motores o «en aire»; CRSF exige armado+Live+gas mínimo+ejes centrados; `land_hold` se limpia al desarmar/neutro; **solo modos 1 y 2**; ACK de despegue por `f.seq` + pending `AUTO_FLY` + código 0 + <150 ms | Tests Neo/CRSF/MAVLink de L/F en tierra, CRSF `Connecting` no envía canales, descensos con SEGURO/OSD ausente/OSD 2 s parado, ACK con `f.seq` ajeno/tardío no cierra despegue; motores en OSD como prueba independiente | 4–6 |
| P0.3 Wi-Fi/BLE | En Mac y Windows validar SSID asociado + BSSID contra `WifiCredentials` (si falta mac, pedir re-empatizar); Mac graba red previa y la restaura al cerrar; no asumir por IP `192.168.2.x`; **PSK nunca en argv** (usar helper/stdin o API del sistema); ambos sistemas prueban `DJI FLY` y `DJI Fly`; reintentos de enlace máx. 2 con techo | Test IP `192.168.2.20` con SSID de casa no abre sesión; Mac restaura red grabada o dice fallo; argv simulado sin PSK; tokens cascada en ambos; sin bucle hasta timeout largo | 3–4 |
| P0.4 Altitud etiquetada | Tipo `Altitude` con referencia; adaptar Neo (`RelativeTakeoff`), MAVLink (`RelativeHome` + conservar AMSL), CRSF (`Ellipsoid`/`Amsl`/`Unknown`); sin convertir geocerca; CSV viejos `Unknown`; HUD/etiquetas | Tests por driver y compatibilidad CSV/últimos vuelos; ninguna feature nueva consume un número sin referencia | 3–4 |
| P0.5 Captura hotfix | Parchear demuxer `avfoundation` de FFmpeg 9.1 para que la primera lectura honre callback/interrupción; `stop()` espera hilo ≤2 s y abandona dispositivo; negociación de formato sin forzar tabla del chip; en Windows `AVFormatContext.video_codec_id=MJPEG` + `rtbufsize` 2 MB; rechazar `uyvy422` 1080p | Abrir sin señal vuelve ≤4 s (parche) y cerrar devuelve ≤2 s; reabrir dispositivo; MS2109 Mac/Windows con y sin HDMI; diagnóstico guarda modo negociado; USB 2.0 no promete 1080p60 sin comprimir; el hueco de 4 s del MP4 es feature 3, no este parche | 3–5 |
| P0.6 Diagnóstico F3 y red | Cronología de entrada/envío/sonido (no solo campos sueltos), incluir fuente elegida, altitud con referencia, captura (modo/errores) y red redactada; sin secretos; docs 1.4.1 | `save_diagnostics` con clave, serial, SSID de casa y URL de emisión no contiene ninguno; 7 idiomas; docs_coherence | 2–3 |

**Pruebas de vuelo vs banco:** el vuelo corto de puerta es un hover con Neo: mando integrado quieto, WASD mueve, selector en tierra, aterrizaje con motores reales, vuelta a Wi-Fi de casa. Descensos de batería/geocerca/enlace, ACK y modos CRSF se prueban con telemetría grabada/inyectada y hélices quietas, no en el primer vuelo. **Modos 3 y 4, 4K, palabra de activación, audio en directo y valla MAVLink quedan fuera de 1.4.1.**

**Puerta 1.4.1:** formato+clippy+tests workspace/núcleo sin FFmpeg/verify.sh; build Windows Legion; pruebas de hardware anteriores; upgrade **1.4.0 → 1.4.1 → 1.4.0** con el artefacto que cambia (app Mac y ZIP/instalador Windows si cambia DLL), conservando perfil y modelos; **ningún test de vuelo/bench falla**. Calendario realista: **15–20 días de una persona**, sin comprometer fecha de release.

## 3. Feature 1 · Meteorología de vuelo (opt-in, ~5 días)

**Promesa:** viento/ráfagas/visibilidad del punto con modelo, edad y límites del aparato; no es permiso ni orden.

- **Datos:** `icon_eu` para viento 10/80/120 m, dirección y racha a 10 m; `ecmwf_ifs` separado solo para visibilidad/código de cielo. Prohibido `best_match` (mezcla modelos; Barcelona 300 m con «despejado»). Fuera del dominio ICON-EU: **«sin datos», sin fallback**. `wind_speed_unit=ms`, `timezone=auto`, coordenadas redondeadas a 2 decimales (~1 km), 24 h; dos edades si se muestran dos modelos.
- **Módulo:** `core/src/weather.rs` (cliente reqwest existente, parseo estricto, caché `weather.json`), panel en **Ajustes → Seguridad** (sin pestaña nueva), dos líneas en raíl, aviso único en vuelo si parte fresco cruza límite; demo con viento del simulador y sin red. Estados: off por defecto, consultando, fresco <15 min, antiguo 15–60, caducado >60, sin datos, demo. Sin red/caché: «Tiempo sin datos» y no bloquea.
- **Umbrales:** Neo aviso 5/6 m/s (media/ráfaga), límite 8 m/s (DJI); el resto de perfiles o se ata a un ajuste visible o se elimina. Bloqueo de despegue: segundo interruptor **off por defecto**; batería/enlace/GPS siguen ganando. Sin sonido nuevo, sin RTH, sin autopilot.
- **Licencia/privacidad/claves:** Open-Meteo gratuito es **no comercial** (10.000/día, CC BY 4.0 en los datos; **el servidor es AGPL-3, no los datos**). Clave comercial en **fichero local de claves por usuario** (patrón asistente), nunca en el repo/binario/argv; o AEMET OpenData (clave del usuario, sin viento 80/120 m, no es plan B de ICON-EU). Atribución «Weather data by Open-Meteo.com»; separar «visibilidad IFS»; avisar de que se envía una posición aproximada. Sin clave no se empaqueta como producto comercial.
- **Tests:** fixtures reales Madrid/Pamplona/Barcelona/Ceuta; 14/15/61 min; ráfaga 5,9/6,0/8,0; JSON hostil/NaN; `weather_now` off = 0 HTTP; demo sin HTTP; 7 idiomas; perfil antiguo; fuera de dominio ICON-EU.

## 4. Feature 2 · Tráfico ADS-B (local o LAN, 10–14 días)

**Promesa:** ver aeronaves cooperantes cerca y recibir aviso informativo; nunca anticolisión ni separación.

- **Fuente:** `readsb`/`tar1090`/dump1090 en **máquina o IP fija de la LAN** elegida por el piloto (no solo loopback; un feeder en Raspberry Pi es caso real), sin redirecciones a internet, 1 s, timeout 1 s, tope 2 MB/2.000 aviones. Sin receptor: «receptor ausente», no «cielo vacío».
- **Nube opcional:** `adsb.lol` solo tras revisión de licencia (ODbL con atribución; 500 peticiones/día por IP ≈ 2 h a 15 s; centro 0,1°, `Retry-After`; icono distinto y **sin pitido**). **No integrar** OpenSky (su texto prohíbe uso operativo sin licencia escrita), adsb.fi (personal/no comercial) ni airplanes.live (solo feeders). Si el cupo/condiciones cambian, se retira sin romper el mapa.
- **Motor puro `core/src/traffic/`:** parser v2/`aircraft.json`; `seen_pos` 8 s verde, >8 gris, >20 fuera, >60 olvidar; `ground` no pita; MLAT/`alt_baro=="ground"` sin alerta; saltos >2 km/s descartados; límite de velocidad no borra un avión rápido, solo se muestra con cautela. **No alertar si el datum de altitud no coincide**: baro/presión sin QNH, geométrica/elipsoide y MSL no se comparan sin geoide (España ~50 m); sin comparación: «?» y «sin aviso sonoro». Tráfico en tierra excluido de atención/cerca.
- **Bandas:** información 15 km sin sonido; atención ≤1.500 m (o aproximación ≤800 m en 45 s) con vertical comparable ±300 m; cerca ≤500 m y ±120 m, edad ≤5 s, fuente local. Histéresis 1.500→1.800 y 500→650 m; un pitido global cada 15 s; prioridad por debajo de «sin enlace».
- **UI:** chevrón/callsign/altura/diferencia/edad en Mapa y Estudio (después de ENAIRE, debajo de marcas vivas), ficha al cursor, lista accesible, minimapa solo contador/3 símbolos sin cambiar escala; 40 iconos máx.; frase fija «Aviso informativo. No es anticolisión ni servicio U-space. Si no aparece un avión, no significa que el cielo esté vacío». Apagado por defecto; nada en CSV/PDF/GeoJSON/F3; **ningún comando al dron**.
- **Tests:** fixtures Madrid/Soria y `aircraft.json`; cruce de rumbos; alturas incomparables; `seen` 9/21 s; ground/MLAT; 50 blancos = 1 sonido; cursor histórico no cuenta; demo sin socket; URL no LAN-loopback rechazada; 7 idiomas/chino/contraste.

## 5. Feature 3 · Captura HDMI v2 (fase A 8–11 días; fase B 10–14 días)

**Promesa:** capturadora fiable (abre con señal, no bloquea, graba continua) y opcionalmente PiP con el Neo.

- **Fase A:** `CapturePhase` (Cerrada, Abriendo, Esperando, En vivo, Hueco, Perdida, Hay que elegir); placa en rectángulo de vídeo también con ELRS y menú cerrado; formato negociado visible (NV12 en AVFoundation; MJPEG en Windows; nunca `mjpeg` en `pixel_format` Mac; si `uyvy422` 1080p, rechazar y bajar); escalera 1080p60/50/30, 720p60/50/30 y modo nativo, **sin 4K**; hueco de señal ≤4 s mantiene MP4 abierto con fila `gap` sin recodificar fotograma viejo; tope de grabación 30 fps; aviso de espacio libre <1,9 GB; cierre une hilo; **sin PiP en esta fase**.
- **Fase B (solo tras medir p95 de 1.4.0 en Legion con HEVC+ONNX):** dos `VideoWorker` vivos si hay Neo + capturadora; principal completa, secundaria ≤426×240; intercambio con toque/V **no cambia el fichero abierto**: grabación, foto, Visión y HUD siguen a la fuente con la que se abrió el fichero; el recuadro sin horizonte/altitud; presupuesto p95 UI >33 ms durante 5 s con **histéresis**: primero pausar Visión, luego ocultar recuadro; nunca degradar mando. Si no cabe, no hay recuadro.
- **Hardware real:** MS2109 USB 2.0 entrega `420v` 1080p 60/50/30 y `yuvs` 10/5; YUYV 1080p60 ~1,99 Gbit/s exige USB 3.0; no hardcodear tabla del MS2109; `h264_amf`/`libx264` en Windows y VideoToolbox en Mac deben medirse en la Legion. El formato negociado y el tiempo por frame se registran; no repetir «15× CPU» sin medición propia.
- **Tests:** abrir sin señal ≤4 s (con parche FFmpeg); cerrar/desconectar USB suelta dispositivo; MP4 reproducible tras corte 2 s con `gap`; 720p30 o mensaje pedido/obtenido; 4K no se publica; reconexión no reabre índice antiguo; relojes CRSF/HDMI/Wi-Fi; 7 idiomas; demo no abre cámara; banco real Legion+Mac; `ns`/archivo no mezcla vuelos.
- **Veto:** latencia inventada, audio sin diseñar, cámara abierta tras cerrar, mezcla de vuelos o cajas.

## 6. Feature 4 · ENAIRE + misión MAVLink (3 semanas validación; valla después)

**Promesa:** antes de subir una misión, Cometa revisa el plan contra zonas ENAIRE con geometría real y altitud; nunca afirma cumplimiento legal.

- **Fase 0 (~4 d):** separar anillo original de evaluación y simplificado solo de pintura; aceptar `MultiPolygon`/`GeometryCollection`/agujeros; `uom` M/FT; AGL/AMSL/WGS84; `upper` ausente = ilimitado (no 0); `limitedApplicability`; contar descartados. DEM Terrarium existente (`atlas/dem.rs`, z12 ~30 m; declarar que el recuadro sale hacia AWS; sin teselas = «Sin comprobar», también sin cobertura). Índice espacial + intersección de segmentos en enteros ×10⁷ (no solo puntos), incluyendo RTL/home; margen de borde = dentro.
- **Fase 1 (~6 d):** función pura `assess`; cuatro estados: **Sin comprobar / Revisar / Zona publicada / Capa incompleta** (nunca «Fuera», «libre» ni verde). Chip en cabina, tarjeta al pulsar, colores por capa, edad/capa AIP descargada sin decir «vigente» (sin NOTAM), aviso de prevuelo (bloqueo manual off por defecto), sección en informe y propiedades en GeoJSON sin copiar polígonos ENAIRE. IP nunca produce rojo. Enlaces oficiales AIP UAS/ENAIRE Drones; no servAIS. Posición del dron con datum utilizable; si no, «Sin comprobar».
- **Fase 2 (~4 d):** subida MAVLink con **confirmación explícita en los cuatro estados** (no solo en dos); «Capa incompleta» nunca se lee como cielo despejado. Sello de subida = hash waypoints + capa + DEM; cambiar waypoint lo rompe; solo vehículo desarmado y sesión MAVLink existente; nunca `arm`, `takeoff`, `DO_SET_MODE` ni `MISSION_START`; armado sigue rechazado; **no subir valla en esta entrega**.
- **Fase 3 (después, 2–3 semanas):** la valla necesita un **XML MAVLink cuyo `crc_extra` de `MISSION_COUNT` coincida con el firmware** (hoy 0.21/dialect-ardupilotmega no lleva `mission_type`/`opaque_id`), no «subir versión» a ciegas; probar `MAV_MISSION_TYPE_FENCE` y `MAV_CMD_NAV_FENCE_*` 5000–5004, home `seq 0` solo ArduPilot, PX4/ArduPilot limitados por firmware medido en SITL (no constantes inventadas), ACK+relectura, techo global mínimo, sin agujeros en valla; **matrices SITL ArduPilot y PX4 versión fijada** con corte UDP, `param1` incoherente, >límite, inclusión sin home PX4, relectura, RTL y techo.
- **Tests/aceptación:** MultiPolygon/agujero; extremos fuera y centro dentro; techo 92,1 m con ruta 90/100 m y DEM incierto; `upper` ausente; horario ilegible activo; IP no bloquea; ocultar capa no quita revisión; cursor histórico no es dron; sello de subida; SITL; CRC ZIP malo; 7 idiomas.
- **Veto:** etiqueta verde/legal, bloqueo con dato vencido/IP, subida no revisada sin confirmación o valla sin dialecto+relectura.

## 7. Feature 5 · Emisión real (beta 3–4 semanas)

**Promesa:** salida real opcional; `stream.rs` del ensayo local se conserva intacto (sin sockets).

- **Arquitectura:** hilo/proceso hijo dedicado, cola acotada que descarta fotogramas; nunca comparte hilo con captura/UI/visión/mando; secreto por pipe/relay local, **nunca argv/settings/logs** (FFmpeg con clave en URL no puede ir en argv); stderr filtrado; lista blanca de protocolos; REC independiente; nada de `timeline.jsonl` con GPS.
- **Fases:** **F1 RTMP solo a `127.0.0.1`** sin audio, Mac `h264_videotoolbox` / Windows `h264_amf` o `libx264`, medido el día 1 contra el ZIP real (1–2 semanas); F2 estados/reconexión/confirmación/métricas (1–2 semanas); F3 HUD opcional con `Painter` de REC sin coordenadas/cajas por defecto (4–6 d); **F4 RTMPS público solo si `ffmpeg -protocols` del paquete Mac lista `rtmps`** y con segunda confirmación; FFmpeg Mac actual no tiene `whip`/`srt` ni OpenSSL/libsrt (Secure Transport): para WHIP/SRT recompilar con OpenSSL 3 + libsrt manteniendo VideoToolbox y LGPL, actualizar THIRD-PARTY/hash y repetir captura/HEVC/upgrade. Windows BtbN GPL trae OpenSSL/libsrt/x264/AMF/NVENC/QSV, verificar en el ZIP.
- **Reglas de red/legal:** RTMP claro solo loopback; `.example` solo ensayo; prohibido `file://`, redirecciones a otro host y RTSP a IP pública; una URL con clave nunca va en líneas de comando; la publicación pública exige ruta por interfaz que no sea `192.168.2.0/24` (la mera presencia de esa subred no bloquea si hay otra ruta); no prometer latencia sin medir; **YouTube no es destino hasta diseñar audio AAC**; el HUD y la posición van apagados por defecto; aviso de imagen personal y responsabilidad del piloto.
- **Pruebas:** MediaMTX fijado por SHA-256, YAML de un solo uso, loopback, usuario/clave generados, `overridePublisher:false`, API local; publicar patrón 2 s, comprobar `/v3/paths/get/live` y `bytesReceived`, leer RTSP, cortar y comprobar cierre; grep de clave en stdout/stderr/log vacío; caída 5 s/35 s; Legion con AMF/libx264 + ONNX; p95/CPU; `ffmpeg -protocols` y `-encoders` guardados de ambos paquetes.
- **Veto:** clave en argv/proceso/log/settings, emitir en demo sin confirmar, posición/HUD por defecto, romper ensayo local, o anunciar RTMPS público sin protocolo en el binario.

## 8. Feature 6 (extra) · Copiloto de voz local (2–3 semanas fase usable)

**Promesa:** consultar estado/datos sin soltar el mando; no controla, no despega, no confirma diálogos.

- **Stack:** `whisper-rs 0.16` + `ggml-base-q5_1` (59,7 MB, SHA-256 fijado, descarga opcional; nada en instalador); Metal Mac, CPU AVX2 Windows; Vulkan solo si p95 >1,5 s medido en la Legion; silencio/no voz = cero llamadas al modelo; audio solo RAM, nunca disco; voz del sistema por defecto (0 MB), Piper `es_ES-davefx` opcional con licencia/ficha; falta `NSMicrophoneUsageDescription` macOS y permiso Windows; catálogo de 7 idiomas de interfaz; si el sistema no tiene voz en catalán/chino, cae a texto.
- **Interacción:** **F12 mantener/soltar** (no choca con F8–F11), ventana con foco, cancelable con Esc, tope 8 s; sin palabra de activación; sin botón de mando por defecto (si se reasigna, test de que Y no despega); sin captura con diálogo abierto; overlay «Escuchando» + aviso de asistente, no control aéreo/autorización (AI Act art. 50).
- **Presupuesto de vuelo:** si la voz se anuncia como usable en vuelo, el p95 de CPU/UI en la Legion con motores simulados/vídeo+ONNX es parte del corte, no un spike posterior; si no cabe, voz solo en tierra y nunca se anuncia como «sin soltar el mando».
- **Herramientas (5, solo lectura):** `enaire_zone(at: drone|pilot)`, `weather_now`, `adsb_nearby`, `last_flight`, `settings_snapshot`; JSON Schema `additionalProperties:false`; máx. 2 llamadas por turno en serie; argumentos <64 B; resultado <4 KB saneado; demo `error: demo`; sin anillos ni coordenadas exactas; sin hex ICAO a nube; sin claves/puertos/endpoints. El módulo de herramientas no depende de `neo`/`ble`/`sticks`/`mavlink` ni puede construir `ConfirmAction` (test de crate/fuente, no solo texto).
- **Seguridad/privacidad:** la transcripción no construye `ConfirmAction`; errores por enum; prompt de sistema cubre también resultados de herramientas; al cambiar a proveedor de red se recorta/borra historial con >3 decimales; voz apagada con motores en marcha y alerta crítica/diálogo; frase leída = plantilla traducida, no texto libre del modelo; audio no se guarda; consentimiento explícito clima/ADS-B; transcripciones se borran con LIMPIAR CHAT y no van al informe.
- **Tests:** esquemas, tercer tool call, demo; F12 no mueve ejes; «despega/sí» no crea orden; silencio no inventa; fixtures WAV 7 idiomas; cambio a proveedor red limpia historial; módulo sin símbolos de vuelo; permisos/micrófono ocupado; p95 en Legion si se anuncia en vuelo.

## 9. Hoja de ruta, puertas y esfuerzo (corregida)

Numeración orientativa: una estable por corte y solo si la puerta está verde; no se publica el mismo día que otra.

| Corte | Contenido | Esfuerzo (1 persona) | Puerta de salida |
|---|---|---:|---|
| **0 · 1.4.1** | P0.1–P0.6: fuente de control, aterrizaje/SEGURO, Wi-Fi/BLE, altitud etiquetada, hotfix captura, F3 cronología | 15–20 d | Tests + hardware Legion/Neo/MS2109 + upgrade/rollback por artefacto correcto; hover corto |
| **1 · 1.5.0** | Captura Fase A (sin PiP) + Meteorología opt-in | 13–16 d | Sin red por defecto; banco captura real; FFmpeg parcheado; 7 idiomas |
| **2 · 1.6.0** | ADS-B local/LAN + Captura Fase B (PiP) **solo tras medir p95 Legion** | 18–24 d | Fixtures reales; sin alertas por datum; presupuesto UI con histéresis; si no cabe, no hay PiP |
| **3 · 1.7.0** | ENAIRE geometría/DEM + estados + confirmación de subida (sin valla) | 13–16 d | Evaluación reproducible; SITL básico; sin verde/«fuera»; sello de subida |
| **4 · 1.8.0** | Emisión F1 RTMP local + F2 estados/reconexión + F3 HUD opcional; F4 público solo si el binario tiene RTMPS | 15–20 d | MediaMTX local, secretos fuera de argv/logs, caídas, Legion; `ffmpeg -protocols` guardado |
| **5 · 1.9.0** | Voz F12 + 5 herramientas + voz sistema (fase usable) | 10–15 d | PTT, 7 idiomas, sin control, micrófono/privacidad; p95 en Legion si se anuncia en vuelo |
| **6+ (posterior)** | Dialecto MAVLink CRC + valla FENCE + SITL; WHIP/SRT con FFmpeg Mac recompilado | 20–30 d | Matrices SITL completas y FFmpeg LGPL verificado; sin fecha mientras no pase |

**Paralelismo:** dos personas solo si no comparten archivo caliente en el mismo tramo: dueño de cabina (`app.rs`/`format.rs`/`neo.rs`) y dueño de enlace/vídeo/FFmpeg; mapas/datos en una ola distinta. Antes de cada ola se congelan contratos (`Altitude`, `CapturePhase`, `assess`, herramientas, estados de emisión). P0.4 se fusiona cuando el tipo está congelado.

**Kill criteria:** falla un invariante de vuelo en test/banco/hardware; licencia/condición legal dudosa; no se cumple presupuesto Legion; aparece un secreto en log/proceso/argv/captura; no hay evidencia real del modo negociado o protocolo del paquete. En cualquiera de esos casos se recorta alcance, no seguridad.

## 10. Riesgos principales y mitigación

1. **Regresión de vuelo:** P0.1/P0.2 primero; semántica por driver; tests con OSD inyectado/hélices quietas; revisión hostil de cada diff; el piloto automático sigue bloqueado y un test prohíbe `MANUAL_CONTROL` accidental con MAVLink conectado.
2. **Altitud falsa:** tipo con referencia; sin geoide no se comparan elipsoide/MSL; DEM con incertidumbre visible (SRTM 16 m, z12 ~30 m); tierra no pita.
3. **Licencias y privacidad:** opt-in; claves en fichero local, no repo/binario/argv; atribución visible; textos legales humanos en 7 idiomas; OpenSky/adsb.fi/airplanes.live fuera; ENAIRE sin NOTAM no es «vigente».
4. **FFmpeg/legal/empaquetado:** Mac LGPL con OpenSSL/libsrt solo si se necesita; hash/versión fijados; repetir captura/HEVC/upgrade; Windows BtbN verificado en la Legion; el `cometa.exe` suelto no actualiza DLL.
5. **Rendimiento Legion:** medir p95 de 1.4.0 antes de PiP/emisión/voz; pausar Visión antes que recuadro; nunca degradar mando; `h264_amf`/MJPEG probable pero no supuesto.
6. **Secretos/red:** pipe/relay, stderr filtrado, whitelist de hosts/protocolos, receptor local/LAN, sin SSRF; PSK Wi-Fi fuera de argv; cero secretos en diagnósticos.
7. **Sobrecarga UI:** sin pestañas nuevas en Ajustes (10 ya caben justas a 732 px); Seguridad no acumula tráfico (va en Enlaces); dos líneas máximo en raíl; design tokens/densidad/i18n.
8. **Alcance/calendario:** sin fecha de 14 días; una feature de UI por corte; no meter fence/WHIP/voz junto a feature de interfaz; `sensor_link` y descarga de medios del Neo quedan fuera (muertos); banco Betaflight sigue solo lectura; atribuciones de DEM/ENAIRE en Acerca de al encender cada fuente.

## 11. Puertas de pruebas obligatorias (todas antes de release)

1. XInput presente y quieto + Teclado elegido ⇒ salen ejes WASD al Neo; Y no despega.
2. Desconectar mando en vuelo ⇒ neutro y aviso, sin cambio de fuente.
3. Neo: SEGURO con motores no aborta descenso; OSD ausente tampoco; OSD de parado 2 s sí.
4. CRSF: L en `Connecting` no envía canales; L en `Live` armado con gas abajo entra en `land_hold`; desarmar sale; ningún test usa `motor_on` como puerta CRSF.
5. ACK `0x2a` con `f.seq` distinto o tardío no cierra despegue.
6. IP `192.168.2.20` con SSID de casa no abre sesión; Mac al cerrar intenta red grabada y PSK no está en argv simulado.
7. Captura: hilo bloqueado, `stop()` vuelve ≤2 s y dispositivo reabre; modo negociado en diagnóstico; 1080p60 sin comprimir no se ofrece por USB 2.0.
8. `save_diagnostics` con clave, serial, SSID de casa y URL de emisión no contiene ninguno.
9. Upgrade 1.4.0 → candidata → 1.4.0 por el artefacto que cambia; perfil y modelos intactos.
10. Vuelo corto Neo en Legion (hover, WASD, selector en tierra, aterrizaje, Wi-Fi de casa); descensos/ACK/modos en banco con telemetría grabada.
11. Medición p95 UI Legion con vídeo Neo+ONNX anotada antes de PiP/emisión/voz.
12. `ffmpeg -protocols` y `-encoders` del ZIP Mac y Windows guardados; si Mac no tiene RTMPS, no se agenda emisión pública.
13. ENAIRE: MultiPolygon/agujero, segmento que cruza, `upper` ausente, DEM ausente, horario, sello de subida, confirmación en 4 estados, armado rechazado.
14. Voz/ADS-B/tiempo: demo sin socket, sin claves en logs, sin `ConfirmAction`, sin alertas por datum incomparable.

## 12. Próximos 10 días laborables (si se aprueba)

- **Días 1–3:** congelar `Altitude` e `InputSource`; reproducir en tests los fallos de fuente, `can_land`/CRSF, SEGURO/OSD y ACK; rama `release/1.4.1`.
- **Días 1–5:** parche `avfoundation` FFmpeg + `nv12` + `join`/cierre ≤2 s; prueba MS2109 sin/con HDMI; build/negociación MJPEG en Windows Legion.
- **Días 4–8:** P0.1, P0.2, P0.3 con revisión cruzada; F3 cronología; tests de hardware/bench.
- **Días 8–10:** P0.6, `verify.sh`, empaquetado y ensayo de upgrade; **no** se abre feature alguna ni se corta release hasta que la puerta 1.4.1 esté verde.
- **Solo análisis en paralelo:** contrato `weather.rs`, parser `readsb` y esquemas de herramientas de voz; cero código de features.

## 13. Qué no se hace (hasta nueva orden)

- No se desbloquea el piloto automático real ni se le da salida a ninguna feature nueva.
- No se integran OpenSky, adsb.fi ni airplanes.live; no se usa `best_match`; no se piden coordenadas exactas; la capa nube ADS-B, si existe, no pita.
- No se usa palabra de activación, no se guarda audio, no se permite que voz/IA confirmen diálogos; los modos 3/4, 4K, PiP sin medición, audio en directo y valla MAVLink sin SITL quedan fuera.
- No se sube valla antes del dialecto con CRC correcto + relectura; no se anuncia RTMPS público sin protocolo en el binario; no se usa `cometa.exe` suelto para cambios de DLL.
- No se añaden dependencias nuevas sin revisión de licencia/necesidad; no se empaquetan voces Apple/Microsoft; no se publica más de una estable por corte.

## 14. Trazabilidad de la revisión hostil

- **Puntuación inicial:** seguridad 5, claridad 6, viabilidad 4, producto 5, pruebas 5 → **no aprobado como ejecución**. Tras aplicar este documento, las correcciones se consideran incorporadas; queda pendiente una nueva revisión de implementación cuando exista código del corte 0.
- **P0 aplicados:** semántica CRSF/SEGURO/motores, `can_land` por driver, modo 4 fuera, ACK por `f.seq`+150 ms, SSID/BSSID+PSK fuera de argv, hotfix captura (no reimplementar callback; el corte de 4 s es de feature 3), calendario sin 14 días/paralelismo seguro, confirmación de subida en los 4 estados y «Capa incompleta», RTMPS público condicionado a protocolo/relay local sin argv, y voz condicionada a medición si se anuncia en vuelo.
- **P1/P2 aplicados:** datum de altitud, ADS-B LAN/geoide/tierra, AGPL de servidor vs CC BY de datos y clave por fichero, límites DEM/ENAIRE, dialecto por CRC real, PiP anclado al fichero con histéresis, versión única por corte, cronología F3, vuelo corto vs banco, y lista de «qué no se hace».
