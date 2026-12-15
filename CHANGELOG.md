# Changelog

Formato [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) · versión estable 1.0.4.

## [1.1.0-alpha.22] — Unreleased

### USB video capture

- Restore the Mac camera list with FFmpeg 9.1. The picker hides device identifiers and checks the selected source again before opening it.
- Show the same numbered device in Lab and the picker. If the selection disappears or becomes ambiguous, choose again. The HDMI shortcut now opens the equipment controls even after visiting Lab.
- Release the capture device when probing fails and allow compatible drivers to cancel a pending open or read.

**En español** · El selector del Mac vuelve a reconocer las cámaras con FFmpeg 9.1. Comprueba la fuente antes de abrirla y oculta los identificadores. El selector y Laboratorio muestran el mismo dispositivo numerado. Si la selección desaparece o resulta ambigua, hay que volver a elegir. El acceso HDMI abre Equipo. Al fallar el sondeo se libera la entrada de vídeo y se puede interrumpir la apertura o lectura cuando el controlador lo admite.

## [1.1.0-alpha.21] — Unreleased

### Video and telemetry

- Keep the original HDMI receipt time through decoding and display. Discard pending images on disconnect and keep delayed frames linked to their flight, even when sensor data is missing.
- Share one clock between both MP4 tracks and the journal. Check GPS, battery and attitude separately when a frame or a sensor update arrives late.
- Restore readings at the exact end of a gap and align drop markers with the playback clock.
- Reject attempts to rehearse or publish a Windows update at or below the reference stable version.

**En español** · Las dos pistas MP4 y el diario comparten reloj. El vídeo HDMI conserva la hora de recepción y su vínculo con el vuelo aunque falten lecturas. Cometa comprueba por separado la antigüedad del GPS, la batería y la orientación, y descarta las imágenes pendientes al desconectar. Al revisar el vuelo, los avisos y la primera lectura tras un corte aparecen en el instante correcto. La comprobación de actualizaciones de Windows rechaza una versión igual o anterior a la estable de referencia.

## [1.1.0-alpha.20] — Unreleased

### Exporting a flight

- Recheck the recorded telemetry before saving a review or subtitles. If files changed while the session was open, Cometa asks you to reopen it. The original files stay intact.
- Release the folder lock as soon as a report or sighting finishes saving, even if another process still holds a copy of the file descriptor.
- Identify a failed export from the previous flight if you have already switched sessions.

**En español** · Cometa vuelve a comprobar la telemetría antes de guardar el informe o los subtítulos. Si cambió mientras la sesión estaba abierta, pide que la vuelvas a abrir y conserva los originales. Si cambias de sesión y falla un guardado en curso, el aviso identifica el vuelo anterior. Al terminar de guardar un informe o avistamiento se libera el bloqueo de la carpeta aunque siga abierto un duplicado del descriptor.

## [1.1.0-alpha.19] — Unreleased

### Flight review

- Tap the Player clock to jump to a session time, even inside a video gap. Enter seconds or a timestamp with up to three decimal places. Escape cancels the edit and keeps Missions open.
- Show the first frame at the exact millisecond a clip starts and respect the start of the next recording gap.

**En español** · Pulsa el reloj del Reproductor para ir a un instante de la sesión, incluso dentro de un corte de vídeo. Admite segundos o una marca de tiempo con hasta tres decimales. Escape cancela la edición y mantiene Misiones abierto. El primer fotograma aparece en el milisegundo de inicio del vídeo y la imagen se retira al entrar en un hueco.

## [1.1.0-alpha.18] — Unreleased

### Playback, flight history and startup

- Restore the correct picture when seeking backwards near a keyframe in HEVC and fragmented H.264 recordings.
- Refresh the selected flight’s videos and photos when you refresh History. Keep your place and hide links to reports from the previous selection.
- Keep a missing frame reading separate from its neighbours, including measurements just one millisecond apart. Stop captions at a confirmed gap on the selected track.
- Explain when Cometa cannot access its profile or obtain the startup lock. Windows test runs now close only their own child process.

**En español** · El reproductor recupera la imagen correcta al retroceder cerca de un fotograma clave. Al actualizar el Historial, Cometa conserva el instante seleccionado y comprueba de nuevo los vídeos y las fotos del vuelo. Los subtítulos respetan los cortes confirmados de telemetría de cada pista. Al arrancar, Cometa distingue un error de acceso al perfil de otra instancia abierta.

## [1.1.0-alpha.17] — Unreleased

### Flight history and exports

- Keep identical CSVs from separate folders visible in History. Each copy keeps its own media and PDF and GeoJSON reports.
- When you switch flights, dismiss the previous save dialog before exporting again. Cometa ignores any filename returned by that dialog.
- Leave a gap in the route and charts when a standalone recording contains a confirmed break in frame telemetry.

**En español** · Historial distingue copias del mismo CSV en carpetas distintas. Cada copia conserva sus propios vídeos, fotos e informes. Al cambiar de vuelo, Cometa espera a que cierres el diálogo de guardado anterior y descarta su respuesta. En vídeos independientes, la ruta y las gráficas se interrumpen si se confirma que falta telemetría de un fotograma.

## [1.1.0-alpha.16] — Unreleased

### Simulator, installation and review

- The automated demo now flies the same route at different refresh rates. Its report separates GPU draw time from the rate at which the interface receives frames.
- Mac previews only link to the installation guide for a newer stable release. The Windows installation instructions stop when the destination already exists.
- The flight review test now uses the export buttons to check subtitle timing, cancellation and retries after a filename conflict.

**En español** · El recorrido automático de la demo se mantiene al cambiar la frecuencia de refresco. El informe separa el coste de dibujo de la GPU del ritmo al que la interfaz recibe las imágenes. Las versiones de prueba de Mac solo enlazan a la guía de una estable más reciente. La instalación guiada en Windows se detiene si la carpeta ya existe. Las pruebas del reproductor usan los botones de exportación para comprobar los tiempos de los subtítulos, la cancelación y los reintentos.

## [1.1.0-alpha.15] — Unreleased

### 3D demo

- Keep terrain and tree indices attached to their meshes between frames. This addresses a crash in the accelerated demo on Windows with AMD graphics.
- If the graphics driver cannot resize the demo surface, the simulator switches to its CPU camera and keeps the current position.

**En español** · El simulador 3D conserva los índices de cada malla del terreno y la vegetación entre fotogramas. Se corrige un cierre al usar la demo acelerada con gráficos AMD en Windows. Si la GPU no puede redimensionar la imagen, el simulador mantiene la posición y cambia a la cámara por CPU.

## [1.1.0-alpha.14] — Unreleased

### Playback and video recovery

- Charts now show a journal reading at the exact video tick when recording starts before the first sensor reading. Sub-millisecond positions inside a gap stay empty.
- Added a repeatable HEVC test that removes one reference picture from a synthetic stream and compares every delivered image against the intact video through recovery.

**En español** · Si la grabación empieza antes que el diario, Gráficas muestra la lectura en el milisegundo correcto del vídeo. Se mantienen vacíos los instantes sin datos. Una nueva prueba de recuperación HEVC elimina una imagen de referencia de un vídeo sintético y compara cada imagen entregada con el original.

