# Emisión

**Cometa 1.13.4.** Hay dos caminos, y no se parecen. [English](#english).

## Ensayo en el simulador

**Ajustes → Emisión** o **Mayús+E** sigue siendo un ensayo local. Con un destino de prueba en `.example` no se abre un socket, no se contacta un servidor y no sale vídeo. REC es la grabación local y no depende de ese ensayo. La guía de ese formulario está en [Autopilot y emisión de prueba](grafito-salida.md).

## Publicación real

La única publicación que abre un socket es RTMP hacia **`127.0.0.1`**, y solo con tu consentimiento. La URL no puede llevar usuario, clave, consulta ni otro host. RTMPS, WHIP y SRT se rechazan, también en loopback. Un destino público no se abre.

La clave permanece en memoria. No va en la línea de comandos, ni en el registro, ni en `settings.json`. Si un ajuste antiguo todavía guardaba una clave o un `key=` en una URL, Cometa la quita al arrancar y no la vuelve a escribir.

El publicador tiene estados: en reposo, preparando, emitiendo, corte, reintentando, error y terminado. Hay métricas y reintentos. El vídeo se ajusta en el hilo del codificador al tamaño de la emisión, conservando la proporción y con bandas negras si hace falta; las marcas de tiempo siguen el reloj, de modo que los fotogramas saltados dejan un hueco y no aceleran la imagen. Las métricas cuentan los fotogramas descartados (`dropped`, `dropped_invalid`) y el motivo del último (`invalid_frame`, `queue_full` o `queue_busy`). El HUD sobre esa salida es opcional y está apagado por defecto. La grabación no se inicia ni se detiene con la emisión. El proceso no comparte hilo con la captura, la visión ni el mando.

## Qué no está autorizado

No hay RTMPS público, WHIP, SRT ni YouTube en esta versión. No uses la emisión en vuelo: no hay una medición p95 en la Legion Go con vídeo, visión y emisión a la vez. El arnés de la interfaz puede escribir `pipeline-p95.json` en el equipo donde lo ejecutes y deja `approved_on_legion` en falso hasta que alguien revise una pasada real. Esta nota no inventa esa cifra.

Mac no incluye TLS 1.3 ni libsrt en el FFmpeg empaquetado. No se ha recompilado para abrir esos protocolos.

## English

**Settings → Broadcast** or **Shift+E** is still a local rehearsal. A dummy `.example` address opens no socket and sends no video. Local recording stays on its own control. See the [rehearsal guide](grafito-salida.md).

The only publish that opens a socket is RTMP to **`127.0.0.1`**, and only after you consent. The URL cannot carry a user, a key, a query or any other host. RTMPS, WHIP and SRT are refused, including on loopback. A public destination is not opened.

The stream key stays in memory. It is not placed on the command line, in the log or in `settings.json`. A legacy settings file that still holds a key is scrubbed at startup and the key is not written back.

Phases are idle, preparing, emitting, cut, retrying, error and finished, with metrics and retries. The encoder thread fits the video to the output size keeping its aspect ratio, with black bars where needed; timestamps follow the clock, so skipped frames leave a gap instead of speeding the picture up. Metrics count dropped frames (`dropped`, `dropped_invalid`) and the latest reason (`invalid_frame`, `queue_full` or `queue_busy`). An optional HUD on that output is off by default. Recording is not started or stopped by the publisher. The publisher does not share a thread with capture, vision or the sticks.

Public RTMPS, WHIP, SRT and YouTube are not in this version. Do not use publish in flight. There is no Legion Go p95 measurement with video, vision and publish together. The UI harness can write `pipeline-p95.json` on the machine where you run it and leaves `approved_on_legion` false until a real run is reviewed. This note does not invent that number.

The packaged Mac FFmpeg build does not include TLS 1.3 or libsrt, and it has not been rebuilt to enable those protocols.
