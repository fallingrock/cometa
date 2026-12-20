# Review a recorded flight

**Cometa 1.13.1** · [Español](#revisar-un-vuelo-grabado)

Open **F4 → Missions**. Select a saved flight in **History** or use **History → Open CSV…**, then choose **Player**. Finish live sessions first. Keep each flight’s CSV and video folders together in their own directory.

## Five things to check

1. **Timeline** pauses playback. Tap a timestamp to jump to a boundary or the description to inspect a gap. Video gaps describe intervals between readable clips.
2. **Player, Map and Charts** share elapsed time. Choose the instant in Player or Charts. Map shows a timestamped marker and a **Center** button only when the reading includes a valid position. **Expand video** hides the details column. On small screens, use **Details** to see the timeline and exports.
3. **Diagnostics** distinguishes missing readings from telemetry over one second old. Age measures time since the last update. A recording gap alone cannot establish a radio failure or camera delay.
4. **Export → SRT subtitles** appears during video. Load the SRT alongside the active **Clean** or **HUD** MP4. Captions use the clip’s clock and available readings. Two CSV entries can round to the same SRT millisecond. Only a reading within one microsecond of a frame can fill a missing value at that instant.
5. **Export → Save JSON** records relative times and up to 10,000 events. Optionally include altitude, speed and battery once per second where available. The report cannot reopen a session.

**Privacy.** Cometa saves JSON and SRT locally without uploading them. Both omit coordinates, absolute dates, identifiers, paths and images. Check filenames and contents before sharing. Original files may reveal your location.

For a flight with only telemetry, **Play** follows the GPS route alongside the readings. Click the route to open **Map**. Spread two fingers over the map to inspect a turn, then pinch to see more of the route. The same gesture works in Map Studio. Without positions, the player shows the available traces. Choose **Charts → View table** to inspect the nearest sample. Gaps indicate missing readings.

At the end of a flight that ends on video, Player holds the last picture and still offers SRT for that track. A gap or a later telemetry-only segment has no picture. Times in the player use rounded milliseconds.

![Charts with a shared cursor for altitude, battery and telemetry age in the sample log](../site/grafito/charts-en.webp)

### Go to a precise time

In **Player**, tap **Go to** beside the slider. Enter seconds (`11`), minutes and seconds (`00:11.125`) or hours, minutes and seconds (`1:02:03.004`). Both commas and decimal points work. Press **Enter** or **Go** to jump. **Escape** or **Cancel** keeps the previous position. Opening the clock pauses playback.

Use elapsed time from the start of the session. A clip starting at 15 s shows its own third second when you enter `18`. Selecting a gap description goes to its midpoint. To check a different reading inside the gap, enter the exact time in the clock.

### Save a new JSON or SRT file

**Player → Export** always creates a new file. If the system leaves off the extension, Cometa adds `.json` or `.srt`. An existing file stays intact even if the system adds the extension itself or you confirm **Replace**. If the name is taken, choose **Export** again and enter a different name. PDF and GeoJSON use a separate report folder.

Canceling leaves the destination untouched. If you switch flights with a save dialog open, dismiss it before exporting the new flight. Cometa discards the previous choice, even if you click Save. On exit, Cometa collects a confirmed choice for the current flight and waits for any write already in progress. It does not wait for an open dialog.

**If flight data changed**, wait for the copy or recording to finish, refresh History and reopen the flight. For an external CSV, open the file again. Check the timeline before retrying. Cometa compares the contents of the CSV or journal and the video telemetry files (`timeline.jsonl`) with the data it loaded. JSON covers all attached clips. SRT checks the selected clip. If the check fails, Cometa creates no file.

The selected folder may sync with another device. SRT includes telemetry.

### Recover an interrupted MP4 conversion

Disconnect the drone and capture device. Go to **F7 → Settings → Video → Recover MP4** and choose a closed Cometa `.hevc` file. Cometa writes `name.recovered.mp4` next to it. The original, earlier MP4 and partial files are left untouched. If a recovered copy already exists, choose another source name by making a separate copy of the HEVC first.

Recovery repackages the original stream at 30 fps. It cannot replace missing frames, reconstruct telemetry or repair damaged video. A forced quit may leave a temporary file ending in `.mp4.part`. Retry from the original HEVC.

### Copies on different drives

If you import a copy of a CSV from another folder, History keeps both entries. The folder name beside each copy tells you which one has the original photos and recordings. If the names match, an extra number distinguishes the folders. Two identical CSVs in the same folder still share one entry.

Each folder’s copy gets its own PDF and GeoJSON report. Existing reports stay in place. Moving the CSV to another folder and exporting again creates a new report. To keep the video available, keep its `video-*` folders alongside the CSV.

After copying or removing media, use **Refresh** in History. Cometa checks the selected flight again and keeps the same playback instant when possible. A recording that could belong to two flights stays separate. Generate a new report to see the links for the refreshed selection.

### Older recordings and missing measurements

A video that starts before the first journal entry can still belong to that journal. Cometa checks the identifiers throughout the recording before linking it. If two different journal IDs occur, find the recording separately in History. An invalid sensor value does not erase the journal ID on that line. If Cometa cannot check the IDs, it keeps the recording separate. Older videos without a timeline or IDs still need a unique time match.

If files in a standalone recording change after you open History, Cometa may ask you to refresh the list. Choose **Refresh** and select the recording again. This prevents a different recording on a replacement card from inheriting the old timestamp.

A linked clip can start just before its CSV. The clock then starts at the first playable frame, leaving the early interval without journal readings. For example, if the first reading is at 0.200 s, Charts shows that value at 0.200 s and leaves the preceding gap empty. A standalone MP4 keeps its last reading on the map and charts only when the final video timestamp confirms it. If that check is unavailable, the cursor shows a gap.

For standalone recordings, Map and Charts leave a break where Cometa can confirm that a frame is missing its reading. Two frames far apart can be normal for variable-rate video. Some incomplete video indexes cannot confirm every missing reading.

Cometa excludes measurements over one second old from the route, chart values and peaks. You can still inspect their age. Photos and sightings need a matching clock. If two different sessions could own the same photo, the file stays in its original folder and is omitted from both. This can happen when a CSV and a journal cover the same flight without a common ID.

For new Neo recordings, a recent video packet cannot refresh an older sensor reading. Cometa checks both the last packet and the latest aircraft data. New CSV logs append `osd_age_ms` and `alt_ref` after the existing columns. Older logs retain their original format and read altitude with an unknown datum. A picture delivered more than one second late keeps its timestamp without borrowing current readings. With an external capture card, only linked CRSF telemetry can supply a position. Its GPS, attitude and battery expire separately.

Cometa timestamps HDMI packets when the computer receives them. This excludes delays inside the camera or capture card. The journal and both MP4s share one clock, so adjusting the computer’s date during recording does not shift the tracks. If the viewer falls behind, Cometa omits readings that arrived more than 33 ms after the image. This allowance covers one polling cycle at 30 Hz. A missing reading does not remove the frame from its flight.

An automatic sighting keeps the time, location and altitude of the selected picture, even when a better image replaces it. PDF and GeoJSON links are available for the selected saved flight after export. They can contain precise locations.

**If saving fails**, close any viewer holding the PDF or photos open and retry. Cometa prepares the report and track together. It does the same for each photo, thumbnail and sighting record. If the app closes during a replacement, reopen **Missions → History**. Cometa checks the pending files in the configured flight directory, keeps a complete replacement, finishes a first save or restores the previous set. It leaves conflicting edits in place. Keep the whole folder, including hidden files, if recovery cannot finish. Opening an external CSV leaves the files beside it untouched.

## Why can a recording skip frames with zero MP4 drops?

In **Timeline**, **No MP4 drops reported** means the MP4 recorder reported no skipped pairs of Clean and HUD frames. Packet loss or an interrupted decode can still leave gaps. The original HEVC stream is recorded separately when enabled.

Dual recording of network video can retain up to seven recent images skipped by the viewer. The buffer budgets 24 MiB including the latest frame. If that frame alone exceeds the budget, only it remains. The display counter can increase even when both MP4s are complete. Images recovered between display updates or at stop retain their timestamps. The HUD shows source and time only. Their `timeline.jsonl` rows have `recovered_without_snapshot` set to true and contain no inferred readings or detections. The encoder queue can hold eight small images or four images larger than 3 MiB. If either queue fills, the recording can still lose pairs.

**During a network video session**, open **F7 → Settings → Video → Video and recording**. **HEVC drops this session** appears once video packets arrive. The demo and external capture inputs have no HEVC counters. Before disconnecting, use **F3 → Log → COPY** or **SAVE** to keep the `hevc_session` line.

| On screen | Diagnostic field | What it counts |
|---|---|---|
| Original recording | `original_rec_drops` | HEVC chunks dropped when the original file's write queue filled up. |
| Video queue | `queue_drops` | Chunks discarded when the decoder queue filled up. |
| Waiting for a keyframe | `skipped_until_irap` | Pictures skipped while the decoder waited for a new reference. |
| Replaced before display | `replaced_before_ui` | Decoded images replaced by newer ones before the viewer read them. |

These are session totals. A chunk can contain several pictures, so keep the counts separate. The same line includes `corrupt` for damaged pictures and `frames_gpu` for images transferred from the GPU and converted to RGB.

**After recording**, the JSON field `review.dropped_pairs` sums the minimum known MP4 drops across clips with counters. `null` means no clip provided a count. Each `recorder_drop` event marks the saved frame that reported an increase. Drops after the last saved row are unknown.

## Try it without hardware

Download [oaks.csv](examples/oaks.csv?raw=true) and open it in **F4 → History → Open CSV…**. This simulated session has telemetry only. Select **03:14** in Charts. Expect **26.8 m**, **74%** battery and **74 ms** telemetry age. Tap Map → Center. Return to Charts at the same time.

Run the [video example generator](../scripts/replay-fixture.py) from the repository root. It needs Python 3, FFmpeg with `libx264` and a new folder. On Windows use `py -3` for `python3`. On Mac the generator needs a separate FFmpeg build with `libx264`. The bundled copy in `Cometa.app` can play the examples but lacks that encoder.

```sh
python3 scripts/replay-fixture.py review-demo
```

Open `review-demo/test flight.csv`. The 25-second example has no GPS.

| Action | Expected result |
|---|---|
| At 5 s, switch from Clean to HUD. | Red top stripe. HUD adds a white bottom stripe. |
| In Timeline, tap the video gap description. | The cursor moves to 12.5 s. Telemetry continues without video. |
| Save the default JSON there. | One `no_video` event from 10 to 15 s. No `readings` field. |
| Move to 18 s and export SRT. | Blue stripe. Session second 18 corresponds to second 3 of MP4 02. |
| Export again to the same SRT file, then try a new name. | The original stays intact. The new name creates a second file. |

### Run the automated check

After `cargo test --workspace --locked`, run `python3 -X utf8 -B scripts/verify_flight_review.py`.
This needs FFmpeg with libx264 and libx265, plus FFprobe. It generates a temporary flight,
checks both video tracks, the gap, the private reports and subtitles, and compares decoded
frames before and after HEVC recovery. It also checks backward seeks in HEVC and fragmented H.264
against uninterrupted playback and FFprobe timestamps. It removes the temporary files on exit.
Use `--seconds 300` for ten playback cycles long enough to cross the gap at normal speed.

---

# Revisar un vuelo grabado

**Cometa 1.13.1**

Abre **F4 → Misiones**. Elige un vuelo guardado en **Historial** o usa **Historial → Abrir CSV…**. Entra en **Reproductor**. Si estás grabando, termina la sesión primero. Agrupa el CSV y los vídeos de cada vuelo en una carpeta propia.

## Cinco comprobaciones

1. **Cronología** pausa la reproducción. Pulsa una hora para ir al límite de un intervalo o la descripción para inspeccionar el corte. Los huecos de vídeo indican tramos entre clips legibles.
2. **Reproductor, Mapa y Gráficas** comparten el tiempo transcurrido. Elige el instante en Reproductor o Gráficas. El mapa muestra una marca con la hora y el botón **Centrar** solo cuando hay una posición válida. **Ampliar vídeo** oculta la columna derecha. En pantallas pequeñas, abre **Detalles** para ver la cronología y exportar.
3. **Diagnóstico** distingue la falta de lecturas de la telemetría con más de un segundo de antigüedad. La edad mide el tiempo desde la última actualización. Un corte de grabación por sí solo no demuestra un fallo de radio ni mide el retardo de la cámara.
4. **Exportar → Subtítulos SRT** aparece cuando hay vídeo. Abre el SRT junto al MP4 de la pista activa, **Limpia** o **HUD**. Usa el reloj del clip y las lecturas disponibles. Dos registros del CSV pueden redondearse al mismo milisegundo en el SRT. Para completar un valor de ese fotograma, la diferencia con la lectura debe ser como máximo de un microsegundo.
5. **Exportar → Guardar JSON** registra tiempos relativos y hasta 10 000 incidencias. Puedes incluir altitud, velocidad y batería una vez por segundo si hay datos. El informe no permite reabrir la sesión.

**Privacidad.** Cometa guarda el JSON y el SRT en el equipo sin enviarlos. Ambos omiten coordenadas, fechas absolutas, identificadores, rutas e imágenes. Revisa nombres y contenidos antes de compartirlos. Los originales pueden revelar tu ubicación.

Si el vuelo solo tiene telemetría, pulsa **Reproducir** para seguir la ruta GPS junto a las lecturas. Toca el recorrido para abrir **Mapa**. Separa dos dedos para examinar una curva y júntalos para volver a ver más recorrido. El gesto también funciona en el Estudio de mapas. Sin posiciones, el reproductor muestra las curvas disponibles. Elige **Gráficas → Ver tabla** para inspeccionar la muestra más cercana. Los cortes de la línea indican que faltan muestras.

Si la sesión termina con vídeo, el reproductor conserva la última imagen y sigue ofreciendo subtítulos para esa pista. Un hueco o un tramo final con solo telemetría se muestra sin imagen. Los tiempos se redondean al milisegundo.

![Gráficas con un cursor común para altitud, batería y antigüedad de la telemetría del ejemplo](img/grafito/charts.webp)

### Ir a un instante exacto

En **Reproductor**, pulsa **Ir a** junto a la barra. Escribe segundos (`11`), minutos y segundos (`00:11,125`) u horas, minutos y segundos (`1:02:03,004`). Se admite coma o punto decimal. Confirma con **Intro** o **Ir**. **Escape** o **Cancelar** conserva la posición anterior. Al abrir el reloj se pausa la reproducción.

Usa el tiempo transcurrido desde el inicio de la sesión. Si el segundo vídeo empieza a los 15 s y escribes `18`, su contador marcará 3 s. Al pulsar la descripción de un corte vas al centro del intervalo. Para comprobar otra lectura dentro del corte, introduce el instante exacto en el reloj.

### Guardar un JSON o SRT nuevo

**Reproductor → Exportar** siempre crea un archivo nuevo. Si el sistema devuelve un nombre sin extensión, Cometa añade `.json` o `.srt`. Los archivos existentes se conservan aunque el sistema añada la extensión o confirmes **Reemplazar**. Si el nombre ya existe, vuelve a pulsar **Exportar** y elige otro nombre. El PDF y el GeoJSON se guardan en una carpeta de informes separada.

Cancelar deja el destino intacto. Si cambias de vuelo con el diálogo de guardado abierto, ciérralo antes de exportar el nuevo vuelo. Cometa descarta la elección anterior aunque pulses Guardar. Al salir, Cometa recoge la elección ya confirmada del vuelo actual y espera a que terminen las escrituras iniciadas. Si el diálogo sigue abierto, se cierra sin guardar.

**Si han cambiado los datos del vuelo**, espera a que termine la copia o grabación, actualiza el historial y vuelve a abrir el vuelo. Si usas un CSV externo, ábrelo de nuevo. Revisa la cronología antes de repetir la exportación. Cometa compara el contenido del CSV o diario y de la telemetría de los vídeos (`timeline.jsonl`) con los datos que cargó. Para el JSON revisa todos los clips asociados. Para el SRT revisa el clip seleccionado. Si falla la comprobación, no crea el archivo.

La carpeta que elijas podría sincronizarse con otro dispositivo. El SRT incluye telemetría.

### Recuperar una conversión interrumpida

Desconecta el dron y la capturadora. En **F7 → Ajustes → Vídeo → Recuperar MP4**, elige una grabación `.hevc` de Cometa que ya esté cerrada. Se guarda `nombre.recovered.mp4` junto al original. Se conservan el HEVC, el MP4 anterior y los archivos parciales. Si ya hay una copia recuperada y quieres generar otra, duplica primero el HEVC con otro nombre.

La recuperación guarda el flujo original en un MP4 a 30 fps. No repone fotogramas perdidos, reconstruye la telemetría ni repara imágenes dañadas. Un cierre forzado puede dejar un archivo temporal terminado en `.mp4.part`. Reintenta la conversión desde el HEVC original.

### Copias en distintas unidades

Al abrir una copia de un CSV desde otra carpeta, Historial conserva las dos entradas. El nombre de la carpeta junto a cada copia permite identificar la que contiene las fotos y grabaciones originales. Si ambas carpetas se llaman igual, se distinguen con un número. Dos CSV idénticos en la misma carpeta siguen compartiendo una entrada.

Cada carpeta tiene su propio informe PDF y GeoJSON. Los informes anteriores se conservan. Si mueves el CSV y vuelves a exportar, se crea un informe nuevo. Para mantener el vídeo disponible, conserva las carpetas `video-*` junto al CSV.

Después de copiar o retirar archivos, pulsa **Actualizar** en Historial. Cometa vuelve a comprobar el vuelo seleccionado y conserva el instante de reproducción si sigue disponible. Si una grabación puede pertenecer a dos vuelos, queda por separado. Genera un informe para ver los enlaces de la selección actualizada.

### Grabaciones antiguas y lecturas ausentes

Un vídeo que empieza antes del diario puede pertenecer a ese vuelo. Cometa comprueba los identificadores a lo largo de la grabación. Si aparecen dos distintos, el vídeo queda por separado en Historial. Un valor de sensor no válido conserva el identificador de esa línea. Si Cometa no puede comprobar los identificadores, mantiene el vídeo por separado. Los vídeos antiguos sin pista de datos o sin identificadores requieren una coincidencia horaria única.

Si cambian los archivos de una grabación independiente mientras consultas el Historial, Cometa puede pedirte que actualices la lista. Pulsa **Actualizar** y vuelve a elegir la grabación. Así, al cambiar de tarjeta, el vídeo nuevo no hereda la fecha del anterior.

Si el vídeo empieza justo antes que su CSV, el reloj comienza en el primer fotograma reproducible. Si el CSV comienza a los 0,200 s, Gráficas muestra la primera lectura en ese instante y deja vacío el intervalo anterior. En un MP4 independiente, el mapa y las gráficas conservan la última lectura si su hora coincide con la del último fotograma. Si no se puede comprobar, se muestra un hueco.

En una grabación independiente, Mapa y Gráficas dejan un corte cuando Cometa puede confirmar que falta la lectura de un fotograma. Con vídeo de frecuencia variable, dos imágenes pueden estar muy separadas. Un índice incompleto puede impedir que se detecten todos los huecos.

Las muestras de más de un segundo de antigüedad quedan fuera de la ruta, los valores y los extremos de las gráficas. Se puede consultar su antigüedad. Cuando dos sesiones coinciden en la hora de una foto o un avistamiento, el archivo se conserva en su carpeta y se omite en ambas. Puede ocurrir con un CSV y un diario del mismo vuelo sin un identificador común.

En las nuevas grabaciones del Neo, Cometa comprueba tanto la edad del último paquete como la de los datos del dron. Los nuevos CSV añaden `osd_age_ms` y `alt_ref` al final. Los antiguos conservan su formato y leen la altitud con referencia desconocida. Una imagen que llega con más de un segundo de retraso conserva su hora y queda sin lecturas actuales. Con capturadora externa, solo la telemetría CRSF puede aportar una posición. El GPS, la actitud y la batería caducan por separado.

Cometa registra la hora de recepción de cada paquete HDMI en el equipo. El retraso interno de la cámara o la capturadora queda fuera de esa medición. El diario y ambos MP4 comparten un reloj. Si cambia la hora del sistema durante la grabación, las pistas mantienen su sincronización. Cuando el visor se retrasa, se omiten las lecturas que llegaron más de 33 ms después de la imagen. Ese margen corresponde a un ciclo a 30 Hz. Si falta una lectura, el fotograma sigue vinculado a su vuelo.

Un avistamiento automático conserva la hora, la posición y la altura de la imagen elegida, incluso cuando otra mejor la sustituye. Los enlaces a PDF y GeoJSON aparecen tras exportar el vuelo guardado seleccionado. Ambos archivos pueden incluir ubicaciones precisas.

**Si falla el guardado**, cierra el visor que tenga abierto el PDF o las fotos y vuelve a intentarlo. Cometa prepara juntos el informe y el recorrido. Hace lo mismo con cada foto, su miniatura y su ficha. Si la aplicación se cierra durante una sustitución, vuelve a **Misiones → Historial**. Cometa verifica los archivos pendientes de la carpeta de vuelos configurada. Conserva una sustitución completa, termina un primer guardado o restaura el grupo anterior. Si detecta cambios que impiden la recuperación, conserva la carpeta completa, incluidos los archivos ocultos. Al abrir un CSV externo, los archivos que lo acompañan quedan intactos.

## ¿Por qué puede haber saltos si el grabador MP4 marca cero descartes?

En **Cronología**, **Sin descartes MP4 notificados** indica que el grabador MP4 no notificó pérdidas de pares de fotogramas de las pistas Limpia y HUD. La pérdida de paquetes o un corte de decodificación sí pueden dejar huecos. Cuando está activada, la grabación del flujo HEVC original se guarda por separado.

La grabación doble de vídeo por red puede conservar hasta siete imágenes recientes que el visor se saltó. El búfer reserva hasta 24 MiB contando la imagen actual. Si esta por sí sola supera el límite, solo se conserva esa imagen. El contador de sustituciones del visor puede subir incluso con los dos MP4 completos. Las imágenes recuperadas entre refrescos o al parar conservan su hora. El HUD muestra únicamente la fuente y el tiempo. En `timeline.jsonl` llevan `recovered_without_snapshot` a true y carecen de lecturas y detecciones atribuidas. En la cola del codificador caben ocho imágenes pequeñas o cuatro de más de 3 MiB. Si alguna de las dos colas se llena, aún se pueden perder pares.

**Durante una sesión de vídeo por red**, abre **F7 → Ajustes → Vídeo → Vídeo y grabación**. **Descartes HEVC en esta sesión** aparece al recibir paquetes de vídeo. La demo y las capturadoras externas carecen de estos contadores. Antes de desconectar, usa **F3 → Registro → COPIAR** o **GUARDAR** para conservar la línea `hevc_session`.

| En pantalla | Campo del diagnóstico | Qué cuenta |
|---|---|---|
| Grabación original | `original_rec_drops` | Bloques HEVC descartados al llenarse la cola de escritura del archivo original. |
| Cola de vídeo | `queue_drops` | Bloques descartados al llenarse la cola del decodificador. |
| En espera de referencia | `skipped_until_irap` | Imágenes omitidas mientras el decodificador esperaba una nueva referencia. |
| Sustituidos antes de mostrar | `replaced_before_ui` | Imágenes decodificadas que otras más recientes sustituyeron antes de que el visor las leyera. |

Los contadores acumulan datos de toda la sesión. Evita sumarlos porque un bloque puede contener varias imágenes. La misma línea incluye `corrupt` para las imágenes dañadas y `frames_gpu` para las imágenes transferidas desde la GPU y convertidas a RGB.

**Tras la grabación**, el campo `review.dropped_pairs` del JSON suma el mínimo conocido de pares MP4 descartados en los clips con contador. El valor `null` indica que ningún clip aportó el dato. Cada evento `recorder_drop` marca el fotograma guardado que notificó un aumento. Se desconoce lo ocurrido tras la última fila guardada.

## Prueba sin hardware

Descarga [oaks.csv](examples/oaks.csv?raw=true) y ábrelo en **F4 → Historial → Abrir CSV…**. Esta sesión simulada solo contiene telemetría. Selecciona **03:14** en Gráficas. Deberías ver **26,8 m**, **74 %** de batería y **74 ms** de antigüedad de telemetría. Pulsa Mapa → Centrar y vuelve a Gráficas en el mismo instante.

Ejecuta el [generador de vídeo de ejemplo](../scripts/replay-fixture.py) desde la raíz del repositorio. Requiere Python 3, FFmpeg con `libx264` y una carpeta nueva. En Windows usa `py -3` en lugar de `python3`. En Mac, el generador necesita una instalación aparte de FFmpeg con `libx264`. La copia incluida en `Cometa.app` reproduce los ejemplos pero carece de ese codificador.

```sh
python3 scripts/replay-fixture.py review-demo
```

Abre `review-demo/test flight.csv`. La sesión dura 25 segundos y carece de GPS.

| Acción | Resultado esperado |
|---|---|
| En el segundo 5, cambia de Limpia a HUD. | Franja roja arriba. HUD añade una franja blanca abajo. |
| En Cronología, pulsa la descripción del corte de vídeo. | El cursor salta a 12,5 s. Sigue habiendo telemetría sin vídeo. |
| Guarda el JSON sin marcar la casilla de lecturas. | Un evento `no_video` entre 10 y 15 s. No aparece el campo `readings`. |
| Ve al segundo 18 y exporta el SRT. | Franja azul. El segundo 18 de la sesión es el segundo 3 del MP4 02. |
| Vuelve a exportar al mismo SRT y luego prueba con otro nombre. | El original queda intacto. Con el nombre nuevo se crea un segundo archivo. |

### Ejecutar la prueba automática

Después de `cargo test --workspace --locked`, ejecuta `python3 -X utf8 -B scripts/verify_flight_review.py`.
Necesitas FFmpeg con libx264 y libx265, además de FFprobe. La prueba genera un vuelo temporal,
comprueba ambas pistas de vídeo, el corte, la privacidad de los informes y los subtítulos,
y compara los fotogramas antes y después de recuperar el HEVC. También comprueba los saltos hacia atrás
en HEVC y H.264 fragmentado contra la reproducción continua y las marcas de FFprobe.
Al terminar borra los archivos de prueba.
Usa `--seconds 300` para recorrer el corte a velocidad normal en diez ciclos de reproducción.