## [1.1.0-alpha.13] — Unreleased

### Recording and flight history

- The original HEVC recorder queues incoming data as soon as it accepts REC. A late write failure from an earlier recording no longer stops the next one.
- Recordings with conflicting or unreadable journal IDs stay separate. A surviving timestamp can link a clip whose first rows are missing. Refresh History if the files in a standalone recording have changed.
- Selecting a valid reading at the end of a gap keeps its position and measurements visible even with fractional timestamps.

**En español** · El grabador de HEVC acepta datos desde que se confirma REC. Si falla la escritura de un archivo anterior, la nueva grabación sigue en marcha. El historial separa los vídeos con identificadores contradictorios o ilegibles y aprovecha las marcas de tiempo conservadas cuando faltan las primeras filas. Si cambian los archivos de una grabación independiente, actualiza el historial. Al final de un corte se conservan las lecturas válidas aunque el tiempo tenga decimales.

## [1.1.0-alpha.12] — Unreleased

### Keep earlier Player exports

- **Player → Export** always creates a new JSON or SRT file. Existing files stay intact even if the system adds the extension or you confirm a replacement. If the name is taken, export again under a different name.
- Switching flights discards a pending choice for the previous flight, even if you immediately quit Cometa. Cometa finishes writes already in progress. PDF and GeoJSON reports are unchanged.

**En español** · **Reproductor → Exportar** siempre crea un JSON o SRT nuevo. Conserva los archivos existentes aunque el sistema añada la extensión o confirmes la sustitución. Si el nombre ya existe, vuelve a exportar con otro nombre. Al cambiar de vuelo se descarta la selección pendiente del anterior, aunque cierres Cometa de inmediato. Se completan las escrituras iniciadas. Los informes PDF y GeoJSON siguen igual.

## [1.1.0-alpha.11] — Unreleased

### Playback colour and offline maps

- Read the colour matrix and range from each MP4 frame. A change of colour settings now refreshes the converter even when resolution stays the same. Older untagged Cometa recordings retain their previous appearance.
- Check every visible map tile in the offline tests for Madrid, Tenerife and Tokyo.

**En español** · El reproductor respeta la matriz y el rango de color de cada fotograma, aunque la resolución siga igual. Las grabaciones antiguas de Cometa sin etiqueta conservan su aspecto. Las pruebas sin conexión comprueban todas las teselas visibles de Madrid, Tenerife y Tokio.

## [1.1.0-alpha.10] — Unreleased

### Keep related files together

- Prepare each report and track together before replacing the previous pair. Apply the same rule to a sighting's image, thumbnail and details. Restore the previous set on a failed replacement.
- Check that the first entry in the release notes matches the full application version, including any prerelease suffix.

**En español** · Los informes y recorridos se preparan juntos. También se agrupan la foto, la miniatura y la ficha de cada avistamiento. Si falla la sustitución, se intenta restaurar el grupo anterior. Se comprueba que la primera entrada del historial coincida con la versión completa.

## [1.1.0-alpha.9] — Unreleased

### Flight readings, sightings and reports

- Exclude outdated sensor readings from new recordings and keep delayed frames without attaching later telemetry. Retain the sensor age in new Neo CSV logs.
- Keep automatic sightings with the position, altitude and time of the selected picture. Check CRSF GPS, attitude and battery independently.
- Separate a new connection from the previous journal even during a quick reconnect. Show PDF and GeoJSON links for the selected saved flight only. Reject redirected report destinations.

**En español** · Las grabaciones descartan las lecturas caducadas. Las fotos automáticas conservan los datos de la imagen elegida. Una reconexión rápida abre otro diario. Los informes corresponden al vuelo seleccionado y se comprueba su destino antes de guardarlos.

## [1.1.0-alpha.8] — Unreleased

### Recover recordings and keep flights separate

- Recover a saved Cometa HEVC recording from Settings → Video. Publish a finished MP4 without overwriting existing files, including one that appears during conversion.
- Check journal IDs throughout a recording before linking it to a flight. Keep recordings with conflicting IDs separate in History.
- Handle missing export extensions without replacing an existing file. Check saved settings and language during the Windows upgrade rehearsal.

**En español** · Ajustes → Vídeo permite recuperar una grabación HEVC sin sustituir el original ni otro MP4. Los vídeos que mencionan dos diarios se mantienen separados. Las exportaciones admiten nombres sin extensión. El ensayo de actualización en Windows comprueba que la app lee los ajustes y el idioma guardados.

## [1.1.0-alpha.7] — Unreleased

### Flight subtitles and upgrades

- Keep SRT captions consistent with the player when several observations round to the same millisecond. Exclude readings before the clip begins.
- Open the Mac installation guide for the version offered in Settings. Check Windows upgrades with the previous release’s libraries in a temporary installation.

**En español** · Los subtítulos distinguen las lecturas que coinciden al redondear a milisegundos. La guía de Mac corresponde a la actualización anunciada. El paquete de Windows se prueba también con las bibliotecas de la versión anterior.

## [1.1.0-alpha.6] — Unreleased

### Dual recording during display stalls

- Keep up to seven recent network frames between display updates and collect pending images when recording stops. The viewer stays on the newest frame.
- Preserve the original timing of recovered images. Record source and time without borrowing later telemetry or detections. Distinguish those images from genuine gaps in the flight review.
- Keep recording while Map Studio is open, drain pending pictures before disconnecting and separate originals started in the same second. Discard old network pictures when switching back from HDMI.

**En español** · La grabación doble conserva hasta siete imágenes recientes entre refrescos del visor y recoge las pendientes al parar. Las imágenes recuperadas mantienen su hora, sin añadirles datos ni detecciones posteriores. La cronología distingue esas imágenes de los cortes de telemetría. La grabación continúa al abrir el mapa y separa los originales iniciados en el mismo segundo. Al volver de HDMI, el visor espera una imagen nueva.

## [1.1.0-alpha.5] — Unreleased

### Reviewing older flights and installing updates

- Keep the start of older recordings when video begins just before the journal. Keep unmatched clips in History. Omit photographs and sightings that cannot be attributed to one session.
- Show a standalone clip’s final reading on the map and charts when its timestamp matches the last video frame. Break the route and measurement lines at stale observations. Keep the recorded age available for diagnosis.
- Check for unintended downgrades in the local Mac installer. Enforce the Windows updater’s size limits before release and clean up the previous executable when restarting into the demo.

**En español** · Los vídeos antiguos conservan el inicio. La última lectura verificada sigue visible al terminar el vídeo. Las muestras caducadas interrumpen la ruta y las gráficas. Las fotos ambiguas se quedan en su carpeta. El instalador local de Mac comprueba la versión y Windows prepara la siguiente actualización también al reiniciar en la demo.

## [1.1.0-alpha.4] — Unreleased

### Reviewing the last frame and saving reports

- Hold the last recorded picture and keep subtitles available when the session ends on video. Preserve real gaps and trailing telemetry. Use the same rounded milliseconds on the playback clock, timeline, charts and map.
- Keep the viewer responsive while choosing a report destination. Discard an unconfirmed choice when switching flights. Protect journals in linked folders and preserve a file that appears while a new report is being generated.
- Drop stale or in-flight pictures after HEVC reference loss. Keep the current CPU decoder if a GPU probe expires while input is paused.

