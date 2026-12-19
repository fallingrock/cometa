# Voz local F12

**Cometa 1.11.0.** [English](#english).

## Qué hace

En **Ajustes → Asistente**, activa **Voz local con F12** y mantén pulsada **F12** con esa pestaña abierta y la ventana en foco. Se graba como máximo 8 s de audio en RAM (16 kHz mono) y se transcribe en el equipo; el audio y la transcripción no se guardan en disco, ni en el informe, la cronología, el diagnóstico o F3. Esc cancela antes que cualquier otra acción. El silencio no llama al modelo.

La frase reconocida se muestra siempre en el chat. La respuesta es una plantilla traducida y se intenta leer con la voz del sistema (macOS `say`, Windows System.Speech); si no hay voz para tu idioma, queda el texto. No hay palabra de activación, ni botón de mando, ni captura mientras hay un diálogo, motores, una alerta o la demo en pausa.

## Modelo opcional

El modelo no se descarga solo y no va en el instalador. Copia `ggml-base-q5_1.bin` (59 707 625 bytes, SHA-256 `422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898`) en la carpeta `whisper` de los datos de Cometa, o indica otra ruta en ajustes. Antes de cargarlo se comprueba tamaño, cabecera `ggml` y SHA-256. La transcripción usa CPU; esta compilación no incluye Metal, CUDA ni Vulkan.

macOS muestra el aviso de micrófono (`NSMicrophoneUsageDescription`) y la app se firma con el permiso de entrada de audio. En Windows no hay aviso del sistema: revisa la privacidad del micrófono si falla la captura.

## Consultas solo lectura

Funcionan también sin proveedor de lenguaje, mediante el matcher local en los siete idiomas:

- `enaire_zone`: estado de las zonas ENAIRE, sin autorización ni órbita.
- `weather_now`: estado del tiempo y viento redondeado, sin coordenadas exactas.
- `adsb_nearby`: tráfico local o nube, sin identificadores ni datos sensibles.
- `last_flight`: si hay un vuelo guardado y su día.
- `settings_snapshot`: ajustes sin claves ni direcciones.

Como máximo se resuelven dos consultas por turno; los argumentos se limitan a 64 B y la respuesta saneada a 4 KB. En demo las consultas devuelven `error: demo`. Una orden como «despega» o «sí» no abre ningún diálogo ni construye una acción de vuelo.

Si una pregunta lleva una cifra con más de tres decimales y el proveedor usa red, no se envía: pide reescribirla sin coordenadas. **LIMPIAR CHAT** borra el historial.

## En vuelo

La voz está desactivada en vuelo real en la 1.11.0. Antes de habilitarla hay que medir en la Legion Go al menos 10 minutos (mejor 30), enchufada y a batería, con vídeo, detección, PiP, emisión y voz, y revisar el `p95` de la interfaz. Solo entonces se pone `VOICE_IN_FLIGHT_MEASURED` a `true` en `crates/core/src/voice.rs`; un ajuste no salta esa constante. En tierra y en la demo funciona ya.

## Límites de esta versión

No se ha probado un micrófono físico ni el modelo real en este entorno: los tests usan WAV en memoria y no abren el dispositivo. Piper no se incluye; la voz es la del sistema. No se ha medido el p95 global ni el tiempo de transcripción en la Legion Go.

## English

Under **Settings → Assistant**, turn on **Local voice with F12** and hold **F12** with that tab open and the window focused. At most 8 s of audio stays in RAM (16 kHz mono) and is transcribed on this computer; neither audio nor transcript is saved to disk, reports, timelines, diagnostics or F3. Esc cancels before anything else. Silence never calls the model.

The recognised sentence is always shown in the chat. The reply is a translated template and is spoken with the system voice (macOS `say`, Windows System.Speech); without a voice for your language the text remains. There is no wake word, no gamepad button and no capture during dialogs, motors, alerts or a paused demo.

The model is not downloaded automatically and is not in the installer. Copy `ggml-base-q5_1.bin` (59 707 625 bytes, SHA-256 `422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898`) into the `whisper` folder of Cometa's data or set another path in settings. Size, `ggml` header and SHA-256 are checked before loading. Transcription uses the CPU; this build has no Metal, CUDA or Vulkan.

macOS shows the microphone prompt (`NSMicrophoneUsageDescription`) and the app is signed with the audio-input entitlement. Windows has no system prompt: check microphone privacy if capture fails.

The five read-only queries work even without a language provider through the local matcher in all seven languages: `enaire_zone`, `weather_now`, `adsb_nearby`, `last_flight` and `settings_snapshot`. At most two calls per turn, arguments under 64 B and a sanitised result under 4 KB. In the demo they return `error: demo`. A command such as “take off” or “yes” never opens a dialog or builds a flight action. Questions carrying a number with more than three decimals are not sent to a network provider. **CLEAR CHAT** deletes the history.

Voice is disabled in real flight in 1.11.0. Enabling it requires a Legion Go run of at least 10 minutes (ideally 30), plugged in and on battery, with video, detection, PiP, publish and voice, and a reviewed UI `p95`. Only then may `VOICE_IN_FLIGHT_MEASURED` be set to `true` in `crates/core/src/voice.rs`; a setting cannot bypass that constant. It works on the ground and in the demo today.

A physical microphone and the real model have not been tested in this environment; tests use in-memory WAV and do not open the device. Piper is not included: the system voice is used. No global p95 or Legion Go transcription time has been measured.
