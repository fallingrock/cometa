# Cometa 0.7.0 · Field preview

[Castellano](#guía-de-campo) · [Compatibility](COMPATIBILITY.md) · [Model registry](MODELO-REGISTRO.md)

This guide describes the development build. The 0.6.0 download has its own demo and controls.

## Try it without hardware

Open **Try demo** on the home screen or press **F9**. The built-in 30-second loop runs offline. Use the scene buttons to jump to the forest, bison or wildfire. Smoke begins at 20 seconds and flames at 24 seconds. Use **Pause** to hold a frame. **F6 → Video** lets you disable the guide or open your own local file.

![Bison footage with the guide label and the essential HUD](img/field-hud.jpg)

- **F8** expands live video to full screen. **M** opens the full menu. **Esc** dismisses the active dialog, then the menu, then the immersive view. The previous window mode is restored.
- Choose the interface language at the bottom of the left column. The choice is saved locally. Translations are in review. Technical messages and release notes may still use Spanish.
- **F9** ends the demo. Demo telemetry is simulated. The app blocks new hardware connections and sighting records in this mode. Exit the demo before trying the capture device.

## Tell a guide from a detection

The **GUIDE** tag marks a timed annotation. Turn on **Vision** to hide all guide boxes. **F2 → Download RGB** retrieves the [pinned YOLO26n ONNX export](https://huggingface.co/flotek/yolo26n-onnx/tree/7f58af7369f612d0ce97faacf70cea4ba44d4404). The first download needs internet. The video and inference stay local. Model files are separate from Cometa.

![Full-window Vision panel showing the selected model, checksum and execution provider](img/field-models.jpg)

**Verified** checks the file against the catalog. An execution provider such as DirectML or CPU shows the engine loaded. Enable detection, pick **Monitoring** and play the wildlife chapter to check the running inference rate. This RGB model groups people, animals and vehicles. It does not identify species, fire, smoke or trees. The demonstration is not a wildfire warning system.

## Two independent connections

**F1 → BETAFPV** separates video from control. The [Meteor75 Pro P1](https://betafpv.com/collections/artlynk-protocol/products/meteor75-pro-p1-brushless-whoop-quadcopter) combines a P1 video transmitter with a 2.4 GHz ELRS receiver. The profile remains experimental.

- **Video** goes from the [P1 HD VRX Standard](https://betafpv.com/products/p1-hd-vrx-standard) mini HDMI output to an HDMI capture device and then to a USB port on the PC. Cometa uses sources exposed by Windows through DirectShow. Check the actual image, resolution and displayed frame rate. A capture device can deliver a black screen or a “no signal” image at a steady rate. Frame rate is not end-to-end latency.
- **Control** requires a working CRSF interface. The [Micro TX](https://betafpv.com/products/elrs-micro-tx-module) is a transmitter module. Its [documented USB maintenance function](https://support.betafpv.com/hc/en-us/articles/4404231679129-How-to-Flash-Firmware-of-ELRS-RX-TX?page=1) does not establish that it accepts live CRSF control from a PC. A serial port alone does not confirm a radio link.

These combinations have not been tested end to end on physical hardware. Use the capture view for observation and demonstrations. Do not rely on it for piloting or treat a successful software check as flight clearance.

---

## Guía de campo

Esta guía corresponde a la versión 0.7.0 en desarrollo. La 0.6.0 publicada conserva su demo anterior.

### Presentación sin dron

1. Pulsa **Probar demo** o **F9** desde inicio. La app impide entrar con una conexión, una capturadora o una conexión automática pendiente.
2. Pulsa **F8** para ampliar el vídeo. Puedes pausar y saltar a **Bosque** (0 s), **Fauna** (10 s) o **Incendio** (20 s). Las llamas aparecen en el segundo 24. La telemetría es simulada.
3. Abre **M**. El selector de idioma está al pie de la columna izquierda. Ofrece español, inglés, francés, alemán, ruso, catalán y chino simplificado. Queda revisión lingüística de mensajes técnicos. En **F6 → Vídeo** puedes desactivar la guía y abrir un vídeo propio.
4. **Esc** cierra primero el diálogo o el menú y después la vista de vídeo. **F9** sale de la demo. Los avistamientos de la demo nunca se añaden al registro.

![Vídeo de humo con la etiqueta GUÍA y los controles de reproducción](img/field-demo.jpg)

### Comprobación de visión

- **F2 → Descargar RGB** instala YOLO26n (unos 5 MB). **Importar ONNX** reconoce los archivos del catálogo por su hash. **Verificar** vuelve a comprobar la carpeta.
- **Verificado** confirma que el archivo coincide con la referencia. **DmlExecutionProvider** o **CPUExecutionProvider** indican que el motor se ha cargado. La frecuencia de inferencia aparece al activar la detección con vídeo.
- Elige **Vigilancia** y **YOLO26n · RGB**. Activa la detección en el capítulo de bisontes. Al hacerlo desaparecen todas las anotaciones **GUÍA**. Si no hay detecciones, la app deja la imagen sin cajas. El modelo agrupa personas, vehículos y animales. Las guías de fuego, humo y copas son ejemplos sincronizados con el vídeo.
- La demo funciona sin modelos. Para ejecutar inferencia en Windows se necesita ONNX Runtime. Consulta [Visión](vision.md) para comprobar las bibliotecas y los pesos.

![Análisis local del capítulo de fauna con YOLO26n, con la etiqueta ONNX y la confianza de cada caja](img/field-onnx.jpg)

La confianza pertenece a cada caja. Varias cajas pueden corresponder al mismo animal. El vídeo de prueba no sirve para estimar la precisión ni para contar ejemplares.

### Vídeo y mando por separado

![Perfil experimental con entradas de vídeo y radio independientes](img/field-inputs.jpg)

**Vídeo**. Conecta la salida mini HDMI del P1 HD VRX Standard a la entrada HDMI de la capturadora y esta a un puerto USB del ordenador. En **F1 → BETAFPV → Capturadora HDMI**, pulsa **Buscar** y selecciona la fuente. Si el controlador devuelve una lista vacía, introduce el nombre de Windows. Pulsa **Abrir vídeo externo**. El perfil admite fuentes DirectShow, incluidas capturadoras UVC compatibles con Windows. La [Cam Link 4K](https://help.elgato.com/hc/en-us/articles/360027963272-Cam-Link-4K-Technical-Specifications) documenta 1080p60 y USB 3. No se ha medido el retardo con el P1.

Comprueba que hay imagen en movimiento. Los fotogramas de una pantalla negra o de un aviso de la capturadora también se contabilizan. La cifra de fps mide la imagen mostrada. La latencia requiere una prueba independiente. El visor admite HUD, fotos y Visión. REC corresponde al flujo HEVC de un controlador compatible.

**Radio**. Ver vídeo no confirma que haya mando. Un puerto serie tampoco demuestra que el Micro TX reciba órdenes CRSF por USB. Cometa inicia la sesión en **SEGURO**, separa los datos de radio de la telemetría de la controladora y exige confirmación para cambiar de estado. Sin telemetría válida y un mando comprobado no habilita el control inicial. El perfil carece de despegue, aterrizaje automático y retorno a casa.

**Pendiente de banco**. Quedan por validar el modelo y firmware concretos, la interfaz CRSF, el enlace con el receptor, la asignación del mando, la pérdida de enlace y el retardo del conjunto de vídeo. Haz las comprobaciones en tierra y [sin hélices](https://betaflight.com/docs/wiki/app/motors-tab). No uses el visor de captura como referencia de pilotaje. Las pruebas por software no certifican el vuelo.

[Créditos del vídeo y licencias](../THIRD-PARTY.md) · [Detalles de los controladores](DRIVERS.md)