**En español** · El reproductor conserva el último fotograma si el vuelo termina con vídeo. Se pueden guardar subtítulos en ese instante. El selector de destino funciona en segundo plano y se protegen los diarios en carpetas enlazadas. Tras perder referencias HEVC se descartan las imágenes antiguas.

## [1.1.0-alpha.3] — Unreleased

### Live video and recording

- Show HEVC video on the CPU while Windows prepares D3D11VA. Switch only after the hardware decoder catches up with the live stream. Keep the software decoder if preparation fails or falls behind.
- Separate losses in the original recording, the video queue, reference recovery and display from paired MP4 recorder drops. See [Flight review](docs/flight-review.md) for what each counter measures.
- Reset the displayed frame rate when video stalls. Preserve the stream’s color metadata during GPU transfers.

**En español** · Windows empieza a mostrar vídeo mientras prepara la GPU. El diagnóstico distingue dónde se perdieron imágenes y el visor deja de mostrar los FPS antiguos cuando el vídeo se congela. Se conserva la información de color al transferir imágenes desde la GPU.

## [1.1.0-alpha.2] — Unreleased

### Flight review

- [Review a session](docs/flight-review.md) using the journal and the recorded frames together. Distinguish stale or missing telemetry from local recorder drops. Keep overlapping incidents visible and calculate them off the UI thread.
- Reopen the session if a selected MP4 changes. Report inconsistent clocks, protect the flight journal when saving and omit stale measurements from JSON and subtitles.
- Test local preview packages separately from signed stable releases.
- Open an offline Spain map copied between Windows and Mac, including existing downloads.

**En español** · El diagnóstico combina el diario y los fotogramas, distingue los descartes locales y mantiene visibles los avisos simultáneos. La exportación protege el diario original y omite lecturas obsoletas. Se pueden abrir los mapas de España guardados en el otro sistema.

## [1.1.0-alpha.1] — Unreleased

### Review a session

- Select an event in Player to inspect a recording gap, a telemetry gap or samples older than one second. A gap alone does not establish a connection failure.
- Move between Charts, Map and Player at the same point in time. Center the map on a recorded position when available.
- Save a local JSON summary with relative times. Altitude, speed and battery are optional. Save SRT telemetry for the active MP4 track. Neither export includes coordinates, images, identifiers or absolute dates.
- Reopen a changed CSV explicitly. Ambiguous recordings remain available separately. Incomplete recordings retain their original folders.

### Reliability

- The camera rejects stale frames. Sightings use the position associated with the image.
- Terrain downloads check tile data and cancellation. The profile shows approximate DEM resolution. Map exports handle the antimeridian.
- Model details open reliably. A normal shutdown waits for local executable replacement on Windows. The Mac update panel links to installation instructions.

**En español** · Cronología, mapa y gráficas sincronizados. Exportación local de resumen JSON y subtítulos SRT. Versión de desarrollo.

## [1.0.4] — 2026-12-14

**Windows x64** · Extract all of `Cometa-Windows-x64.zip` to a writable folder and start `cometa.exe`. The standalone EXE is an update for existing installations with matching libraries. Model weights are optional downloads.

