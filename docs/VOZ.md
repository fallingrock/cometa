# Preguntar hablando

En el **Asistente** puedes hacer la pregunta con la voz. Se transcribe en tu equipo: el audio no sale de él ni se guarda. [English](#english).

## Activarla

1. Abre **Asistente** (**F6**). En **Voz**, enciende **Preguntar hablando**.
2. La primera vez, pulsa **Descargar (59,7 MB)**. Es el modelo de voz, se baja de Hugging Face y se baja una sola vez. Cometa comprueba su tamaño y su SHA-256. Puedes pulsar **Cancelar la descarga**.
3. Mantén **F12** o el botón del micrófono (**Mantén para hablar**), pregunta y suelta. Con **Intro** o con **A** en el mando, una pulsación empieza y la siguiente termina. Cada pregunta dura como mucho 8 s.

macOS pide permiso para el micrófono. Windows no muestra aviso: si no escucha, revisa la privacidad del micrófono en Windows.

Sin conexión, copia `ggml-base-q5_1.bin` (59 707 625 bytes, SHA-256 `422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898`) en la carpeta `whisper` de los datos de Cometa.

## Cuándo no escucha

Solo escucha con el Asistente abierto y la ventana activa. No escucha en vuelo real, con los motores en marcha, con un diálogo o una alerta abiertos ni con el simulador en pausa. **Esc** cancela la grabación. No hay palabra para despertarlo ni botón directo del mando.

## Qué contesta

Lo que has dicho aparece en el chat. Cometa contesta aquí mismo, sin proveedor de IA, sobre:

- el espacio aéreo (ENAIRE);
- el tiempo y el viento;
- el tráfico cercano (ADS-B);
- tu último vuelo;
- cómo tienes los ajustes.

Esas respuestas se leen en voz alta con la voz del sistema mientras **Preguntar hablando** está encendido. Si no hay voz para tu idioma, queda el texto. En el simulador no consulta datos reales.

Otras preguntas necesitan un proveedor de IA (**Añadir IA**). Qué se le envía se marca en **Qué puede ver** y se revisa con **Ver lo que se envía**. Si la pregunta lleva una cifra con más de tres decimales, no se envía: escríbela sin coordenadas.

Ninguna frase hace volar el dron: «despega» o «sí» no abren diálogos ni mandan órdenes. **Empezar de cero** borra la conversación.

## Qué no está probado

No se ha probado con un micrófono físico y el modelo real: las pruebas usan audio simulado. No se ha medido cuánto tarda en la Legion Go. Por eso la voz sigue apagada en vuelo.

Para quien compila: encenderla en vuelo exige antes una prueba en la Legion Go de al menos 10 minutos (mejor 30), enchufada y a batería, con vídeo, detección, imagen en imagen, emisión y voz, y revisar el p95 de la interfaz. Solo entonces se pone `VOICE_IN_FLIGHT_MEASURED` a `true` en `crates/core/src/voice.rs`.

## English

You can ask the **Assistant** by voice. Speech is transcribed on your computer: the audio does not leave it and is not saved.

1. Open **Assistant** (**F6**). Under **Voice**, turn on **Ask by voice**.
2. The first time, press **Download (59.7 MB)**. The voice model comes from Hugging Face, once; its size and SHA-256 are checked. **Cancel the download** stops it.
3. Hold **F12** or the microphone button (**Hold to talk**), ask and release. With **Enter** or the gamepad **A**, one press starts and the next one ends. At most 8 s.

macOS asks for microphone permission. Windows shows no prompt: check its microphone privacy settings. Offline, copy `ggml-base-q5_1.bin` into the `whisper` folder of Cometa's data (size and hash above).

It only listens with the Assistant open and the window focused: never in real flight, with motors running, with a dialog or alert open or with the simulator paused. **Esc** cancels. There is no wake word.

Cometa answers by itself about airspace, weather and wind, nearby traffic, your last flight and your settings, and reads those answers aloud with the system voice while **Ask by voice** is on. In the simulator it does not consult real data. Anything else needs an AI provider (**Add AI**); what it gets is set under **What it can see** and shown by **See what gets sent**. A question carrying a number with more than three decimals is not sent. No sentence ever flies the drone. **Start over** clears the chat.

A physical microphone with the real model has not been tested, and no Legion Go transcription time has been measured, so voice stays off in flight. To enable it, first run at least 10 minutes (ideally 30) on a Legion Go, plugged in and on battery, with video, detection, picture in picture, streaming and voice, check the UI p95, and only then set `VOICE_IN_FLIGHT_MEASURED` to `true` in `crates/core/src/voice.rs`.
