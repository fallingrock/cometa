# Review a recorded flight

**1.1.0-alpha.2 · Local preview · Unpublished** · [Español](#revisar-un-vuelo-grabado)

Open **F4 → Missions**. Select a saved flight in **History** or use **Charts → Open CSV…**, then choose **Player**. Finish live sessions first. Keep each flight’s CSV and video folders together in their own directory.

## Five things to check

1. **Timeline** pauses playback. Tap a timestamp to jump to a boundary or the description to inspect a gap. Video gaps describe intervals between readable clips.
2. **Player, Map and Charts** share elapsed time. Move the Map slider and tap **Center**. Without a valid position the marker disappears and **No GPS** replaces Center.
3. **Diagnostics** distinguishes missing readings from telemetry over one second old. Age measures time since the last update. A recording gap alone cannot establish a radio failure or camera delay.
4. **Export → SRT subtitles** appears during video. Load the SRT alongside the active **Clean** or **HUD** MP4. Captions use the clip’s clock and available readings.
5. **Export → Save JSON** records relative times and up to 10,000 events. Optionally include altitude, speed and battery once per second where available. The report cannot reopen a session.

**Local recording drops.** `dropped_pairs` totals the minimum known Clean/HUD frame pairs lost across clips. A `recorder_drop` event marks the saved frame reporting an increase. Losses after the last saved row are unknown. A null count means the counter was unavailable.

**Privacy.** Cometa saves JSON and SRT locally without uploading them. Both omit coordinates, absolute dates, identifiers, paths and images. Check filenames and contents before sharing. Original files may reveal your location.

## Try it without hardware

Open [oaks.csv](examples/oaks.csv). Select **03:14** in Charts. Expect **26.8 m**, **74%** battery and **74 ms** telemetry age. Tap Map → Center. Return to Charts at the same time.

Run the [video example generator](../scripts/replay-fixture.py) from the repository root. It needs Python 3, FFmpeg with `libx264` and a new folder. On Windows use `py -3` for `python3`.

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

---

# Revisar un vuelo grabado

**1.1.0-alpha.2 · Versión local de prueba · Sin publicar**

Abre **F4 → Misiones**. Elige un vuelo guardado en **Historial** o usa **Gráficas → Abrir CSV…**. Entra en **Reproductor**. Si estás grabando, termina la sesión primero. Agrupa el CSV y los vídeos de cada vuelo en una carpeta propia.

## Cinco comprobaciones

1. **Cronología** pausa la reproducción. Pulsa una hora para ir al límite de un intervalo o la descripción para inspeccionar el corte. Los huecos de vídeo indican tramos entre clips legibles.
2. **Reproductor, Mapa y Gráficas** comparten el tiempo transcurrido. Mueve la barra del mapa y pulsa **Centrar**. Sin posición válida desaparece la marca y aparece **Sin GPS** en lugar de Centrar.
3. **Diagnóstico** distingue la falta de lecturas de la telemetría con más de un segundo de antigüedad. La edad mide el tiempo desde la última actualización. Un corte de grabación por sí solo no demuestra un fallo de radio ni mide el retardo de la cámara.
4. **Exportar → Subtítulos SRT** aparece cuando hay vídeo. Abre el SRT junto al MP4 de la pista activa, **Limpia** o **HUD**. Usa el reloj del clip y las lecturas disponibles.
5. **Exportar → Guardar JSON** registra tiempos relativos y hasta 10 000 incidencias. Puedes incluir altitud, velocidad y batería una vez por segundo si hay datos. El informe no permite reabrir la sesión.

**Descartes locales.** `dropped_pairs` suma el mínimo conocido de pares de fotogramas Limpia/HUD descartados por clip. Cada evento `recorder_drop` marca el fotograma guardado que registra un aumento. Se desconoce lo ocurrido tras la última fila guardada. Un valor nulo indica que faltaba el contador.

**Privacidad.** Cometa guarda el JSON y el SRT en el equipo sin enviarlos. Ambos omiten coordenadas, fechas absolutas, identificadores, rutas e imágenes. Revisa nombres y contenidos antes de compartirlos. Los originales pueden revelar tu ubicación.

## Prueba sin hardware

Abre [oaks.csv](examples/oaks.csv). Selecciona **03:14** en Gráficas. Deberías ver **26,8 m**, **74 %** de batería y **74 ms** de antigüedad de telemetría. Pulsa Mapa → Centrar y vuelve a Gráficas en el mismo instante.

Ejecuta el [generador de vídeo de ejemplo](../scripts/replay-fixture.py) desde la raíz del repositorio. Requiere Python 3, FFmpeg con `libx264` y una carpeta nueva. En Windows usa `py -3` en lugar de `python3`.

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