**Apple Silicon Mac** · [Build and install 1.0.4 from source](https://github.com/josete734/cometa/blob/v1.0.4/docs/macos.md). The installer verifies the local build and saves the previous app. There is no notarized Mac download.

### Review a flight

- History, Charts and Player share a timeline. Open the [sample CSV](https://github.com/josete734/cometa/blob/v1.0.4/docs/examples/oaks.csv) and select 03:14 to inspect altitude, battery and the age of the last telemetry sample. Missing readings leave gaps.
- Switch between clean and HUD footage, pause or jump between clips. The player clears the image between recordings and marks approximate timing for older clips.
- Smaller windows have more room for map controls and mission details. Updated the seven interface languages and the bundled Chinese glyphs.

### Maps and field work

- Saved maps export to PNG or JPEG with georeferencing from either map view. Large previews and exports run in the background and keep the original file at full resolution.
- Reopen a plan, center the map on its points or save a separate copy. Replacing pending edits requires confirmation.
- Terrain profiles and warnings use the same samples across tile boundaries. Unknown terrain stays unknown. GPX and KML omit ambiguous elevation when the origin cannot be resolved.
- The forest panel reports green coverage using the ExG colour index, with resolution and source. Model suggestions remain separate from confirmed observations.

### Installation and scope

- Closing a CPU-based demo during startup cancels remaining imagery work. Concurrent views share the same photo until the last view closes.
- Cancelling or failing a model download keeps the previous file intact.
- Both Windows downloads have signed checksums covering file name and version. The in-app updater replaces only the executable.
- Live control and radio compatibility are unchanged. HEVC recovery was exercised with generated video. Physical flight and the original reported camera feed remain unverified.

**En español** · Historial, Gráficas y Reproductor comparten el tiempo de la sesión. Los huecos aparecen sin vídeo y el relieve sin cobertura queda indicado. Bosque separa la superficie verde de las detecciones del modelo. [Guía de instalación](https://github.com/josete734/cometa/blob/v1.0.4/docs/instalar.md).

## [1.0.3] — 2026-12-14

**Windows x64** · Download `Cometa-Windows-x64.zip` and extract the entire folder. Start `cometa.exe`. The standalone executable is for installations with the matching libraries.

**Apple Silicon Mac** · [Build and install from the 1.0.3 source](https://github.com/josete734/cometa/blob/v1.0.3/docs/macos.md). There is no notarized Mac binary. Rebuild if your local app shows 1.0.2.

### Live video

- Cometa discards damaged HEVC pictures and requests a fresh reference when decoding breaks. A recovery warning replaces misleading live status. A missing reference can still produce a “Could not find ref with POC” console message.
- A past queue overflow no longer keeps a recovered connection marked as poor. Local diagnostics retain the total number of discarded frames.

### Preflight

- On a DJI Neo without a controller, press **T** to verify keyboard input and review the separate on-screen confirmation. Check the home point and GPS warning. Without reliable positioning, do not rely on automatic return or the distance geofence.
- Preflight checks run again when you confirm. Loss of focus or stale telemetry cancels the prompt. Active video recovery takes priority over the GPS prompt.
- Keyboard takeoff was tested with simulated telemetry. HEVC recovery was tested with a generated stream and a deliberately missing reference. Physical flight and the original camera feed remain unverified.

## [1.0.2] — 2026-12-14

**Windows x64** · Download `Cometa-Windows-x64.zip`, extract all files to a writable folder and start `cometa.exe`. Includes FFmpeg and ONNX Runtime for CPU. Model weights download on request. Existing installations with the matching libraries can use the standalone executable.

**Mac with Apple Silicon** · [Build and install Cometa.app locally](https://github.com/josete734/cometa/blob/v1.0.2/docs/macos.md). There is no notarized Mac download.

### Mac and Windows

- A second click during connection keeps the pending pairing prompt open. Use Cancel to stop it. Cometa handles Bluetooth replies immediately and preserves a button confirmation arriving in the same notification. A device named only “NEO” needs additional Bluetooth evidence.
- Copied and saved diagnostics contain connection stages and counters. Raw logs remain local. Windows protects saved Wi-Fi credentials, Bluetooth identity and assistant keys with user-scoped DPAPI. macOS restricts credential files to the owner.
- The self-test distinguishes local UDP and video conversion from live hardware checks. Demo playback has a single Pause control. Connection messages and the player have updated translations.
- The macOS application bundle keeps downloaded models outside the app. A physical Neo retest on macOS is pending.

### Mac y Windows

- Un segundo clic conserva el emparejamiento en curso. Usa Cancelar para detenerlo. Cometa procesa de inmediato la respuesta Bluetooth y conserva la confirmación del botón aunque llegue en la misma notificación. El nombre «NEO» por sí solo ya no basta.
- El diagnóstico compartido solo contiene fases y contadores. Las credenciales se protegen mediante DPAPI en Windows y permisos privados en macOS.
- El autodiagnóstico distingue las pruebas locales del enlace real. La demo de vídeo tiene una sola pausa y se han revisado las traducciones del reproductor y la conexión.
- En Mac los modelos se guardan fuera de la aplicación. Queda pendiente repetir el emparejamiento con un Neo físico en macOS.

## [1.0.1] — 2026-12-14

### Fixes

- Cometa follows the system display language on startup and falls back to English for unsupported languages. Saved choices still take priority. Select **System** in **F6 → System → Language** to follow the device again.
- On macOS, Cometa now subscribes to Bluetooth notifications from the DJI Neo before pairing. The button prompt and connection messages are available in all seven interface languages.
- MAVLink safe mode blocks joystick transmission and arming while keeping telemetry available. The driver respects the autopilot’s preflight checks.

### Arreglos

- Cometa arranca en el idioma del sistema y usa inglés si ese idioma no está disponible. Conserva tu elección si ya habías guardado una. En **F6 → Sistema → Idioma**, elige **Sistema** para volver al modo automático.
- En macOS, Cometa se suscribe a las notificaciones Bluetooth del DJI Neo antes de emparejarlo. El aviso del botón y los mensajes de conexión están disponibles en los siete idiomas de la interfaz.
- En modo SEGURO, MAVLink mantiene la telemetría y bloquea el envío de los ejes del mando y las órdenes de armado. El controlador respeta las comprobaciones previas del autopiloto.

## [1.0.0] — 2026-12-14

### Cometa for Windows

Cometa 1.0.0 delivers the complete ground-station experience in one unified release: a sleek, responsive UI across all resolutions (`960×600` to 4K HiDPI) with refined control density (`34 px` secondary pills, `38 px` standard inputs, `44 px` touch targets in the flight cockpit), a compact navigation sidebar (`168–198 px`), and a 2-column **Model Store** with a clean size dropdown (`N / S / M / L / X`). The fullscreen **Map Studio** (`Shift+M`) and **F4 → Map** feature Apple Maps–style floating controls, a live 1-click **Map | Satellite | Orthophoto | Topo | Relief** switcher with contextual 4K loading, city search, 4K/8K orthophoto mosaics, offline DEM terrain relief, an A/B split-curtain comparator, a waypoint mission planner with elevation profiles, GPX/KML export and ground-only MAVLink mission upload (`MISSION_ITEM_INT`), and 1-click forest canopy vigor analysis. Missions include a synchronized video + telemetry **Player** (`F4 → Player`), live **PCM audio alerts** (`PlaySoundW`), an automatic **Battery Log**, a guided read-only USB bench **Failsafe Wizard**, full **Legion Go** gamepad navigation in Map Studio, 7-language i18n coverage, and strict **Ed25519** release signature verification (`ring`) with zero new external crates.

### Cambios

- **Sistema de diseño unificado y UX/UI refinada.** Controles secundarios a `34 px`, estándar a `38 px` y cabina táctil a `44 px`; barra lateral más fina (`168–198 px`); pantalla de espera equilibrada; tienda de modelos en 2 columnas (`ui.columns(2)`) con desplegable de tamaño (`N / S / M / L / X`) y borrado en dos pasos; historial de misiones maestro-detalle con vista previa clicable y filtro de galería preciso; y guardias automáticas de tokens, densidad táctil, estabilidad (`Mutex` multilínea / `spawn`) y cobertura i18n en los 7 idiomas.
- **Estudio de Mapas a pantalla completa (`Shift+M`) y `F4 → Mapa` estilo Apple Maps.** Lienzo 100 % viewport con caché GPU LRU (≤ 256 MB / 8 hojas) con mipmaps trilineales, píldora flotante superior en 1 fila, selector inferior en vivo en 1 clic (`Mapa | Satélite | Ortofoto | Topo | Relieve`) autoajustado a los 7 idiomas con descarga rápida en 4K, pila vertical flotante (`+`, `−`, `●`, `›/‹`), buscador de lugar (`Buscar lugar`), mosaicos 4K/8K (JPEG calidad 90 / PNG), exportación con world file (`.pgw`/`.jgw` + `.prj` EPSG:3857) y comparador A/B con cortina arrastrable.
- **Relieve DEM, Planificador de Misiones, MAVLink y Bosque en 1 clic.** Descarga y sombreado de teselas Terrarium DEM sin conexión, elevación MSL bajo el cursor (incluyendo `0 m` en costa), editor de waypoints con rejilla boustrophedon, perfil de elevación (`egui_plot`) con alertas de despeje del terreno, exportación GPX 1.1 / KML 2.2, subida MAVLink (`MISSION_COUNT → MISSION_REQUEST_INT → MISSION_ITEM_INT → MISSION_ACK`) estrictamente bloqueada en vuelo, guía pasiva en el minimapa y análisis forestal en 1 clic con PNG etiquetado (`ab_glyph`).
- **Reproductor sincronizado, Audio en vuelo, Baterías automáticas y Failsafe en banco.** Reproductor de vídeo + telemetría CSV en `F4 → Reproductor` (con control de generación y sin reintentos infinitos en error), 6 alertas sonoras sintetizadas en PCM (`PlaySoundW` en Windows / `afplay` en macOS) cableadas por flanco a despegue, aterrizaje, fauna, batería baja, pérdida de enlace y terreno, diario local de baterías (`batteries.json`) con registro automático de ciclos y mínima por celda al cerrar cada vuelo real, y asistente guiado de failsafe de 4 pasos 100 % solo lectura en el Banco USB.
- **Mando Legion Go y actualizador Ed25519 estricto.** Control completo del Estudio de Mapas con mando (`LB/RB`, sticks, `Y`, `B`) y leyenda contextual en la esquina superior derecha sin colisiones; verificación criptográfica Ed25519 estricta (`ring`) sobre `cometa.exe.sha256.sig` con fallo cerrado e instalación verificada de `cometa-runtime.tar.gz` (solo `*.dll` planas, sin traversal ni symlinks, tope 250 MB).

## [0.12.0] — 2026-12-14

### Cometa for Windows

Maps and orthophotos step up to native 4K and stitched 8K. In **F4 → Map**, you can now download 1K, 2K, 4K (default) or stitched 8K (2×2) WMS sheets in JPEG or PNG for the standard layer span or the visible area, preview the exact capture frame on the canvas, track or cancel transfers live, and reopen, export (PNG/JPEG) or delete saved sheets directly. Offline vector cartography and the HUD minimap now render at HiDPI with trilinear mipmaps, zone extracts reach **House (z15)**, and PDF reports fall back to offline vector maps when no orthophoto covers the track. Under the hood, this release removes Wi-Fi probe lock stalls during disconnect, closes WinRT BLE devices and sessions cleanly, aligns GPS takeoff and Neo landing gates, hardens the USB bench UART parser, and clears up five confusing menu states across all seven languages.

### Cambios

- **Descargador de mapas WMS en 4K y 8K cosido (`F4 → Mapa`).** Nuevo selector de resolución (**1K · 1280**, **2K · 2048**, **4K · 4096** por defecto y **8K cosido · 8192** en mosaico 2×2), formato (**JPEG** o **PNG**), cobertura (**Área estándar** o **Zona visible** con marco punteado en el mapa), lectura previa en `m/px` corregida por latitud y progreso cancelable con `Transfer`. Las texturas se suben con mipmaps y se adaptan al límite `max_texture_side` de la GPU.
- **Gestión de mapas guardados.** Las tarjetas de **Mapas guardados** muestran capa, dimensiones, formato, resolución, tamaño y antigüedad, y permiten abrir, exportar a **PNG** o **JPEG** (en `exports/`) y borrar con confirmación en dos clics.
- **Cartografía HiDPI, minimapa nítido y nivel Casa (`z15`).** La cartografía vectorial sin conexión escala con el factor de pantalla (`render_scaled` hasta `4096×2560`, minimapa hasta `2048 px`) con mipmaps trilineales, añade el nivel **Casa (`z15`)** para zona visible y evita relanzar hilos cuando una vista no es renderizable.
- **Informe PDF con respaldo vectorial sin conexión.** `report.pdf` elige la hoja WMS más nítida disponible y, si ninguna cubre la ruta, genera un fondo vectorial local con Protomaps / Natural Earth, además de plegar comillas y guiones tipográficos a WinAnsi.
- **Radio, BLE, control y banco USB.** La sonda RF y `disconnect()` ya no compiten por el mutex de Wi-Fi durante `netsh` y se enmascaran los perfiles posicionales; WinRT BLE cierra `GattSession` y `BluetoothLEDevice` al parar o reintentar y reconoce UUID `0xFFF0`; el umbral GPS muestra el mismo tope de 6 satélites que aplica; Neo unifica las precondiciones de aterrizaje; el banco USB reinicia el parser MSP antes de escribir y detecta mejor puertos ocupados en Windows.
- **Menús más claros y traducciones al día.** Perfiles de vuelo etiquetados como valores guardados, explicación del Asistente arriba sin duplicados, botones de desconectar/reemparejar coherentes sin enlace, nota de ubicación local corregida en las 7 lenguas, contador de errores `99+`, diálogo de confirmación con scroll y 19 nuevas cadenas en los 7 idiomas.

## [0.11.2] — 2026-12-13

### Cometa for Windows

A little housekeeping before the first real bench session. The USB bench no longer raises
the serial DTR line when it opens a board, because on an unknown controller a DTR pulse
can reset it and wake firmware you did not ask for. The old Python prototype is gone
(2.8 MB, nothing used it) and the bench checklist is now also in English.

### Cambios

- **El banco no toca DTR al abrir.** Antes ponía DTR a `true`; ahora a `false`, como la
  puerta de puertos. En una controladora desconocida un pulso de DTR puede reiniciarla o
  sacarla del modo en que esté. Sigue sin abrirse nada hasta pulsar **CONECTAR**: listar
  los puertos no abre ninguno.
- **Fuera el prototipo Python.** Se retira `port-base/` (ally-neo 1.7.2, 2,8 MB y 102
  ficheros) que nada usaba en tiempo de ejecución ni en el CI. El código sigue en el
  historial de Git y los comentarios que lo citaban se han reescrito.
- **Guía del banco en inglés** (`docs/en/bench.md`), enlazada desde el README y el índice
  de documentación.

### Dependencias

- Sin cambios.

## [0.11.1] — 2026-12-13

### Cometa for Windows

A blackbox download that the flight controller cuts short is now rejected instead of
being saved as if it were complete. Cometa used to break out of the read loop when the FC
stopped answering before the size it had announced, and still marked the file
`SHA-256 verified`; now it stops with «Descarga incompleta» and never writes a partial
`.bbl`.

### Correcciones

- **Descarga de la caja negra truncada.** Si la FC deja de devolver datos antes del
  tamaño que anuncia `DATAFLASH_SUMMARY`, la descarga falla con el total real y el
  fichero no se escribe en disco. Antes quedaba un `.bbl` parcial con el sello de
  verificado.
- Las rutas de ejemplo de los tests pasan a `C:\Users\Default\…`, para no llevar una
  ruta de perfil personal en el repo público.

### Dependencias

- Sin cambios.

## [0.11.0] — 2026-12-13

### Cometa for Windows

The USB bench now covers the whole checkup. Plug a Betaflight board in and Cometa reads
its state, sensors, attitude, arming flags, battery, flash usage, modes, features and
failsafe — and downloads the blackbox log with a SHA-256, without ever writing to the
flight controller. A guided axis test walks you through tilting the drone. The simulator
also gains a **Meteor75 Pro P1 / HD** profile with the real Betaflight 4.5 ACTUAL rates
(720/720/540 °/s), Angle at 60° and Acro, a fixed whoop camera with adjustable tilt and a
Practice page.

### Novedades

- **Banco USB completo (solo lectura).** Además de lo que ya mostraba, comprueba modos,
  features, puertos serie y failsafe contra el perfil del dron, avisa si el firmware está
  por detrás, reencuentra el puerto tras una reenumeración (primero por hash de serie y
  luego por VID:PID) y descarga la caja negra por MSP en bloques de 4 KiB con SHA-256 y
  troceo en registros. Nunca borra la flash, nunca entra en CLI y nunca escribe en el FC.
- **Test guiado de ejes.** Seis pasos que te piden inclinar y girar el dron y comprueban
  que cada eje responde con el signo correcto; detecta ejes invertidos o cruzados.
- **Perfil Meteor75 Pro P1 / HD en el simulador.** Tasas ACTUAL de Betaflight 4.5 tomadas
  del volcado del dron, Angle a 60° con ganancia 5 s⁻¹ y Acro, cámara fija sin cardán con
  inclinación y FOV ajustables. Se elige en **AJUSTES › Práctica**, junto con la calidad
  GPU; los cambios solo afectan a la sesión de práctica.
- **Volver al claro** tras un choque, y la ortofoto de la demo limpia de copas y sombras
  bajo los árboles 3D.
- **Guardián de coherencia de la documentación** (`docs_coherence.rs`): falla el CI si
  README, guías o web vuelven a prometer atajos o versiones que ya no existen.

### Dependencias

- Sin cambios.

## [0.10.0] — 2026-12-13

### Cometa for Windows

The demo now flies over real ground. The simulator's camera shows IGN's PNOA aerial
photo of a dehesa north of Madrid, where the demo drone now takes off: holm oaks, dirt
tracks and clearings instead of drawn fields. The photo ships inside cometa.exe and works
offline. The credit «PNOA · IGN / CNIG · CC BY 4.0 scne.es» stays on the video while the
simulator camera is on screen.

### Novedades

- **Suelo real en el vuelo simulado.** La cámara del simulador muestra la ortofoto PNOA
  del IGN en vez del paisaje dibujado, y el despegue de la demo pasa de la Puerta del Sol a
  un claro junto a un camino en una dehesa al norte de Madrid. La foto va dentro de
  cometa.exe (3,3 MB) en tres niveles de detalle: unos 520 m alrededor del despegue a
  23 cm por píxel, 1,6 km a 91 cm y 6,5 km a 3,6 m. Más allá, el terreno se funde con su
  color medio y la bruma. Encinas y caminos son reales, pero se ven planos, y al volar muy
  bajo un grano fino sustituye al detalle que la foto no tiene.
- La atribución «PNOA · IGN / CNIG · CC BY 4.0 scne.es» aparece abajo a la izquierda del
  vídeo mientras se ve la cámara del simulador. `scripts/build-demo-ortho.py` regenera las
  imágenes desde el servicio WMTS del IGN.

### Dependencias

- Sin cambios.

## [0.9.0] — 2026-12-13

### Cometa for Windows

The demo is now a flight you can fly. Take off with **Y**, fly with the sticks or the
keyboard and land with **B**: the simulated drone has inertia, wind and a draining battery,
moves on the minimap and the HUD, and its camera draws fields, roads and trees as it flies.
Cometa also works with any controller and with RC radios in joystick mode (EdgeTX,
Radiomaster): a wizard in **Mando** (F5) asks you to move each stick and press each control,
then saves the mapping for that controller.

### Novedades

- **Vuelo simulado en la demo.** Sin dron ni conexión: **Y** despega, los sticks (o
  WASD y las flechas; **T** despega y **L** aterriza en el teclado) mueven el dron, **B**
  aterriza, **Vista** mantenido 1 s fuerza el aterrizaje y **Menú** alterna SPORT. El
  simulador tiene inercia, viento con rachas y consumo de batería, y aplica las reglas de
  Ajustes: aterrizaje automático por batería (subir el gas lo cancela una vez), aterrizaje
  forzoso al 3 %, geocerca y techo de 120 m. **VOLVER A CASA** sube a 30 m (o a la altura
  de la geocerca, si es menor), vuelve al punto de despegue y aterriza; un stick a fondo
  la cancela. El minimapa y el HUD siguen al dron, y la cámara del
  simulador dibuja el campo en tiempo real. Los vídeos de bosque, fauna e incendio siguen
  en **Conexión › Modo demo** (**ORIGINAL** o **ELEGIR VÍDEO…**).
- **Cualquier mando o radio.** **Mando** (F5) lista los mandos conectados y permite elegir
  con cuál volar (**USAR ESTE**). Un mando desconocido o una radio se configuran con el
  asistente: mueves los sticks hasta los topes, marcas cada dirección y pulsas el botón o
  el interruptor de cada acción (despegar, aterrizar, aterrizar ya, sport, foto, vídeo y
  gimbal). Admite radios EdgeTX o Radiomaster en modo joystick por USB, también con el gas
  sin muelle: el centro queda a media carrera, y al conectar la radio Cometa no la usa
  hasta que ese gas se mueve, para no volar con un gas supuesto. El perfil se guarda por
  mando en `mandos.json` y **BORRAR PERFIL** recupera la asignación estándar. Con un dron
  conectado no se puede cambiar ni el perfil ni el mando activo, y el mando nuevo espera a
  que los sticks estén centrados.
- **Salir de la demo** desde **Conexión** y desde el menú lateral.

### Corregido

- Windows: descargar un modelo o un mapa ya no falla con «Acceso denegado» (error 13) al
  validar el archivo recién bajado. Una descarga interrumpida ya no bloquea las siguientes,
  y bajar otro tamaño de un modelo ya no cambia el que está en uso.
- La detección por CPU usa dos hilos y deja libres los núcleos del vídeo, la interfaz y los
  sticks. Un fallo de la GPU recarga el modelo, y parar la detección ya no congela la
  interfaz mientras se compila un modelo grande.
- Las grabaciones usan MP4 fragmentado: si se corta la batería o la app se cierra, lo
  grabado hasta ese momento se puede reproducir y aparece en la lista de vuelos.
- Si la ventana deja de dibujarse, el teclado deja de mover el dron a los 250 ms, y si la
  interfaz falla el motor envía sticks en neutro hasta cerrar.
- ELRS tolera esperas breves del puerto USB sin dar el enlace por perdido.
- Los ajustes se escriben en disco antes de sustituir el archivo, la carpeta de vuelos vuelve
  a la local si falta la tarjeta, y el exe sin consola lee bien la salida de `netsh` con
  tildes.
- Los avisos largos terminan en «Detalle en Registro» en vez de cortarse a media frase, un
  vídeo de demo 4K se reduce al ancho de la pantalla y, si la ventana no puede abrirse, el
  motivo queda en el registro.

### Dependencias

- Sin cambios.

## [0.8.0] — 2026-12-13

### Cometa for Windows

Cometa no longer ships or pre-installs vision models. The **Model store** (F2) downloads
each one only when you press it, from the latest revision its publisher has on Hugging
Face, checks the size and SHA-256 published for that file and, when its hash is not
already in the catalogue built into Cometa, runs it once on your computer before keeping
it. Choose between five YOLO26 sizes and see straight away whether a size is a good fit
for your device. Offline maps start in Spain and cover the world, a minimap shows the
drone, the pilot and the take-off point over full-screen video, and the last known drone
position is saved every second.

This release also includes the full-window menu, the editable HUD, the field demo and the
seven interface languages of the 0.7.0 preview, which was not published on its own.

### Novedades

- **Tienda de modelos sin modelos incluidos.** Cometa no trae ningún modelo. Al pulsar
  **Descargar**, consulta la última revisión publicada en Hugging Face, comprueba el tamaño
  y el SHA-256 que publica el repositorio para ese archivo. Si su hash no está ya en el
  catálogo incluido en Cometa, hace además una inferencia de prueba con ONNX Runtime antes
  de guardarlo. Si algo falla, se descarta y se conserva el modelo
  anterior. **Buscar actualización** repite la consulta y borra la revisión sustituida.
- **Cinco tamaños de YOLO26** (n 5 MB, s 38 MB, m 82 MB, l 100 MB, x 223 MB) y PlantVillage
  en FP32 o INT8. Al elegir un tamaño, Cometa calcula en segundo plano la memoria libre y
  los núcleos del equipo y muestra una recomendación: **Recomendado**, **Viable** o
  **Poca memoria libre · puedes probarlo**. Tras la descarga se mide la inferencia sobre
  la imagen de ejemplo.
- **Posición del piloto** en Ajustes › Seguridad: receptor GNSS USB con NMEA (detección
  automática de u-blox, Septentrio y NovAtel, o búsqueda en todos los puertos) con
  precisión RTK si el receptor la da, y la ubicación de Windows como alternativa opcional.
  Cometa no envía la posición a ningún sitio; la ubicación de Windows puede consultar el
  servicio de ubicación de Microsoft.
- **Minimapa** en el vídeo a pantalla completa (F8): dron, piloto, despegue, distancia y
  rumbo sobre los mapas descargados. Es un elemento más del HUD en F6 › Vídeo y no se graba
  en `hud.mp4`. Al perder el enlace marca la última posición y la franja de aviso indica
  distancia y dirección desde ti y desde el despegue.
- **Última posición del dron** cada segundo en `ultima-posicion.json` y en
  `posiciones-AAAA-MM-DD.csv` dentro de la carpeta de vuelos, para encontrarlo si se pierde.
  En la demo no se escribe.
- **Mapas sin conexión** en F4 › Mapa: el mapa abre en España, busca ciudades sin internet y
  descarga **España completa** (península, Baleares, Canarias, Ceuta y Melilla) o la **zona
  visible** en varios niveles de detalle. **Calcular tamaño** indica el espacio necesario
  antes de descargar. Datos de OpenStreetMap a través de Protomaps; vista general de
  Natural Earth incluida en el ejecutable.
- Traducciones revisadas al inglés, francés, alemán, ruso, catalán y chino simplificado,
  incluidas las pantallas nuevas.

### Corregido

- Los modelos YOLO26 de onnx-community (salida DETR con 300 consultas) se decodifican y
  ya no fallan con «Salida ONNX incompatible». Un mismo animal ya no aparece dos veces
  con dos clases distintas.
- El aviso de «Cometa ya está abierta» respeta el idioma elegido.

### Dependencias

- Nuevas: `pmtiles`, `fast-mvt`, `tiny-skia`, `fs2` y `sysinfo`. `flate2`, `tempfile` y
  `bytes` pasan a ser directas, la app usa `serde` y `serde_json` directamente y
  `serde_json` activa `float_roundtrip` para conservar exactas las coordenadas. El crate
  `windows` añade la característica `Devices_Geolocation`.
- `ab_glyph` escribe las etiquetas de las detecciones en el vídeo grabado y la característica
  `jpeg` del crate `image` lee las fotos de ejemplo de la tienda y las que analizas.

## [0.7.0] — Vista previa sin publicar, incluida en la 0.8.0

### Field preview

- Full-window menu and an optional full-screen video layout with a minimal HUD (F8).
- Offline forest, wildlife and fire footage (F9). Guide labels are separate from live ONNX results.
- A local model library (F2), verified downloads for YOLO26n RGB and a language selector.
- Separate HDMI capture and CRSF diagnostics. Physical validation with the P1 receiver and radio is pending.

### Novedades

- El menú ocupa la ventana completa. F8 amplía el vídeo y Esc recupera la vista anterior.
- F9 reproduce bosque, bisontes, humo y fuego sin conectar un dron. Los botones del vídeo permiten pausar y saltar de escena.
- F2 muestra qué modelos hay instalados, su integridad y el estado del motor de visión.
- El menú permite elegir español, inglés, francés, alemán, ruso, catalán y chino simplificado.
- En Windows se enumeran las capturadoras DirectShow. La radio arranca en SEGURO en cada conexión.
  Sigue pendiente la prueba física de la cadena de vídeo y control BETAFPV.

## [0.6.0] — 2026-12-12

### Cometa for Windows

The new flight deck keeps warnings visible while you use the menu. Search all six settings categories, filter logs by time or message, and compare charts along a shared Replay timeline.

To upgrade from 0.5.0, open **Ajustes › Actualizaciones**. In 0.6.0, updates and diagnostics are under **Ajustes › Sistema**. Keep your existing FFmpeg 9.1 DLLs.

### Interfaz

- Nueva pantalla de inicio con conexión automática y acceso a los demás enlaces.
- Cabina en negro y grafito con controles táctiles, unidades junto a cada cifra
  y avisos visibles al abrir el menú. La barra identifica la demo como DEMO
  y las conexiones CRSF como ELRS.
- Navegación con F1…F7 y seis categorías en Ajustes. La búsqueda funciona
  entre categorías e ignora las tildes. Las novedades están en Ajustes › Sistema.
- Registro permite buscar por hora o mensaje y combinarlo con el nivel mínimo.
  Replay muestra duración, muestras y un cursor de tiempo común a las gráficas.
- Mando refleja cómo asigna los sticks cada enlace. El Asistente distingue
  entre Ollama local y los proveedores externos antes de elegir modelo.

### Corregido

- La demo de Visión identifica las detecciones simuladas como animales
  cuando el modo elegido incluye esa categoría.
- Arranque sin conexión en compilaciones de depuración y recortes de los
  botones de recuperación en la ventana de 960 × 600.
- Los textos largos de conexión y prevuelo se desplazan sin mover las
  acciones de recuperación ni los botones de aterrizaje.
- Los avisos de GPS muestran el tiempo configurado. El aviso por falta de
  mando ya indica el requisito de XInput.
- ELRS muestra la telemetría y el estado de SEGURO fijado al conectar,
  sin proponer una recuperación por Wi-Fi. Se identifica como **Gas mínimo**
  la acción de la tecla L en ese enlace.
- La búsqueda de puertos y capturadoras se ejecuta en segundo plano y
  conserva los resultados vacíos hasta que se pulse Buscar. Cuando hay varios
  puertos serie, Cometa espera a que elijas uno.

### Actualización desde la 0.5.0

Abre **Ajustes › Actualizaciones** con el dron desconectado. Se conserva la instalación de FFmpeg 9.1. La descarga incluye el ejecutable de Windows y su suma SHA-256. Las DLL y los modelos se instalan por separado.

## [0.5.0] — 2026-12-11

### Añadido
- **AJUSTES › Acerca de**: versión y commit, ruta del programa, qué librerías
  (ONNX Runtime, DirectML, FFmpeg) y modelos encuentra, carpetas de datos,
  enlace al repositorio y nota de privacidad.
- **Novedades de cada versión** y **licencias** (incluida la OFL de Geist),
  dentro de la app y sin conexión.
- **COPIAR DIAGNÓSTICO** en Acerca de: el diagnóstico sustituye la carpeta de
  usuario por `%USERPROFILE%` para poder pegarlo sin datos personales.
- AJUSTES › Actualizar muestra las notas de la versión nueva antes de
  instalarla y deja apagar la búsqueda al arrancar («Buscar al arrancar»).
- El botón MENÚ avisa con «NUEVA» cuando hay una versión disponible.

### Cambiado
- La demo (`--demo`) arranca sin SEGURO, como un vuelo de muestra.

## [0.4.1] — 2026-12-11

### Cambiado
- **Siempre arranca en SEGURO**: ningún mando llega al dron hasta que quites
  SEGURO a mano en esa sesión. Ya no se recuerda el estado del último cierre.
- **Vuelo sin GPS, solo para la sesión**: se confirma en cada despegue sin GPS
  y deja de guardarse. Desaparecen el interruptor de AJUSTES › Seguridad y el
  botón «SIN GPS: ACTIVAR» del HUD; DESPEGAR SIN GPS lleva a la confirmación.
- Betaflight y MAVLink aparecen como «próximamente» en CONEXIÓN: los drivers
  existen pero aún no se pueden conectar desde la app.

### Arreglado
- Con «Vuelo sin GPS» activo, DESPEGAR despegaba sin GPS **sin pedir
  confirmación**. Ahora siempre la pide.
- El botón Y del mando tampoco despega sin GPS: sin GPS solo se despega desde
  la pantalla, con su confirmación.
- El modo sin ventana (`--headless`) también arranca en SEGURO; `--dry` queda
  sin efecto.
- Un 403 de GitHub (límite de consultas) se explica en vez de mostrar el código.
- `crash.log` guarda la versión y la traza, y se aparta al pasar de 1 MB.

### Interno
- La release no se publica si fallan el formato, clippy o los tests en Windows.

## [0.4.0] — 2026-12-11

### Añadido
- **Actualizaciones desde la app**: AJUSTES › Actualizaciones busca la última
  release en GitHub al arrancar, descarga `cometa.exe`, comprueba su SHA-256 y
  lo cambia por el actual; REINICIAR AHORA abre la versión nueva. Bloqueado con
  el dron enlazado o en vuelo. Solo cambia el exe: DLL y modelo se quedan.
- **Releases automáticas**: al subir un tag `vX.Y.Z`, GitHub Actions compila el
  exe de Windows y lo publica con su `.sha256` (falla si el tag no coincide con
  la versión del workspace).
- **Drivers**: ELRS/CRSF por serie (400k/921k), Betaflight/MSP y MAVLink
  (ArduPilot/PX4 por UDP, SITL), tras el trait multi-driver. Sin verificar aún
  con hardware real.
- **CONEXIÓN con selector de marca** (DJI Neo, ELRS, Betaflight, MAVLink).
- **Vídeo externo** de un VRX por capturadora HDMI-USB, con HUD, detección y
  grabación encima.
- **VISIÓN** (antes FAUNA): varios modelos a la vez, `imgsz` por modelo y
  precarga al arrancar.
- **Demo con vídeo real** elegible desde AJUSTES (`COMETA_DEMO_VIDEO`).
- **Gimbal por la rueda** trasera derecha del mando.

### Cambiado
- Revisión completa de la UI: HUD anclado al rectángulo del vídeo y sin sticks
  duplicados, menú con un solo marco y columna compacta, ATERRIZAR YA entero a
  960×600, búsqueda de AJUSTES sin acentos, CONEXIÓN con la acción principal
  primero, REGISTRO/REPLAY/MANDO/VISIÓN/ASISTENTE más densos.
- Acento blanco absoluto y logo de cometa legible a 26 px.
- La versión del binario pasa a ser la de la release (era 0.1.0 por error).

### Arreglado
- La escalera de cabeceo ya no pisa la cinta de rumbo.
- En demo, el botón de armado muestra SEGURO/ARMADO en vez de «SIMULADO».
- Locks envenenados de la UI ya no tumban la app.
- `cargo test -p cometa-core --no-default-features` vuelve a compilar.

## [0.3.0] — 2026-12-08

### Añadido
- **Rebranding "Cometa"**: el nombre corto es Cometa a secas (sin RS). El paquete,
  el binario y la carpeta de datos `cometa-rs` se mantienen como alias de
  compatibilidad para no perder datos de campo ya guardados.
- **Arquitectura multi-drone**: nuevo trait `DroneDriver` en `crates/core/src/driver.rs`
  (capacidades opcionales: telemetría, sticks, comandos, vídeo, failsafes). El driver
  DJI Neo 1 (el único verificado en campo) vive ahora en `drivers/neo.rs`; los drivers
  Betaflight/MSP y MAVLink entran como stubs tipados para v0.3.1+.

## [0.2.0] — 2026-12-08

### Añadido
- **Gate de despegue por GPS (F1.9)**: exige ≥12 sats estables 10 s (configurable
  con steppers en AJUSTES; 6-11 avisa sin bloquear, <6 bloquea como siempre).
- **Perfiles de vuelo**: presets primer-vuelo/fauna/bosque + guardar como perfil
  custom (hasta 8) con aplicación en caliente.
- **Informe de vuelo**: `.md` automático al detener la sesión (duración, batería,
  alt/dist/vel máx, avistamientos, incidencias WARN+).
- **Banco de failsafes** (`--firefight`): 5 casos simulados contra el motor real,
  31 checks PASS/FAIL sin dron.
- **Decodificación por GPU**: D3D11VA en Windows con fallback automático a
  software; `--sw-decode` y `hw=d3d11va|sw` en el heartbeat para A/B en campo.
- **Datos en unidad extraíble**: REC/CSV/fotos/pcap/informes van a la primera
  unidad removible conectada con fallback local; override en ajustes.
- **REC HUD**: indicador ● parpadeante + cronómetro; tecla `R` alterna en caliente.
- **Navegación por teclado**: F1-F6 para las pestañas; ayuda contextual en la
  barra inferior; `R`/`K`/`H`/`M` sin ratón.
- **Backend BLE WinRT** en Windows: MTU real del GattSession (btleplug hardcodea
  20 y troceaba el frame de pairing — verificado en campo hasta vídeo).
  btleplug sigue en macOS/Linux.

### Corregido
- CCCD duplicado en Windows (0x80650080 al suscribir fff4).
- DRIVE_REMOVABLE (2, no 3) y raíz de unidad Windows tratada como sistema — los
  datos de vuelo ya van a la microSD.
- Colisión de mando por id bajo en sesión activa; chequeo de batería pisado en
  el merge del GPS gate.

## [0.1.0] — 2026-12-07

### Añadido
- Port completo de Cometa (ally-neo 1.7.2, Python) a Rust sin cambios funcionales.
- Motor de sesión con protocolo DUML/SWUDP/WLM 0x51 verificado byte a byte con
  capturas reales de un DJI Neo 1.
- UI egui/eframe con renderer glow, HUD de vuelo, 6 pestañas y replay de CSV.
- BLE QuickConnect GATT 0xFFF0 (btleplug), Wi-Fi oculto por netsh, mando
  XInput/gilrs.
- FAUNA: detección en vivo con ONNX (DirectML / CPU), avistamientos con foto +
  GPS + JSON y pestaña propia.
- HID de la Legion Go: aviso MANDO MUDO por interfaz de fabricante 0xFFA0.
- `cometa --usb`: credenciales Wi-Fi del dron por USB-C (DUML bulk, nusb).
- `cometa forest analizar`: análisis forestal offline (copas, NDVI/ExG,
  world files) verificado contra el original.

### Fuera de alcance (documentado)
- Instalador Inno Setup del original (el port es un `.exe` portable).
- Pipeline de DeepForest (Python): la entrada en Rust son predicciones JSON.
- Descarga de medios por HTTP: desactivada como en el original.
