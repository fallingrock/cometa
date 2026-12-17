# Auditoría en enjambre para la 1.8.0

17 de diciembre de 2026. Pasada de análisis en solo lectura sobre el árbol de la 1.7.1/1.8.0 con agentes `opencode/nan/deepseek-v4-flash` (rondas de 5). No modifica código por sí sola: recoge hallazgos con archivo:línea, lo aplicado en la 1.8.0 y lo que pasa al plan de autopilot (rev. 8, §13) o a versiones posteriores. Los informes completos de cada agente viven en los hilos delegados de la sesión.

## 1. Aplicado en la 1.8.0

| Área | Hallazgo | Evidencia | Cambio |
|---|---|---|---|
| Avistamientos | `Sighting.model` sin `#[serde(default)]` hacía invisibles los JSON antiguos (multi-detección) en el diario y la galería | `crates/core/src/sightings.rs:19-30` | `#[serde(default)]` en `model` |
| Galería | `source` de avistamiento era `auto`/`manual`; ahora el catálogo expone `source` de la misión y `origin` del evento; `lat/lon` pasan por `clean_pos` | `web_panel/data.rs` `media()` | campos `source`/`origin`, coordenadas saneadas |
| Galería | `resolve_media` seguía symlinks y servía PNG huérfanos; fotos sin timestamp podían colarse | `web_panel/data.rs` `resolve_media` | rechazo de symlink previo a canonicalizar, JSON lateral obligatorio en avistamientos, validación de timestamp en fotos, prueba nueva |
| Galería | Vídeos parciales indistinguibles de cerrados | `mission/clips.rs:207,505` | campo `partial` en el item de vídeo del catálogo |
| Mapa/filtros | Rutas no se dibujaban en el mapa multiruta (error de forma en el JS) | `assets/web/app.js` `multiMapSvg` | bucle corregido; comprobado en la prueba puntual de navegador |
| Cabina en vivo | Snapshot recalculado en cada frame (60 Hz) con bloqueo del lock | `app.rs::publish_panel_live`, `web_panel/mod.rs` | `live_due()` limita a 1 Hz |
| JS | Sesión caducada reabría la app con datos cacheados; búsqueda desde otra vista no filtraba; carreras entre renders; `m.incidents`/`d.samples` sin escapar | `assets/web/app.js` | `showLogin` limpia estado; `renderGen` aborta renders viejos; `route()` recarga la lista al volver a Historial; escapes |
| A11y/móvil | `aria-pressed` ausente en segmentados, foco de inputs anulado, barra superior móvil desbordada, leyenda del mapa solapada, título de galería con totales en vez de filtrados | `assets/web/{index.html,app.css,app.js}` | atributos ARIA, foco visible, CSS móvil (oculta chips, botón compacto, leyenda), subtítulo filtrado, foco al cerrar ficha, estado de error con «Reintentar» |
| Versión | Baseline de release y footers del panel con 1.7.1 | `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, `README*`, `docs/macos.md`, `site/`, `docs/PANEL-WEB.md`, `index.html` | todo a 1.8.0; baseline `BASE_VERSION` y URL previa del workflow se mantienen en 1.7.1 a propósito |
| Plan autopilot | `MANUAL_CONTROL` y filtro sysid figuraban como tarea de fase 0 estando ya hechos; faltaba enum canónico, matriz de fallos, caja negra y alcance realista | `docs/plans/2026-12-17-autopilot-plan-definitivo.md` rev. 8 §13 | corregido en rev. 8 |
| Plan autopilot | «1.7.2» como si fuera la versión actual | `docs/plans/autopilot-investigacion-profunda.md:277` | aclarado: app Python predecesora |

## 2. Hallazgos que pasan al plan o a 1.8.x (no tocados en la 1.8.0)

### Autopilot y drivers (P0 de fase 0)

- **CRSF:** con slot activo no revalida `confirmed` (enlace caído sigue transmitiendo, `crsf.rs:229-231`); `dry` queda fijado por un fallo transitorio (`:233-235`); mando congelado puede armar (`gamepad.rs:241-243`); `unreachable!` en `ingest` (`:717-720`); `arm_channel` sin clamp; cadencia 100 Hz deriva (`:639-669`); corriente/mAh descartados (`:739-750`).
- **Neo:** el pánico devuelve neutral antes del bloque `landing_active` (`neo.rs:2957` vs `:3143`); failsafe de enlace oscila con gas > 0,25 si el enlace sigue muerto (`:3128-3149`); retry neutralizado se reporta como enviado (`:2897-2928`); `safe_controls` con pánicos alternos (`:2933-2948`); cadencia 20 Hz y gimbal colgando del tick de sticks (`:2548,2617`).
- **MAVLink:** heartbeat del puente ignorado si el vehículo fijó antes el peer (`mavlink.rs:897-909`); failsafes de batería/geocerca no evaluados en vuelo (`:439-445,607-637`); `Disarm` bloqueado en SEGURO (`:1267,1680`); comandos descartados sin respuesta (`:1662-1682`); guardia de puente solo en Takeoff (`:1275-1282`).
- **Betaflight:** `msp_override_channels_mask` y `msp_override_failsafe` no son legibles por los MSP presentes; checklist de banco o MSP2_CLI; el driver no ramifica por versión (4.5.x/2025.12 retiene MSP). El bench ya decodifica FEATURE/RX/MODE_RANGES/FAILSAVE.
- **Criterios:** fase 0 sin hardware; takeover como ≤1 tick del driver con reloj inyectado; `demo_sim` es planta Whoop 4.5.3 con viento fijo; `proptest`/`cargo-mutants`/`cargo-fuzz` requieren aprobación de dependencias.

### Core

- `replay.rs:52-61`: `link_age_ms` interpolado entre extremo stale y fresco puede dar un valor falso (< `STALE_MS`).
- `replay.rs:231-238`: `sats` vacío invalida GPS aunque `lat/lon` sean válidos en CSV antiguos.
- `flight.rs:95-98`: `axis(NaN)` devuelve 0 con ruido; `deadzone` NaN propaga NaN.
- `flight.rs:880-883,989-995`: `decode_osd` no valida rango de lat/lon tras rad→grados.
- `mp4_reader/decoder.rs`: paquetes de audio consumen `MAX_PROBE_PACKETS` (corta índice ~113 s); MP4 fragmentados/HEVC grandes sin índice; un paquete corrupto mata la reproducción.
- `demo_sim.rs`: Whoop no llama a `safety()` ni drena batería real; RTH puede superar la geocerca (`:640-646`); `geo_cancelled` no se resetea al volver dentro; techo 120 m sin aviso en Whoop.
- `sightings.rs`: `enqueue` no comprueba `closed` (Save descartado en silencio); `unique_folder` TOCTOU; `list()` deriva rutas del `id` del JSON; falta `Drop` para cerrar el store; `encounters.rs:195-210` mide la ventana de fusión desde la última detección.
- `mission_plan.rs`: `validate` no comprueba finitud/rangos; `import_gpx` ordena por etiqueta y `find("<wpt")` casa prefijos; `compute_id` omite campos y colisiona; `terrain_profile` no incluye el origen.
- `detect.rs`: tras `run_failed` no se recarga la sesión; `ips` siempre 0; doble copia del frame; `discover()` hashea todos los `.onnx` en el primer uso.
- `settings.rs`: `alert_sound`/`sound_volume` no se leen al cargar (`:525-529`); perfiles JSON corrupto se sobrescriben con lista vacía (`:752-766`); `load_profiles` no aplica clamps; `pilot_ip_location` por defecto true.
- `weather.rs`/`traffic.rs`/`enaire.rs`: descarga zip sin tope acumulado (`enaire.rs:643-649`); redirecciones de reqwest sin `Policy::none()` y clave en query (`weather.rs:651-657`); muestra 3 h desviada marcada fresca (`weather.rs:152-161`); `AlertRank::LinkLost` nunca asignado (`traffic.rs:1032`); errores con coordenadas (`weather.rs:531,648`).
- `voice.rs`/`llm.rs`: entradas basura en `enaire_at` y `contains("pilot")`; prompt sin delimitadores ni tope; `read_api_key` lee fichero antes que env (contradice doc/test); `looks_like_hex_id` sobre-redacta.
- `update.rs`: `while_open` retiene el mutex durante `swap_in` (escritura + sync de hasta 150 MB); `busy()`/`set()` no atómicos; sin recuperación si falta `exe` y existe `.old`; `rename_retry` reintenta errores no transitorios.
- `emit.rs`: FFmpeg hijo sin `wait()` (zombi/huérfano); `pump_cli` bloquea en stdin; descarte silencioso de tags de configuración/keyframes; `states`/`data` sin cota (hasta 16 MiB).
- `file_set`/`controller.rs`: fotos escritas sin atomicidad (`controller.rs:879-976`); `/api/media` sin caché entre peticiones (O(N²) con archivos grandes).

### App

- `banco.rs`: errores de exportación en tono verde; failsafe de prueba sin exigir `Phase::Live`; JSON vacío en error de serialización. `field.rs`: `.part` con solo PID (colisión concurrente).
- `autopilot.rs:245`: BETA solo en la página Misión (decisión de diseño del mockup: es la cabecera de Misión; el resto de pestañas son subsecciones). `widgets.rs::chip`: el chip no publica `WidgetInfo` (lectores de pantalla).
- `web_panel/mod.rs`: `revoke`/pareo escriben `devices` con el lock tomado; `pairing_code` bloquea dos veces.
- `hud.rs:170` y `replay.rs:12/47/75`: umbrales de caducidad GPS duplicados (4 s vs 1 s).
- `docs/macos.md`: `verify_release.py` exige el clon exacto `v1.8.0` y dos enlaces ZIP `v1.8.0`; baseline `BASE_VERSION` no se toca hasta publicar.

## 2 bis. Otras rondas (resumen operativo)

Rondas 8–16 (más de 75 agentes lanzados; hilos delegados de la sesión). Hallazgos que no se tocan en 1.8.0 y quedan en la cola de 1.8.x / Fase 0:

- **Betaflight:** `read_response` muere al primer `TimedOut` (`betaflight_msp.rs:102`); `tele.armed` no se engancha tras `arm_via_aux` (`betaflight.rs:702,819`); el watchdog se alimenta de bytes basura (`:668-669`); gate de batería muerto (`:452`).
- **Grabación/player:** hueco con `received_unix_ms` del instante final (`record.rs:491-498`); `.partial` inválido listado como clip; backoff de error nunca se aplica (`player.rs:231-235`); `inspector.rs:76,99` partición de eventos; `video.rs` frame UDP viejo, factory consumida, `stopping` sin reset.
- **HUD/minimap/map_studio:** `hud.rs:722` NaN en horizonte; `minimap.rs:570` heading NaN y reintento infinito si muere el render; Zoom+ con Shift no responde (`controls.rs:146-147`); gestos pierden `covers` al resetear (`gestures.rs:143-145`); `demo_guide` no finiquita al llegar a DURATION y `resized()` convierte polígonos en rectángulos.
- **Atlas/offline:** `mosaic.rs:201-228` corredor sin tope (puede colgar); `cartography.rs:346` una feature inválida tumba la tesela; spans por capa ignorados; `offline.rs` hilo de render que muere se relanza cada frame, `SEEN` global entre instancias, `Drop` sin esperar descargas; `gpu_world.rs:2681` `expect` en matriz invertible.
- **Core varios:** `transfer.rs:34-39` `notify_waiters` pierde la cancelación; `batteries.rs` ids colisionan por segundo; `sensor_link.rs` longitudes truncadas a `u8`; `decode.rs:637,564` unwrap en ruta de vídeo; `media.rs:172-179` overflow/slicing; `flight.rs:738-753` helpers `rd_*` sin bounds; `position.rs:348-360` `refused` omite `NO_CONECTADO`; `ble.rs:1025-1034` error de guardado seguido de éxito; `logbuf.rs` redacción JSON ciega, `flush()` bloqueante y hook de pánico sin mutex/dir; `detect` sin NMS en segment/pose, scores >1, `default` duplicados y OCR sin ordenar; `demo_world` altura/colisión; `demo_ortho` casts negativos; `demo_video` EOF sin drenar.
- **App/UI:** `voice.rs:466-484` TTS con texto en argv y sin `wait`; `voice.rs:339-373` hilo de voz colgado si falla spawn; `chat.rs:375` carrera de generación; `stream.rs` `leave()` no desarma; `update_prompt.rs` acciones fallidas que cierran el diálogo; `web_panel/mod.rs` no reintenta tras error de inicio y `stop()` hace `join()` en el hilo UI; `models.rs` `Installed` bloquea BUSCAR; `menu/shell.rs:373` iconos de pestaña traducidos; `deck.rs:56` cortes invertidos bajo ~760 px; `clipboard.rs` `wait()` en UI; `cli.rs` valor que consume otro flag; `forest_cli.rs` `--min-score` inválido silencioso; `main.rs` `--help` en cualquier posición.
- **Corregido ya en 1.8.0 además de la tabla §1:** `calendar_day_in` sin slicing por bytes (`app.rs:529`); `models.rs:1158` sin `key[..1]`; `offline.rs:395` sin `unwrap()` del plan; `/api/media` sin symlinks y con JSON lateral obligatorio; `live_due()` a 1 Hz; lightbox con foco y error de galería con «Reintentar»; `aria-pressed` y foco visible.

## 3. Lo verificado en la 1.8.0

- `cargo test -p cometa web_panel`: 11/11.
- `cargo test -p cometa --test docs_coherence`: 3/3; `i18n_coverage`: 4/4; `menu::changelog_starts_with_this_version`: 1/1.
- `python3 scripts/verify_release.py --check-branch main`: OK con 1.8.0; `scripts/test_verify_release.py`: OK.
- Comprobación puntual de interfaz con Playwright (Brave headless) y un servidor simulado de datos sintéticos fuera del repo (no versionada): 1440×1024 y 390×844; Historial (3 rutas y cabina en vivo), Vuelo (fila MP4 pendiente y comparador con dos trazas), Galería (3 estantes, ficha de foto/avistamiento, filtro 7 días), cajón móvil, hoja de filtros; cero errores de consola.
- Sin verificar: hardware real, tailnet real, build release/notarización, CI remoto ni que los fallos de la §2 se hayan corregido (siguen documentados).
