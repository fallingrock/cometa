# Cometa · Field preview

[Castellano](#guía-de-campo) · [Compatibility](COMPATIBILITY.md) · [Model registry](MODELO-REGISTRO.md)

For Cometa 1.13.4 on [Windows x64](en/install.md) and [Apple Silicon Macs](macos.md). On some Mac keyboards, hold **Fn** when using a function key.

| Key | Start here |
|---|---|
| **F1** | Check radio, telemetry, controller and video separately in **BETAFPV → Lab**. |
| **F2** | Open the **Model store**. Download a model, then try a sample, a local photo or the current frame. |
| **F4** | Review sessions, prepare offline maps and export a field report. |
| **F7** | Under **Video**, arrange the HUD and choose a recording mode. Under **Safety**, set up the pilot position. |
| **F8** | Switch between the Viewer and the Cockpit. |
| **R** | Start or stop recording. The offline demo simulates this action. |
| **F10** | Rehearse Follow me, Watch or Scan in the simulator; a fixed sample count is also available. |
| **Shift+E** | [Rehearse a broadcast](en/use.md#broadcast-rehearsal) using a dummy destination. No video is sent. |

## Try it without hardware

Open **Fly in simulator** on the home screen or press **F9**. The demo starts in a stable hover and runs offline: move the sticks to fly and **B** lands. **Simulator examples** opens the **Forest**, **Wildlife** and **Wildfire** chapters — smoke begins at 20 seconds and flames at 24 seconds — and hides the flight instruments over those clips. **Esc** opens **Pause**: **Continue**, **Restart**, **On ground**, **Simulator examples** and **Exit demo**. **F9** also exits the demo. Settings changed inside the demo are not saved, except the language; the demo rehearses with your real geofence and stick setup. **F7 → Video** lets you disable the guide or open your own local file.

![Viewer with the minimap, instruments, pause and exit controls in the simulator](../site/grafito/visor-en.webp)

- **F8** switches between the Viewer and the Cockpit; in the demo, the Viewer shows **LAND** and **Exit demo**. **M** opens the full menu. In the demo, **Esc** opens **Pause**; outside it, **Esc** dismisses the active dialog, then the menu, then the immersive view, and the previous window mode is restored. **F11** toggles full screen.
- Cometa follows your system language by default. In **F7 → System → Language** or at the bottom of the left column, choose **System** or select Spanish, English, French, German, Russian, Catalan or Simplified Chinese. The choice is saved locally. Technical log messages and release notes may still use Spanish.
- **F9** ends the demo. Demo telemetry is simulated. The app blocks new hardware connections and sighting records in this mode. Exit the demo before trying the capture device.

### Check the simulator in Cometa 1.13.4

In **F9 → F7 → Meteor75 · Manual ELRS**, select the ground start, center the sticks and press **Start climb**. The command starts at minimum. Increase throttle gradually and release to retain the level. Full down locks minimum until landing and a new start. Wind is off initially. Compare with assisted Angle to see how vertical assistance changes training. The simulation uses approximate physics. It cannot certify hover throttle or trim.

Practice uses the GPU by default and switches to CPU if the renderer fails. To measure UI frame intervals without a screenshot, set `COMETA_BENCH_FLIGHTS=30` and run Cometa with `--demo` for at least 30 seconds. Open `pipeline-p95.json` in the settings folder. This measures the window, separately from the 3D camera.

For a 30-second scripted route, quit Cometa and run `.\cometa.exe --demo-bench 30` in PowerShell from the Windows app folder. On Mac, open Terminal and run `/Applications/Cometa.app/Contents/MacOS/Cometa --demo-bench 30`. If you installed it for your account only, start the path with `~/Applications/`. The app closes when the test ends. Set `COMETA_RENDERER=cpu` to test the CPU camera explicitly.

In the settings folder, `demo-bench.json` reports route time (`simulated_s`), time between the first and last images excluding pauses (`active_wall_s`) and the frame rate received by the interface (`observed_fps`). `p95_ms` is the 95th percentile of the time between images in both modes, so they can be compared; `sample_kind` tells you which one ran: `page_frame_interval` when the page draws the camera with the GPU, `cpu_frame_interval` when the CPU does. A long stall advances the route by at most 250 ms. The remainder appears in `dropped_time_s`.

## Tell a guide from a detection

The **GUIDE** tag marks a timed annotation. Turn on **Vision** to hide all guide boxes. Cometa ships without models. Without one, **F2 → Live** offers **Download RGB** ([YOLO26n](https://huggingface.co/flotek/yolo26n-onnx), about 5 MB) and **Open the Model store**. The first download needs internet. The video and inference stay local.

![Model store with search, variants and download controls](../site/grafito/vision-en.webp)

The Windows installer, portable Windows ZIP and Mac app include ONNX Runtime. After downloading a model, look for it in `models` beside `cometa.exe` on Windows or in `~/.cometa-rs/models` on Mac. `COMETA_MODELS_DIR` overrides this location.

**F2 → Model store** lists 12 models. You can download **21 weights across 11 models**. Each weight is a variant stored in a separate file. BAMBI requires a local thermal model file through **Import ONNX**. [Tour the Model store (GIF)](img/grafito/model-store.gif).

Search by model or variant. A model with one weight has a **Download** button in the list. For models with several weights, choose **View options**, select a variant and then **Download**. Cometa checks the file size and SHA-256. The ONNX conversions of MegaDetector V6 MIT and RF-DETR Medium come from Cometa on GitHub. For the other downloadable models, Cometa checks the latest revision on Hugging Face and tests unfamiliar revisions on this computer before saving them.

For YOLO26, choose a size from N through X and FP16 or FP32 precision (5 to 223 MB). The **This device** estimate uses free memory and processor cores. You can still try a variant if free memory is low. **Use this variant** switches between downloaded sizes. **Check for update** checks the source for a new version.

Use **Verify files** before going offline. It also checks inactive weights. If a file fails the check, open its model and download the affected variant again. For BAMBI, import a matching ONNX file. Verify the library again before using that model.

Choose **Test** to run the example on this computer. **Analyze photo** accepts JPEG and PNG. **Frame** uses the displayed image. Check the execution provider and median time of three runs before choosing **Use live**. Windows tries DirectML with a CPU fallback. macOS uses the CPU. The measured time covers the model test, excluding the camera and display.

| Model | Input | How to interpret it |
|---|---|---|
| YOLO26 (n to x) | Live RGB or photo | People, vehicles and animals grouped into three categories |
| MegaDetector V6 MIT and RF-DETR Medium | Live RGB or photo | Alternatives for people, vehicles and wildlife |
| UWyo Wildlife | Live RGB or photo | North American wildlife categories |
| BAMBI | Thermal image | Animal detections using a locally imported model |
| Fire & Smoke | Live RGB or photo | Possible smoke or flame. Review the image before drawing conclusions. |
| Wildfire Smoke and FireSmockDetect | Live RGB or photo | Possible smoke |
| Thermal Fire | Thermal image | Possible fire in thermal imagery |
| DeepForest | Aerial RGB or photo | Candidate crowns. The still-image test also measures relative greenness (ExG). Light and shadow affect it. |
| French Trees | Close-up | Three candidate labels from 71 species and an “other” class. A wide forest scene may be unrecognisable. |
| ConvNeXt European Birds | Bird photo | 50 categories, with INT8 and FP32 variants |

A test score describes that image. It cannot establish field accuracy or diagnose tree health. **Import ONNX** accepts only files that the built-in catalogue recognises by their hash. Check [model origins and individual terms](../THIRD-PARTY.md) before redistribution.

**Verified** confirms that the file matches the published checksum. An execution provider such as DirectML or CPU shows the engine loaded. Select **YOLO26n · RGB**, enable detection, pick **Monitoring** and play the wildlife chapter to check the running inference rate. This RGB model groups people, animals and vehicles. It does not identify species, fire, smoke or trees. The demonstration is not a wildfire warning system.

## Two independent connections

**F1 → BETAFPV** separates video from control. The [Meteor75 Pro P1](https://betafpv.com/collections/artlynk-protocol/products/meteor75-pro-p1-brushless-whoop-quadcopter) combines a P1 video transmitter with a 2.4 GHz ELRS receiver. The profile remains experimental.

- **Video** goes from the [P1 HD VRX Standard](https://betafpv.com/products/p1-hd-vrx-standard) mini HDMI output to an HDMI capture device and then to a USB port on the PC. Cometa lists DirectShow inputs on Windows and AVFoundation cameras on Mac. Check the actual image, resolution and displayed frame rate. A capture device can deliver a black screen or a “no signal” image at a steady rate. Frame rate is not end-to-end latency.
- **Control** requires a working CRSF interface. The [Micro TX](https://betafpv.com/products/elrs-micro-tx-module) is a transmitter module. Its documented USB maintenance function does not establish by itself that it accepts live CRSF control from a PC, but the 1 W Micro TX supports **Direct USB**: DIP 1–2 ON (flashing position), CRSF RX/TX pins 3/1, backpack disabled with its RX/TX pins cleared in its ExpressLRS WebUI (`http://10.0.0.1/hardware.html`), USB power at low output (25–50 mW) and CRSF at 921 600 baud (its classic CP2102 cannot generate 400 000). On 2026-12-18 this unit was bench-tested with a Meteor75 Pro P1, props off: USB link, radio link, telemetry and arming (ExpressLRS TX 4.1.0 and RX 4.0.0, since 3.x and 4.x do not bind; TELEM RATIO 1:4). Flight is still unverified. After Betaflight confirms arming, center both sticks and press **Start climb** to unlock manual throttle at minimum. Center holds the last throttle percentage. Altitude remains manual. Full down locks minimum throttle until you explicitly unlock it again.

On Mac, choose **Scan** under **F1 → BETAFPV → Device → HDMI capture device**. The picker and Lab show the same number and name. The number can change when devices move. With FFmpeg 9.1, Cometa checks the device identity again before opening or reconnecting. If the device disappears, close external video, search again and choose the input. The app does not open a camera during discovery.

The **Device** page suggests known device names. Windows refreshes the idle device list in the background. Select the input and open it explicitly. **Lab** distinguishes USB discovery from a live link, shows controller axes and reports first-frame time, last-frame age and the 95th percentile of frame intervals. A high interval can reveal stutter. A low value leaves camera, radio and capture delay unmeasured.

These combinations have not been tested end to end on physical hardware. Use the capture view for observation and demonstrations. Do not rely on it for piloting or treat a successful software check as flight clearance.

## Set up the HUD and record

In **F7 → Video**, choose **Minimal**, **Instruments** or **Cinematic**. Drag labels in the preview and hide individual instruments. Each layout is stored separately in `hud.json`. Alerts and the recording indicator have fixed positions. Use **F8** to inspect the result.

With a live HDMI input, **R** or controller **X** writes a pair of silent MP4 files and a timeline under `video-<timestamp>/`. For a compatible native HEVC stream, turn on **Dual recording** before starting. Cometa also requests the original `vuelo-*.hevc` from that driver. With the switch off, the standard HEVC recording and remux remain available.

The video carries a capture status plate with its phase and negotiated format (also with ELRS and the menu closed). Capture v2 rejects 4K and uncompressed 1080p YUYV422, requests NV12 on macOS and MJPEG on Windows, caps recording at 30 fps and keeps the MP4 open across a short signal gap, writing a `gap` row to `timeline.jsonl` without repeating a stale frame. It warns when free space falls below 1.9 GB and closes its thread within 2 s. With a Neo session and a capture device at once, dual-source PiP shows a full main picture and a secondary one up to 426×240 with no horizon or altitude; **V** or a tap on the inset swaps which one is large without retargeting the recording, photo, Vision or HUD source. Pausing Vision hides the inset after 400 ms without changing control input; demo or a single source has no PiP. The harness can write `pipeline-p95.json` and leaves `approved_on_legion` false, so this is not cleared for flight.

- `clean.mp4` re-encodes the RGB frames received by the viewer without Cometa overlays. Any graphics already in the camera signal remain visible.
- `hud.mp4` uses the same frames, with a compact instrument overlay and recent detections. Inference older than 500 ms is omitted.
- `timeline.jsonl` records millisecond timestamps, available telemetry, model IDs, box coordinates and the age of each analysis. Under load both video tracks skip the same frames. Inspect `dropped_pairs` for encoder congestion.

## Review a mission offline

Download the [simulated flight log](examples/oaks.csv?raw=true), then select **F4 → History → Open CSV…**. In **Charts**, click the spike at **03:14**. The aircraft is at 26.8 m with 74% battery. The last telemetry update was 74 ms ago. This sample has no video.

![Charts for oaks.csv with altitude, battery and telemetry age selected at 03:14](../site/grafito/charts-en.webp)

In **Missions → Map** or **Map Studio** (**Shift+M**), spread two fingers to zoom in and pinch to zoom out. On a trackpad, move the pointer over the route first. On a touchscreen, start with both fingers inside the map. [Watch the map zoom (GIF)](img/grafito/map-zoom.gif).

1. **F4 → Map** opens over Spain. **Spain**, **Canary Islands** and **World** frame each area, and **Search city…** works without internet. **Prepare offline maps** downloads **All of Spain** (mainland, Balearic and Canary Islands, Ceuta and Melilla) up to `z12`, or the **Visible area** up to **House** (`z15`), previewing the target outline on the map. **Calculate size** reads the Protomaps index and shows the download size, the space it needs and the free space. **Download** fetches only the tiles of that area. The map then works offline. The data come from OpenStreetMap, and the world overview ships with Cometa.
2. Under **Orthophotos, layers and coordinates**, enter a latitude and longitude or pan the map, choose a layer, pick resolution (**1K (1280)**, **2K (2048)**, **4K (4096)** or **8K stitched (8192)** in a 2×2 tile mosaic), format (**JPEG** or **PNG**) and coverage (**Standard area** or **Visible area** — with a dashed preview frame on the canvas), then select **Download**. Downloads show live byte progress and can be cancelled at any time. Each sheet is saved in `maps/` under **Saved maps** with its size, ground resolution (`m/px`) and age, and can be reopened, exported to **PNG** or **JPEG**, or deleted cleanly.
3. [IGN/CNIG](https://pnoa.ign.es/web/portal/pnoa-imagen/visualizadores-y-servicios-web) provides the PNOA orthophoto at two scales, **Regional** and **Orthophoto**. The topographic layer uses the [IGN raster map service](https://www.ign.es/wms-inspire/mapa-raster?SERVICE=WMS&REQUEST=GetCapabilities). [ICGC land cover](https://www.icgc.cat/es/Geoinformacion-y-mapas/Servicios-en-linea-Geoservicios/WMS-Cubiertas-del-suelo) covers Catalonia. Outside coverage you can still inspect a GPS route on the grid.
4. **History** shows duration, track length, maximum height, minimum battery and sightings when data is available. The GPS markers show the receiver position at observation time. They do not locate the object in the image. Missing fixes break the route. **History**, **Charts** and **Player** use the same selected session and time. Open the original CSV again if you move it. Keep the two MP4 files and their timeline together.
5. **Local mission log** is enabled by default and can be disabled in **History**. Outside the demo it samples a live session about once per second. When the session ends, look in the flight directory for `missions/<id>.json` and `reports/<id>/`. **Export PDF and GeoJSON** rebuilds the English one-page report and `track.geojson` from local data, choosing the sharpest matching cached WMS sheet — or falling back to local offline Protomaps / Natural Earth vector cartography if no sheet covers the track. GeoJSON stores longitude first. With no valid fixes, the report can still show photos and statistics.

### Read a route and its terrain

Press **Shift+M** and choose **Explore → El Encinar · Simulator**. In **Compare**, choose an orthophoto and relief. Drag the divider or focus it and use the arrow keys. Press **Enter** to center it. The example uses local imagery and elevation data. Its profile is for practice only. Exported heights require a separate elevation source and a known origin.

![Map Studio with a route over aerial imagery and a separate terrain profile](../site/grafito/map-plan-en.webp)

In **Shift+M → Plan**, use **Plans** to reopen a saved route and **Center** to frame it. **New** starts a separate plan. **Save copy** preserves the original. The height control applies to new points. A terrain profile and its warnings use the same samples along each leg, up to 25 m apart. The elevation grid can be coarser. Missing coverage creates a gap. The first point can serve as an estimate for the preview. Without a known origin elevation GPX and KML omit absolute height. Keep the original plan for its relative heights.

**Forest** estimates the proportion of green pixels using the excess green index (ExG). The result includes its image source and pixel size. Grass, crops and shadows can affect the estimate. Tree crown detections from DeepForest are separate candidates for review.

Review the map, timestamps and photographs before sharing. Reports can reveal precise locations.

## Pilot position, minimap and last position

In **Settings › Safety › Pilot position**, Cometa looks for a USB GNSS receiver that sends NMEA. In automatic mode it only opens u-blox, Septentrio and NovAtel receivers. **Find receiver** listens on the other serial ports, except the one set for the flight controller, and saves the one that answers. If a saved port opens but sends no NMEA, Cometa stops using it, because Windows may have given that number to another device. If the receiver reports its estimated error, Cometa shows it. Otherwise it estimates the error from the fix type: a few centimetres with an RTK fixed solution, 1 to 3 m with a standard GPS. Without a receiver you can turn on **Use Windows location**, which gives tens of metres over Wi-Fi. Cometa does not send the position anywhere, but Windows may query Microsoft's location service to work it out.

In **F8**, the minimap shows the drone, your position and the take-off point (H), with the distance and bearing from you to the drone. It uses the downloaded maps, or the world overview included with Cometa. Place or hide it under **F7 → Video** like any other instrument. It is never recorded in `hud.mp4`. **F4 → Map → Go to drone** frames the same markers.

While a real drone with GPS is connected, Cometa saves its position every second to `ultima-posicion.json` and appends a line to `posiciones-YYYY-MM-DD.csv`, both in the flight directory. If the link drops, the minimap marks the last known position. The warning strip shows how long ago that was, the distance and direction from you or from the take-off point, and the coordinates. **Copy coordinates**, on the same settings page, copies them even after Cometa restarts. The demo writes none of these files.

---

## Guía de campo

Guía de Cometa 1.13.4 para [Windows x64](instalar.md) y [Mac con Apple Silicon](macos.md#instalación-en-mac). En algunos teclados de Mac hay que mantener pulsada **Fn** al usar las teclas de función.

Abre **F1** para revisar el equipo, **F2** para probar los modelos y **F4** para ver las misiones. En **F7 → Vídeo** puedes configurar los instrumentos y la grabación. **F8** alterna entre el visor y la cabina.

### Presentación sin dron

1. Pulsa **Volar en simulador** o **F9** desde inicio. La app impide entrar con una conexión, una capturadora o una conexión automática pendiente.
2. La demo arranca en vuelo estacionario: mueves los sticks para volar y **B** aterriza. **Ver ejemplos de visión** abre los capítulos **Bosque** (0 s), **Fauna** (10 s) e **Incendio** (20 s) — las llamas aparecen en el segundo 24 — y oculta los instrumentos de vuelo sobre esos clips. La telemetría es simulada. Con **F8** se alterna entre el visor y la cabina; en el visor la demo muestra **ATERRIZAR** y **Salir de la demo**.
3. Abre **M**. Cometa sigue el idioma del sistema. Puedes cambiarlo al pie de la columna izquierda o en **F7 → Sistema → Idioma** y volver al modo automático con **Sistema**. Ofrece español, inglés, francés, alemán, ruso, catalán y chino simplificado. Los mensajes técnicos del registro pueden seguir en español. En **F7 → Vídeo** puedes desactivar la guía y abrir un vídeo propio.
4. **Esc** cierra primero el diálogo abierto; sin diálogo, abre **Pausa**: **Continuar** · **Reiniciar** · **En tierra** · **Ejemplos en simulador** · **Salir de la demo**. **F9** también sale de la demo. La demo ensaya con tu geocerca real y tu configuración de mandos; lo que cambies en Ajustes durante la demo no se guarda (solo el idioma). Los avistamientos de la demo nunca se añaden al registro.

![Visor del simulador con minimapa, instrumentos y botones de pausa y salida](img/grafito/visor.webp)

**F10** ensaya Sígueme, Vigilar o Buscar en el simulador; también incluye un recuento de vehículos con datos fijos. **Mayús+E** abre el ensayo de emisión. Ambos funcionan en local y permiten practicar sin enviar órdenes al dron ni publicar vídeo. [Cómo ensayar los dos recorridos](grafito-salida.md).

### Medir el simulador en Cometa 1.13.4

En **F9 → F7 → Meteor75 · ELRS manual** empiezas en tierra. Centra las palancas, pulsa **Iniciar subida** y sube el gas poco a poco. Al soltar conservas el porcentaje. Abajo del todo bloquea el mínimo hasta aterrizar y volver a iniciar. El viento empieza desactivado. Compara con Angle asistido para distinguir la ayuda vertical. El modelo físico es aproximado. No uses su gas de equilibrio ni sus ángulos para calibrar el aparato.

La práctica usa la GPU por defecto y pasa a CPU si el motor gráfico falla. Para medir los intervalos entre fotogramas de la interfaz sin capturar la pantalla, asigna `COMETA_BENCH_FLIGHTS=30` y ejecuta Cometa con `--demo` durante al menos 30 segundos. Abre `pipeline-p95.json` en la carpeta de ajustes. La cámara 3D se mide por separado.

Cierra Cometa. En Windows, abre PowerShell en la carpeta de la aplicación y ejecuta `.\cometa.exe --demo-bench 30`. En Mac, abre Terminal y ejecuta `/Applications/Cometa.app/Contents/MacOS/Cometa --demo-bench 30`. Si la instalaste solo para tu usuario, empieza la ruta por `~/Applications/`. La aplicación sigue un recorrido de 30 segundos y se cierra al terminar. Para probar la cámara por CPU, usa la variable de entorno `COMETA_RENDERER=cpu`.

El archivo `demo-bench.json` de la carpeta de ajustes indica la duración del recorrido (`simulated_s`), el tiempo entre la primera y la última imagen sin contar pausas (`active_wall_s`) y las imágenes por segundo que recibe la interfaz (`observed_fps`). `p95_ms` es el percentil 95 del tiempo entre imágenes en los dos modos, así que se pueden comparar. `sample_kind` dice cuál ha funcionado: `page_frame_interval` si la cámara la dibuja la GPU en la página y `cpu_frame_interval` si la dibuja la CPU. Si la ventana se bloquea, la ruta avanza como máximo 250 ms y el exceso se registra en `dropped_time_s`.

### Comprobación de visión

Cometa se instala sin modelos. **F2 → Tienda de modelos** reúne 12 fichas. De ellas, 11 ofrecen **21 pesos descargables**. Cada peso es una variante que se guarda en un archivo independiente. Para BAMBI, selecciona **Importar ONNX** y elige el archivo térmico correspondiente. [Recorrer la tienda de modelos (GIF)](img/grafito/model-store.gif).

Busca por modelo o variante. Si un modelo tiene un solo peso, pulsa **Descargar** en la lista. Si hay varios, pulsa **Ver opciones**, elige una variante y selecciona **Descargar**. Cometa comprueba el tamaño y el SHA-256. Las conversiones a ONNX de MegaDetector V6 MIT y RF-DETR Medium las publica Cometa en GitHub. Para los demás modelos descargables, Cometa consulta la última revisión en Hugging Face y prueba las revisiones desconocidas en tu equipo antes de guardarlas.

Para YOLO26 elige un tamaño de N a X y precisión FP16 o FP32 (de 5 a 223 MB). **Este equipo** calcula la recomendación a partir de la memoria libre y los núcleos del procesador. Puedes probar una variante aunque quede poca memoria. **Usar este peso** cambia entre las variantes descargadas y **Buscar actualización** comprueba si hay una nueva revisión.

Antes de salir sin conexión, pulsa **Verificar archivos**. La comprobación incluye los pesos inactivos. Si una descarga está dañada, abre el modelo y vuelve a descargar la variante afectada. Para BAMBI, importa el ONNX correspondiente. Repite la verificación antes de usarlo.

Pulsa **Probar** para analizar la imagen de ejemplo, **Analizar foto** para abrir un JPG o PNG y **Fotograma** para comprobar la imagen actual. El resultado incluye el motor y la mediana de tres mediciones en tu equipo.

- Sin modelos, **F2 → En directo** ofrece **Descargar RGB** (YOLO26n, unos 5 MB) y **Abrir la Tienda de modelos**. **Importar ONNX** reconoce los archivos del catálogo por su hash. **Verificar** vuelve a comprobar la carpeta.
- **Verificado** confirma que el archivo coincide con la referencia. **DmlExecutionProvider** o **CPUExecutionProvider** indican que el motor se ha cargado. La frecuencia de inferencia aparece al activar la detección con vídeo.
- Elige **Vigilancia** y **YOLO26n · RGB**. Activa la detección en el capítulo **Fauna**. Al hacerlo desaparecen todas las anotaciones **GUÍA**. Si no hay detecciones, la app deja la imagen sin cajas. El modelo agrupa personas, vehículos y animales. Las guías de fuego, humo y copas son ejemplos sincronizados con el vídeo.
- El instalador y el ZIP portátil de Windows y la aplicación de Mac incluyen ONNX Runtime. Los pesos se guardan en `models` junto a `cometa.exe` en Windows y en `~/.cometa-rs/models` en Mac. La variable `COMETA_MODELS_DIR` permite elegir otra carpeta. Consulta [Visión](vision.md) para verificar las bibliotecas y los pesos.

![Tienda de modelos con buscador, variantes y opciones de descarga](img/grafito/vision.webp)

**Usar en directo** selecciona el detector y su modo. Elige el modelo según el tipo de imagen.

| Modelo | Entrada | Qué indica |
|---|---|---|
| YOLO26, MegaDetector V6 MIT y RF-DETR Medium | Vídeo RGB o foto | Personas, vehículos y animales |
| UWyo Wildlife | Vídeo RGB o foto | Categorías de fauna de Norteamérica |
| BAMBI | Imagen térmica | Animales, con un modelo que se importa en local |
| Fire & Smoke | Vídeo RGB o foto | Posible humo o llama |
| Wildfire Smoke y FireSmockDetect | Vídeo RGB o foto | Posible humo |
| Thermal Fire | Imagen térmica | Posible fuego |
| DeepForest | Imagen aérea | Copas de árboles. En fotos, el índice de verdor relativo (ExG) depende de la iluminación. |
| French Trees | Primer plano | Tres propuestas entre 71 especies y la categoría «otra» |
| ConvNeXt European Birds | Foto de un ave | 50 categorías, con variantes INT8 y FP32 |

Las propuestas requieren revisión. Una vista aérea amplia no basta para diagnosticar daños ni identificar una especie. Las detecciones de humo y fuego son experimentales.

La confianza pertenece a cada caja. Varias cajas pueden corresponder al mismo animal. El vídeo de prueba no sirve para estimar la precisión ni para contar ejemplares.

### Vídeo y mando por separado

En **F1 → BETAFPV → Equipo** revisa las sugerencias de dispositivos. En Windows la búsqueda se repite en segundo plano mientras no hay conexión. Elige la entrada que quieres abrir. **Laboratorio** muestra por separado la telemetría, el estado del enlace de radio, los ejes del mando y los tiempos de vídeo. El intervalo P95 ayuda a detectar tirones. El tiempo hasta la primera imagen mide la apertura del visor.

**Vídeo**. Conecta la salida mini HDMI del P1 HD VRX Standard a la entrada HDMI de la capturadora y esta a un puerto USB del ordenador. En **F1 → BETAFPV → Equipo → Capturadora HDMI**, pulsa **Buscar** y selecciona la fuente. En Windows, si la lista está vacía, puedes introducir el nombre del dispositivo. Pulsa **Abrir vídeo externo**. El perfil admite capturadoras UVC mediante DirectShow en Windows y cámaras AVFoundation en Mac. La [Cam Link 4K](https://help.elgato.com/hc/en-us/articles/360027963272-Cam-Link-4K-Technical-Specifications) documenta 1080p60 y USB 3. No se ha medido el retardo con el P1.

En el Mac, la búsqueda enumera las fuentes sin abrir la cámara. El selector y Laboratorio muestran el mismo número y nombre. El número puede cambiar al conectar dispositivos. Con FFmpeg 9.1, Cometa comprueba la identidad de la cámara antes de abrirla o reconectarla. Si desaparece, cierra el vídeo externo, pulsa **Buscar** y vuelve a elegir la entrada.

Comprueba que hay imagen en movimiento. Los fotogramas de una pantalla negra o de un aviso de la capturadora también se contabilizan. La cifra de fps mide la imagen mostrada. La latencia requiere una prueba independiente. El visor admite HUD, fotos, Visión y grabación doble.

**Radio**. Ver vídeo no confirma que haya mando. Un puerto serie no demuestra nada por sí solo, pero el Micro TX 1 W sí puede recibir CRSF por USB en modo **Direct USB**: DIP 1–2 ON (posición de flasheo), pines CRSF 3/1 y backpack desactivado con sus pines vacíos en su WebUI de ExpressLRS, alimentación por USB a 25–50 mW y 921 600 baudios (su CP2102 no genera 400 000). El 2026-12-18 esta unidad se probó en banco con un Meteor75 Pro P1, sin hélices: enlace USB, enlace de radio, telemetría y armado (ExpressLRS TX 4.1.0 y RX 4.0.0, porque 3.x y 4.x no enlazan; TELEM RATIO 1:4). El vuelo sigue sin validar. Después de confirmar el armado, centra las palancas y pulsa **Iniciar subida** para habilitar el ajuste manual desde el mínimo. Centrar conserva el porcentaje de gas. La altura es manual. Abajo del todo bloquea el mínimo hasta volver a habilitar el ajuste. Cometa inicia la sesión en **SEGURO**, separa los datos de radio de la telemetría de la controladora y exige confirmación para cambiar de estado. Sin telemetría válida (`feature TELEMETRY` en el Meteor75) y un mando comprobado no habilita el control inicial. El perfil carece de despegue, aterrizaje automático y retorno a casa.

**Pendiente de vuelo**. La interfaz CRSF, el enlace con el receptor, la telemetría y el armado se comprobaron en banco el 2026-12-18. Quedan por validar la respuesta del nuevo control de gas, la pérdida de enlace (failsafe) y el retardo del conjunto de vídeo. Haz las comprobaciones en tierra y [sin hélices](https://betaflight.com/docs/wiki/app/motors-tab). No uses el visor de captura como referencia de pilotaje. Las pruebas por software no certifican el vuelo.

### HUD y grabación doble

En **F7 → Vídeo**, elige **Minimalista**, **Instrumental** o **Cinemático**. Arrastra los indicadores y desmarca los que quieras ocultar. Cada diseño se guarda por separado en `hud.json`. Las alertas y REC quedan fijos. Pulsa **F8** para comprobar el resultado.

Con una capturadora activa, **R** o **X** del mando inicia o detiene la grabación doble. Para un enlace con flujo HEVC nativo, activa **Grabación doble** antes de empezar. En ese caso también se solicita al controlador la grabación del original `vuelo-*.hevc`. En la demo REC es simulado.

El vídeo muestra una placa con la fase de captura y el formato negociado (también con ELRS y el menú cerrado). La captura v2 rechaza 4K y YUYV422 1080p sin comprimir, pide NV12 en macOS y MJPEG en Windows, limita la grabación a 30 fps y mantiene abierto el MP4 durante un hueco breve, con una fila `gap` en `timeline.jsonl` sin repetir el fotograma anterior. Avisa si quedan menos de 1,9 GB libres y cierra el hilo en 2 s como máximo. Con sesión Neo y capturadora a la vez, el PiP de doble fuente muestra una imagen principal completa y una secundaria de hasta 426×240 sin horizonte ni altitud; **V** o un toque en el recuadro intercambian cuál se ve grande sin cambiar la fuente de la grabación, foto, Visión ni HUD. Al pausar Visión el recuadro se oculta tras 400 ms sin alterar el mando; en demo o con una sola fuente no hay PiP. El arnés puede escribir `pipeline-p95.json` y deja `approved_on_legion` en falso, así que no está autorizado para vuelo.

En la carpeta de vuelos, `video-<fecha y hora>/` contiene dos MP4 sin audio y `timeline.jsonl`. El vídeo `clean.mp4` se recodifica a partir de los fotogramas RGB del visor. Conserva cualquier gráfico que ya venga incrustado en la señal. El vídeo `hud.mp4` añade instrumentos y detecciones de hasta 500 ms de antigüedad. La pista de datos incluye tiempos en milisegundos, telemetría disponible, modelos, cajas y antigüedad de los resultados. Si el codificador se satura se omite el mismo fotograma en ambos vídeos.

### Misiones y mapas sin conexión

Descarga el [registro de vuelo simulado](examples/oaks.csv?raw=true) y elige **F4 → Historial → Abrir CSV…**. En **Gráficas**, pulsa en el pico de **03:14**. El dron está a 26,8 m con un 74 % de batería. Han pasado 74 ms desde la última lectura de telemetría. Este ejemplo no incluye vídeo.

![Gráficas de oaks.csv con la altitud, la batería y la antigüedad de la telemetría en 03:14](img/grafito/charts.webp)

En **Misiones → Mapa** o en el **Estudio de mapas** (**Mayús+M**), separa los dedos para acercarte y júntalos para alejarte. En el trackpad, coloca primero el puntero sobre la ruta. En la pantalla táctil, inicia el gesto con ambos dedos dentro del mapa. [Ver el zoom del mapa (GIF)](img/grafito/map-zoom.gif).

1. **F4 → Mapa** abre el mapa sobre España. **España**, **Canarias** y **Mundo** encuadran cada zona y **Buscar ciudad…** funciona sin internet. **Preparar mapas sin conexión** descarga **España completa** (península, Baleares, Canarias, Ceuta y Melilla) hasta `z12`, o la **Zona visible** hasta **Casa** (`z15`), mostrando el encuadre previsto sobre el mapa. **Calcular tamaño** consulta el índice de Protomaps e indica el espacio en disco, el necesario y el libre. **Descargar** baja solo las teselas de esa zona. Después el mapa funciona sin conexión. Los datos son de OpenStreetMap y la vista general del mundo va incluida en Cometa.
2. En **Ortofotos, capas y coordenadas** escribe la latitud y la longitud o centra el mapa, elige capa, resolución (**1K (1280)**, **2K (2048)**, **4K (4096)** o **8K cosido (8192)** en mosaico 2×2), formato (**JPEG** o **PNG**) y cobertura (**Área estándar** o **Zona visible**, con vista previa punteada sobre el lienzo), y pulsa **Descargar**. La descarga muestra progreso en directo y se puede cancelar en cualquier momento. Cada hoja queda en `maps/` bajo **Mapas guardados** con su tamaño, resolución (`m/px`) y antigüedad, para abrirla sin conexión, exportarla como **PNG** o **JPEG**, o eliminarla con confirmación.
3. El [IGN/CNIG](https://pnoa.ign.es/web/portal/pnoa-imagen/visualizadores-y-servicios-web) aporta la ortofoto PNOA a dos escalas, **Regional** y **Ortofoto**, y el mapa topográfico de España. La [capa de cubiertas del suelo del ICGC](https://www.icgc.cat/es/Geoinformacion-y-mapas/Servicios-en-linea-Geoservicios/WMS-Cubiertas-del-suelo) cubre Cataluña. Sin cartografía se puede ver la ruta sobre la cuadrícula.
4. **Historial** reúne fotos, estadísticas y avistamientos. Los puntos GPS corresponden al receptor cuando se hizo la observación. La posición del objeto en el terreno puede estar lejos del receptor. Los tramos sin señal quedan interrumpidos. **Historial**, **Gráficas** y **Reproductor** comparten la sesión y el instante elegido. Si mueves el CSV, vuelve a abrirlo. Conserva los dos MP4 y la pista de tiempos juntos.
5. El **Registro local de misiones** está activo por defecto y se puede desactivar en **Historial**. Guarda una muestra por segundo durante las sesiones reales, también con vídeo externo. Al terminar crea `missions/<id>.json` y `reports/<id>/` en la carpeta de vuelos. **Exportar PDF y GeoJSON** regenera `report.pdf` (eligiendo la hoja WMS de mayor resolución o la cartografía vectorial local de Protomaps / Natural Earth si no hay ortofoto descargada) y `track.geojson`. El informe de una página sale en el idioma de la app (español, inglés, francés, alemán o catalán; en ruso y chino sale en inglés, porque la fuente incluida solo tiene caracteres latinos) y puede incluir hasta tres fotos. El GeoJSON guarda primero la longitud. Revisa las coordenadas, las horas y las imágenes antes de compartir los archivos.

### Leer una ruta y su relieve

Pulsa **Mayús+M** y elige **Explorar → El Encinar · Simulador**. En **Comparar**, selecciona una ortofoto y el relieve. Arrastra la división o enfócala y muévela con las flechas. **Intro** la centra. El perfil del ejemplo utiliza datos locales y solo sirve para practicar. Para exportar alturas necesitas una fuente de elevación independiente y una cota de origen conocida. [Ver el recorrido completo](grafito-mapas.md).

![Plan de misión sobre ortofoto con el perfil del terreno al pie](img/grafito/map-plan.webp)

En **Mayús+M → Planificar**, usa **Planes** para abrir una ruta y **Centrar** para encuadrarla. **Nuevo** crea otro plan. **Guardar copia** conserva el original. La altura elegida se aplica a los puntos nuevos. El perfil y sus avisos se calculan con las mismas muestras de cada tramo, separadas como máximo 25 m. La resolución del terreno puede ser inferior. Sin cobertura queda un hueco. El primer punto puede servir de referencia provisional. Si se desconoce la cota de origen, los archivos GPX y KML omiten la altitud absoluta. Conserva el plan para mantener las alturas relativas.

**Bosque** estima la proporción de píxeles verdes mediante el índice de exceso de verde (ExG). El resultado indica procedencia y tamaño de píxel. La hierba, los cultivos y las sombras pueden afectar a la estimación. Las detecciones de copas de DeepForest se muestran por separado como candidatas pendientes de revisión.

### Posición del piloto, minimapa y última posición

En **Ajustes › Seguridad › Posición del piloto**, Cometa busca un receptor GNSS USB que envíe NMEA. En modo automático solo abre receptores u-blox, Septentrio y NovAtel. **Buscar receptor** escucha los demás puertos serie, salvo el fijado para el controlador de vuelo, y guarda el que responde. Si un puerto guardado se abre pero no envía NMEA, Cometa deja de usarlo, porque Windows puede haber dado ese número a otro dispositivo. Si el receptor envía su error estimado, Cometa lo muestra. Si no, lo calcula por el tipo de solución: unos centímetros con RTK fijo y de 1 a 3 m con un GPS normal. Sin receptor puedes activar **Usar la ubicación de Windows**, que con Wi-Fi da decenas de metros. Cometa no envía la posición a ningún sitio, pero para calcularla Windows puede consultar el servicio de ubicación de Microsoft.

Con **F8**, el minimapa muestra el dron, tu posición y el despegue (H), con la distancia y el rumbo entre tú y el dron. Usa los mapas descargados. Sin ellos se ve la vista general del mundo que incluye Cometa. En **F7 → Vídeo** se coloca y se oculta como cualquier otro instrumento. Nunca se graba en `hud.mp4`. **F4 → Mapa → Ir al dron** encuadra las mismas marcas.

Mientras hay un dron real conectado con GPS, Cometa guarda su posición cada segundo en `ultima-posicion.json` y añade una línea a `posiciones-AAAA-MM-DD.csv`, ambos en la carpeta de vuelos. Si se corta el enlace, el minimapa marca la última posición conocida. La franja de aviso indica cuánto hace, la distancia y la dirección desde ti o desde el despegue y las coordenadas. **Copiar coordenadas**, en la misma página de ajustes, las copia aunque hayas cerrado y abierto Cometa. La demo no escribe estos archivos.

[Créditos del vídeo y licencias](../THIRD-PARTY.md) · [Detalles de los controladores](DRIVERS.md)
