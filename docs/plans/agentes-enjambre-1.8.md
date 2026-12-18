# Registro de la campaña de agentes (1.8.0)

17 de diciembre de 2026. Campaña de análisis en bucle con el modelo `opencode/nan/deepseek-v4-flash` (rondas de 5, en solo lectura, con hilos delegados de la sesión T3). Objetivo de José: 3-5 a la vez, en bucle, mínimo 100 agentes. Se lanzaron **110** (22 rondas × 5); **103 completaron** su informe y 7 se interrumpieron por los reinicios del hilo al principio de la campaña (R1: 4; R2: 3).

Los informes completos de cada hilo viven en la sesión; la síntesis consolidada de hallazgos está en [auditoria-enjambre-1.8.md](auditoria-enjambre-1.8.md). Lo aplicado en la 1.8.0 está en ese mismo anexo (§1).

| Ronda | Agentes (títulos) | Completados |
|---|---|---|
| 1 | Panel web: análisis y diseño · Autopilot plan rev. 7 vs código · Core: media/vuelos/avistamientos · Release/CI/docs/i18n checklist · Revisión hostil planes + diff BETA | 1/5 |
| 2 | R2 Panel web seguridad+galería · R2 Autopilot rev. 8 · R2 Core carpeta de vuelos/APIs media · R2 Revisión hostil · R2 Drivers guardas/sticks/failsafes | 2/5 |
| 3 | R3 Web JS runtime · R3 CRSF · R3 MAVLink · R3 Neo sticks · R3 Grabación/clips y galería | 5/5 |
| 4 | R4 Core sightings/encounters · R4 Core replay/flight · R4 Core enaire/traffic/weather · R4 Cometa UI i18n/a11y · R4 Release docs 1.8 | 5/5 |
| 5 | R5 Core demo_sim · R5 Core mission_plan · R5 Core detect/vision · R5 Core mp4_reader · R5 Cometa banco/field | 5/5 |
| 6 | R6 Core settings/cred · R6 Core llm/voice · R6 Core emit · R6 Core update · R6 Cometa menu/ajustes | 5/5 |
| 7 | R7 Web panel live snapshot · R7 Web media catalog review · R7 Web UI a11y/responsive · R7 Tests versión/menú · R7 Drivers tests Fase 0 | 5/5 |
| 8 | R8 Betaflight driver · R8 Cometa HUD/minimap · R8 Cometa player · R8 Cometa record/capture · R8 Core telemetry/decode | 5/5 |
| 9 | R9 Core swudp/wifi · R9 Core atlas · R9 Cometa map_studio · R9 Cometa missions_ui/report · R9 Core transfer/sensor/batteries | 5/5 |
| 10 | R10 Cometa stream/chat · R10 Cometa models/lab · R10 Cometa controller · R10 Cometa recovery/instance · R10 Cometa format/cockpit | 5/5 |
| 11 | R11 Core logbuf/sync · R11 Core position/ports/ble · R11 Cometa atlas_ui · R11 Core driver/runtime · R11 Cometa app.rs riesgos | 5/5 |
| 12 | R12 Core lib/API/docs · R12 Core atlas/gpu · R12 Cometa widgets/theme · R12 Cometa i18n TSV · R12 Site/docs links | 5/5 |
| 13 | R13 Revisión diff Rust 1.8 · R13 Revisión UI web 1.8 · R13 Revisión docs 1.8 · R13 Panics/unwraps core · R13 Panics/unwraps cometa | 5/5 |
| 14 | R14 Cometa pad_nav/wizard · R14 Cometa menu/ · R14 Core detect decoders · R14 Core demo_* · R14 Cometa voice.rs | 5/5 |
| 15 | R15 Core demo_guide · R15 Cometa layout/brand · R15 Cometa app/ · R15 Core video · R15 Cometa cli/main | 5/5 |
| 16 | R16 Workflows CI/release · R16 Scripts verificación · R16 Neo sesión/telemetría · R16 Menu instruments/ajustes · R16 Core atlas submodules | 5/5 |
| 17 | R17 Core forest · R17 Cometa studio/autopilot UI · R17 Seguridad secretos/logs · R17 i18n literales sueltos · R17 Docs enlaces/índice | 5/5 |
| 18 | R18 Tests ignorados/riesgo · R18 Docs COMPATIBILITY/DRIVERS · R18 Core bench/failsafe · R18 Cometa flujos de confirmación · R18 Core settings/red | 5/5 |
| 19 | R19 Revisión plan rev. 8 · R19 Producto panel 1.8 · R19 Verificación independiente tests · R19 Seguridad rutas nuevas · R19 Verify.sh/gates 1.8 | 5/5 |
| 20 | R20 Verificación cargo completa · R20 Auditoría anexo enjambre · R20 Diff completo revisión · R20 Revisión final web_panel · R20 Checklist final 1.8.0 | 5/5 |
| 21 | R21 Verificación final 1.8 · R21 Revisión final panel 7 puntos · R21 Revisión plan rev. 8 final · R21 Seguridad final panel · R21 Coherencia READMEs | 5/5 |
| 22 | R22 Verificación final cargo · R22 Revisión final data/http · R22 Coherencia READMEs final · R22 CHANGELOG final · R22 Planes finales | 5/5 |

