# Emisión

[English](#english)

Cometa puede enviar su imagen en vivo por RTMP a **un programa de este mismo equipo**, por ejemplo OBS. Publicarla en YouTube o Twitch lo hace ese programa, no Cometa. Se abre en **Ajustes › Emisión** o con **Mayús+E**.

![Ajustes, Emisión: vista previa, destino, clave, tamaño y calidad](img/app/stream-es.webp)

## Antes de empezar

- Hace falta imagen de un dron o una capturadora, y estar en tierra. **En vuelo no se emite**; si despegas, la emisión se para.
- Un BETAFPV que está transmitiendo por ELRS cuenta como en vuelo, aunque esté en la mesa.
- Con el simulador abierto no se emite: es un ensayo (ver más abajo).

## Emitir a OBS

Cometa se conecta a `127.0.0.1` y el programa tiene que estar esperando. Estos pasos usan la «Fuente multimedia» de OBS, que puede escuchar; no se han probado con OBS en esta versión.

1. Inventa una clave de 4 a 128 letras, números o signos, sin espacios ni tildes, por ejemplo `cometa1234`.
2. En OBS, añade una «Fuente multimedia» y desmarca «Archivo local».
3. En «Entrada», escribe `rtmp://127.0.0.1:1935/live/cometa1234` (la dirección, una barra y la clave). En «Formato de entrada», `flv`. En «Opciones de FFmpeg», `listen=1`. Acepta.
4. En Cometa, deja la **Dirección del programa que recibe** en `rtmp://127.0.0.1:1935/live` y escribe la **Clave de emisión**.
5. Elige **Tamaño de la imagen** (1080p, 720p o 480p, a 30 imágenes por segundo) y **Calidad** (6, 4, 2,5 o 1,5 Mb/s). Si quieres, activa **Datos del vuelo sobre la imagen**.
6. Pulsa **Comprobar** y, después, **Empezar a emitir**.

Cometa muestra **En directo**, el tiempo, lo que envía, las imágenes por segundo y las perdidas. Para terminar, **Parar la emisión** y confirma. **Salir de la pantalla de Emisión también la para.**

Otros programas que reciban RTMP en el propio equipo sirven igual: la clave es el nombre del flujo que se publica.

## Ensayar en el simulador

Con el simulador abierto, **Empezar el ensayo** recorre los mismos pasos sin abrir ninguna conexión y sin necesitar clave. Puedes **Simular un corte**, **Reanudar** y **Ver la cabina** mientras sigue.

## Si no conecta

- «No se pudo conectar con el programa que recibe»: ábrelo antes, comprueba la dirección, el puerto y la clave, y pulsa **Comprobar** otra vez. La clave hay que volver a escribirla.
- **Sin conexión**: se ha cortado y Cometa reintenta. Tras varios intentos, desiste.
- **No se está enviando**: este equipo no tiene con qué codificar el vídeo.
- **Imágenes perdidas**: el equipo o el programa que recibe van justos. Baja el tamaño o la calidad.

## Límites

- Solo `rtmp://127.0.0.1`. No se admiten `localhost`, otras direcciones, RTMPS, WHIP ni SRT, ni usuario o clave dentro de la dirección.
- Sin sonido.
- La clave se queda en memoria: no va en los ajustes, en el registro ni en la línea de órdenes, y se borra al empezar o al salir de la pantalla.
- La grabación es aparte: emitir no la inicia ni la para.
- En esta versión solo se ha probado con equipos simulados. No hay medidas de rendimiento emitiendo a la vez que se usa la visión en una Legion Go.

## English

Cometa can send its live picture over RTMP to **a program on this same computer**, such as OBS. Publishing to YouTube or Twitch is done by that program, not by Cometa. Open it in **Settings › Streaming** or with **Shift+E**.

![Settings, Streaming: preview, destination, key, size and quality](img/app/stream-en.webp)

## Before you start

- You need a picture from a drone or a capture device, on the ground. **No streaming in flight**; if you take off, the stream stops.
- A BETAFPV that is transmitting over ELRS counts as in flight, even on the table.
- With the simulator open nothing is streamed: it is a rehearsal (see below).

## Stream to OBS

Cometa connects to `127.0.0.1` and the program has to be waiting. These steps use the OBS “Media Source”, which can listen; they have not been tested with OBS in this version.

1. Make up a key of 4 to 128 characters without spaces, for example `cometa1234`.
2. In OBS, add a “Media Source” and untick “Local File”.
3. In “Input” type `rtmp://127.0.0.1:1935/live/cometa1234` (the address, a slash and the key). In “Input Format”, `flv`. In “FFmpeg Options”, `listen=1`. Accept.
4. In Cometa, leave **Address of the receiving program** as `rtmp://127.0.0.1:1935/live` and type the **Stream key**.
5. Choose **Picture size** (1080p, 720p or 480p, at 30 frames per second) and **Quality** (6, 4, 2.5 or 1.5 Mb/s). Turn on **Flight data on the picture** if you like.
6. Press **Check**, then **Start streaming**.

Cometa shows **Live**, the time, what it sends, frames per second and frames lost. To end, **Stop streaming** and confirm. **Leaving the Streaming screen also stops it.**

Other programs that receive RTMP on the same computer work the same way: the key is the name of the published stream.

## Rehearse in the simulator

With the simulator open, **Start the rehearsal** goes through the same steps without opening any connection and without needing a key. You can **Simulate a dropout**, **Resume** and **View cockpit** while it goes on.

## If it does not connect

- “Could not connect” message: open the program first, check address, port and key, and press **Check** again. You have to type the key again.
- **Not connected**: the link dropped and Cometa retries. After several attempts it gives up.
- **Nothing is being sent**: this computer has nothing to encode the video with.
- **Frames lost**: the computer or the receiving program cannot keep up. Lower the size or the quality.

## Limits

- Only `rtmp://127.0.0.1`. `localhost`, other addresses, RTMPS, WHIP and SRT are not accepted, nor is a user or key inside the address.
- No sound.
- The key stays in memory: it is not written to the settings, the log or the command line, and it is erased when you start or leave the screen.
- Recording is separate: streaming neither starts nor stops it.
- In this version it has only been tested with simulated equipment. There are no performance figures for streaming while vision runs on a Legion Go.