**Totales:** 110 lanzados · 103 completados · 7 interrumpidos (R1 y R2, por reinicio del hilo).

## Rondas pre-publicación (18 de diciembre)

Antes de publicar la 1.8.0 se lanzaron 4 rondas más (20 agentes, mismo modelo):

| Ronda | Agentes | Resultado |
|---|---|---|
| P1 | Revisión diff 1.8.0 · Verificación tests independiente · Bloques `verify.sh` · Regresiones web final · Consistencia release 1.8.0 | 5/5; sin hallazgos graves |
| P2 | Bench checks/forest health · Player subtitles/clock/share · Atlas vegetation/packs · Web JS tras últimos cambios · `cargo test --workspace --locked` | 5/5; 2 bugs JS (carrera de ruta y foco del modal) y 1 de `crop_stats` corregidos; workspace 1272 ok |
| P3 | Detect library/engine · Atlas vegetation · Revisión fixes recientes · Clippy workspace · Runbook publicación 1.8.0 | 5/5; clippy OK; runbook documentado |
| P4 | Workspace final · Git/fmt final · Release scripts final · Revisión dos últimos commits · Checklist publicación | 5/5; árbol limpio, workspace 1272 ok, `verify_release` OK |
| P5 | Revisión fixes detect/bench/vegetation/packs · Tests core+cometa · Packs/offline/mosaic · Detect worker tras cambio · Forest georef/report | 5/5; corregidos b18 (ESC parciales/`None`), recarga de sesión ONNX con liberación previa, validación de hoja y limpieza en vegetación, `space_in` + reintento 408/429 en packs, CRS proyectado y world file exacto en forest |
| P6 | Verificación final workspace · Revisión fixes P5 · Release scripts · Git limpio · Build release + selftest | 5/5; 1272 ok, Cometa 1.8.0, OK LOCAL; WKT2 y `Na` de b18 afinados en `cca6f52` |
| P7 | Revisión fixes medios · Verificación workspace · Detect retry/worker · Offline packs UI · Mosaic/dem caché | 5/5; corregidos: `SafeDetector::retry_due`, ciclo sin error durante backoff, worker que sobrevive a fallos con pausa de 5 s, `retry_at` en `run_failed`, refresco de packs por instancia con bus y limpieza de frame/fallo, `is_cached` valida mapa+hoja, tope de corredor y `error_for_status` en DEM |
| P8 | Revisión commits P7 · Tests+build final · Detect loop · Offline/atlas_ui bus · Caza de bugs nuevos (plan/atlas/position) | 5/5; corregidos: bucle caliente de recarga, validación de caché por cabecera, `valid_key`/finite en planes, `min_span/max_span` de capas en atlas y mosaico, `NO_DATA` en reposo GNSS, aviso de fallo en `run_failed`, doble bus del minimapa; 1274 ok (`d6d8887`) |
| P9 | Revisión commits P8 · Web panel security · Flight/recording/player · Update/emit/voice · Docs y release readiness | 5/5; corregidos: Host/Origin en panel local, `save_devices` bajo lock, límite de conexiones y deadline, redacción UTF-8 y anidada en `emit`, clave mínima 4, radianes con longitud y home (0,0) en `flight`, corredor diagonal + PNG/JPEG completos en mosaico, anchor de docs y versión del panel |
| P10 | Revisión commit P9 · Web data/ui/XSS · Atlas/transfer/packs · Settings/cred · Verificación completa | 5/5; corregidos: contención `within` en archivos/vídeos del panel, etiquetas i18n, `perfiles.json` corrupto preservado + clamps al aplicar, passphrase Wi-Fi sin `trim`, cliente de descarga sin tope total, `blank()` tolera ruido JPEG; 1276 ok, fmt/clippy/verify OK |
| P11 | Revisión commit P10 · CRSF/SWUDP/telemetría/drivers · MP4/media/sightings/encounters · Audio/voice/llm/traffic · Controller/record/stream | 5/5; corregidos: MSP_STATUS offset 6, inversiones AETR y modo 1 en Betaflight + perfil dinámico, `downmix` canales 0, `parse_clock` HH:MM:SS y ventana nocturna por día anterior, `enqueue`/`close` serializados, ventana de fusión desde cierre, paquetes/frames corruptos en MP4 no cortan, bitrate RTMP y `leave()` desarma emisión, remux diferido al aterrizar; 1278 ok |
| P12 | Revisión commit P11 · Autopilot · Replay/weather/batteries/bench · Missions UI/report/menu · Verificación completa | 5/5; corregidos: `set_dry`/expo en Betaflight, EACCES Unix fuera de «ocupado», etiquetas RC AETR, ids únicos de baterías, backup de perfiles ilegibles, vértice duplicado y pestaña activa en autopilot, fotos manuales fuera de Fauna y sin score en informe, mínimo de geocerca 10 m; descartado falso positivo de textura/rotación (geometría mundial correcta); 1279 ok, fmt/clippy/verify/27 tests script OK |
| P13 | Revisión commit P12 · BLE/WiFi/ports/USB · Demo sim/guide/world · Video/decode/mp4/emit · Player/capture/studio | 5/5; corregidos: restaurar red previa al cancelar Wi-Fi macOS, ritmo BLE entre chunks, write-without-response WinRT (sin compilar en Windows), `snapshot.dry` en Betaflight, backup de perfiles ante cualquier pérdida, factoría de decoder reutilizable tras stop/start, scrub de URLs de streaming y reinicio/abort de chunks RTMP, seguridad y drenaje en whoop, RTH bajo geocerca, colisión tronco+copa, aviso único del inspector y Space repetido, formato negociado sin duplicar; 1279 ok |
| P14 | Revisión commit P13 · Deck/field/hud/layout/recovery · Banco/lab/guide/cli · Menu/widgets/format/i18n · Verificación + build release | 5/5; corregidos: CH3 Gas/CH4 Yaw y armado desconocido bloquea caja negra con aviso propio, `--min-score` validado, plantillas i18n solo traducen huecos de motivo, enlace perdido tiene prioridad sobre aterrizaje, `selectable_row` deshabilitado sin hover/manita, preview HUD a 16:9; build release y `--selftest` OK LOCAL; 1279 ok, fmt/clippy/verify OK; quedan 2 avisos visuales HUD (solape REC/chip y estado solo en `draw()`) sin probar en pantalla |
| P15 | Revisión commit P14 · MAVLink · Neo · Betaflight/MSP · Models/install/weights | 5/5; corregidos: arranque/recuperación de polling MSP (sticks solo con enlace vivo, watchdog con gracia), LAND nunca invertido, timeouts de respuesta y lista VID:PID múltiple, heartbeat de puente antes del filtro de peer, Disarm permitido en SEGURO, `set_stage` publica snapshot, estado de vídeo no pisa avisos, vuelo en curso en informe, modelos seleccionados solo disponibles, import con tope de tamaño/copia, peso activo corrupto no bloquea selección, preview HUD con modo llenar; 1279 ok; residual: MAVLink MANUAL_CONTROL no aplica `batt_land_soc`/geocerca |
| P16 | Revisión commit P15 · Atlas/forest · Web app.js · App submodules · Session/flight/telemetry | 5/5; corregidos: escapes XSS y carreras de comparador/historial en `app.js`, Disarm permitido en SEGURO también en `Transaction`, textos de vídeo Neo y rechazo de despegue persistente vía snapshot, contador WLM `u32`, cabecera CSV sin cargar el fichero, alcance Mercator de corredor, ejes de rotación world file, recorte de glifos/rectángulos en informe, pedido de lección sin perder aviso y anillo/watch fuera de pantalla, batería obsoleta con `is_finite`; 1279 ok |
| P17 | Revisión commit P16 · Autopilot/planner restantes · Studio/stream/deck/field · MP4/replay/bench · Docs/scripts/runbook | 5/5 (autopilot terminó en P18); corregidos: condición de historial en `app.js`, clave RTMP solo se borra si arma y `ready_loopback` la exige, reemplazo de `field-*.mp4` en Windows, clic de ratón con tecla repetida en `studio`, `serial_hash` conflictivo descartado al reabrir, lecturas de banco conservan último valor en timeout, ConfirmFailsafe exige RXLOSS o gas ≤1050; build release + E2E real con panel (Host/Origin/rebinding/Playwright, 0 errores); 1279 ok |
| P18 | Revisión commit P17 · Autopilot restante · Web panel html/css/data · Recovery/single_instance/menu · Verificación final | 5/5; corregidos: resumen del listado adjunta medios (`files` real), stride de ruta con `div_ceil`, Galería en nav móvil, `scroll_home` al inicio del workspace y chip BETA en planner/observe, refetch de modelos LLM encolado y `fetched_for` en errores, `failsafe_throttle` no se pisa con `None`; verificación 1279 ok, fmt/clippy/verify/tests script/`--selftest` OK; residuales: `saved` global por página, diálogo de vídeo demo síncrono, lecturas retenidas del banco sin edad, 2 avisos visuales HUD |
| P19 | Revisión commit P18 · Verificación final + build release · Diseño seguridad MAVLink · Mission/report/format | 5/5; corregidos: `MANUAL_CONTROL` MAVLink respeta `batt_land_soc` y geocerca al 120 % (un `NAV_LAND`, deja de mandar sticks), `failsafe_throttle` solo guarda gas ≤1050, aviso de descenso sin terminar antes que aterrizando, subtítulo «sin despegue» y prevuelo bloquea con batería desconocida; verificación final 1279 ok (debug) / 1278 ok (release), fmt/clippy/`verify_release` tag+rama/`test_verify_release` 27/`--selftest` OK LOCAL, build release 1.8.0; residuales: coste de `attach` por misión en `/api/missions`, carrera mínima de `refetch` LLM, rotación de ortofoto en preview autopilot y `saved` por página |

## Registro horario (CET, 2026-12-18)

- P1–P4: 02:14 → 02:29 (`d4b0ce0` y anteriores)
- P5: 02:29 → 02:35 (`8032a90`, `209f5fc`, `c2307ff`)
- P6: 02:37 → 02:39 (`cca6f52`)
- P7: 02:39 → 02:46 (arreglo de medios y ronda P7; commits `a13920b`, `d0b3d57`)
- P8: 02:46 → 02:50 (arreglo de medios P8 y ronda P8; commit `d6d8887`)
- P9: 02:50 → 02:56 (arreglo de medios y ronda P9; commit `468bf94`)
- P10: 02:56 → 03:00 (arreglo de medios y ronda P10; commit `bb9ce34`)
- P11: 03:00 → 03:09 (arreglo de medios y ronda P11; commit `385db04`)
- P12: 03:09 → 03:19 (arreglo de medios y ronda P12; commit `08b0bfd`)
- P13: 03:19 → 03:27 (arreglo de medios y ronda P13; commit `a39b7d3`)
- P14: 03:27 → 03:36 (arreglo de medios y ronda P14; commit `c2df14b`)
- P15: 03:36 → 03:45 (arreglo de medios y ronda P15; commit `66677ba`)
- P16: 03:45 → 03:52 (arreglo de medios y ronda P16; commit `268355c`)
- P17: 03:52 → 04:00 (arreglo de medios y ronda P17; commit `795be99`)
- P18: 04:00 → 04:04 (arreglo de medios y ronda P18; commit `8b402bc`)
- P19: 04:04 → 04:13 (cierre del bucle; 19 rondas, 95 agentes lanzados, 95 con dictamen; commit final)
- Bucle de 2 h completado el 2026-12-18 (02:14 → 04:14 CET) sin publicar: el push/tag/CI/firma quedan para la autorización de José.

Evidencia adicional de la ronda: compilación release (`target/release/cometa`, 39,8 MB), `--version` = Cometa 1.8.0, `--selftest` = OK LOCAL, `--demo` con captura (3,9 MB), y prueba de extremo a extremo contra el **binario release real** con el panel activado en `settings.json` (puerto 18090, carpeta sintética con misión JSON, `oaks.csv`, foto y avistamiento): Historial con 2 misiones, mapa con recorrido, `/api/live` en modo demo, `/api/media` con foto y avistamiento, galería con imágenes cargadas, ficha con coordenadas y vuelo con fila MP4 pendiente; 0 errores de consola. Dos fixes JS y uno de `forest::health` commiteados (`812c571`, `a6a003f`).

## Qué produjo la campaña

- **Plan de autopilot:** revisión contra el código real → rev. 8 ([plan definitivo](2026-12-17-autopilot-plan-definitivo.md), §13): enum canónico sin auto-reanudación, lo ya hecho sale de la fase 0 (`MANUAL_CONTROL`, filtro sysid), Betaflight MSP legible vs checklist de máscara, fallos reales de CRSF/Neo/MAVLink/Betaflight como P0/P1 de fase 0, matriz de fallos, caja negra JSONL, criterios verificables sin hardware y alcance realista de 1.8.0.
- **Panel web 1.8.0:** implementados los 7 puntos del [plan del panel](2026-12-17-panel-web-galeria.md); corregidos los hallazgos de las rondas 3, 7, 13, 19, 20 y 21 (seguridad de medios, symlinks, comparación en tiempo constante, contención del CSV, estado de sesión, carreras de render, accesibilidad, textos y versión).
- **Auditoría de todo el repo:** más de 80 hallazgos documentados en [auditoria-enjambre-1.8.md](auditoria-enjambre-1.8.md) §2 y §2 bis (core, drivers, app, grabación, mapas, red, actualización, CI, docs) con su prioridad y archivo:línea; los aplicados en 1.8.0 están en §1.

## Límites de la campaña

- Todo fue análisis estático en solo lectura salvo los tests que ejecutaron R19, R20 y R21/22 (`cargo test/clippy/fmt`, `verify_release.py`, `test_verify_release.py`).
- Los agentes no usan hardware, red externa ni tailnet; nada de lo hallado se validó en vuelo real.
- Los 7 agentes interrumpidos no dejaron informe; sus áreas quedaron cubiertas en rondas posteriores (panel web y autopilot en R7/R19/R21; drivers y core en R8–R16).
