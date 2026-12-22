# Preguntas frecuentes y solución de problemas

Guía de Cometa 1.13.4. [Primer vuelo](primer-vuelo.md) · [Instalación](instalar.md) · [Guía de campo](field-preview.md#guía-de-campo) · [Registro](LOGS.md) · [Modelos](MODELOS.md) · [ADS-B](ADSB.md) · [ENAIRE](ENAIRE.md) · [Emisión](EMISION.md).

## Índice

1. [¿Qué drones son compatibles?](#1-qué-drones-son-compatibles)
2. [¿Necesita internet?](#2-necesita-internet)
3. [Windows SmartScreen bloquea el ejecutable](#3-windows-smartscreen-bloquea-el-ejecutable)
4. [¿Por qué arranca siempre en SEGURO?](#4-por-qué-arranca-siempre-en-seguro)
5. [Aviso «MANDO MUDO»: los sticks no responden](#5-aviso-mando-mudo-los-sticks-no-responden)
6. [El vídeo se ve a bloques o la pantalla está en negro](#6-el-vídeo-se-ve-a-bloques-o-la-pantalla-está-en-negro)
7. [¿D3D11VA o software? ¿Cómo lo fuerzo?](#7-d3d11va-o-software-cómo-lo-fuerzo)
8. [¿Puedo volar sin GPS?](#8-puedo-volar-sin-gps)
9. [El botón DESPEGAR no hace nada](#9-el-botón-despegar-no-hace-nada)
10. [Al buscar actualizaciones sale «GitHub limita las consultas»](#10-al-buscar-actualizaciones-sale-github-limita-las-consultas)
11. [No puedo actualizar con el dron conectado](#11-no-puedo-actualizar-con-el-dron-conectado)
12. [¿Por qué la carpeta de datos se llama «cometa-rs»?](#12-por-qué-la-carpeta-de-datos-se-llama-cometa-rs)
13. [¿Dónde están los logs y el crash.log?](#13-dónde-están-los-logs-y-el-crashlog)
14. [¿Cómo copio un diagnóstico para pedir ayuda?](#14-cómo-copio-un-diagnóstico-para-pedir-ayuda)
15. [¿Dónde se guardan vídeos, fotos y telemetría?](#15-dónde-se-guardan-vídeos-fotos-y-telemetría)
16. [La pestaña VISIÓN dice «no disponible»](#16-la-pestaña-visión-dice-no-disponible)
17. [¿Cómo pruebo Cometa sin dron?](#17-cómo-pruebo-cometa-sin-dron)
18. [¿Autopilot pilota el dron?](#18-autopilot-pilota-el-dron)
19. [¿Por qué la emisión no llega a mi servidor?](#19-por-qué-la-emisión-no-llega-a-mi-servidor)
20. [¿Cómo hago zoom con dos dedos?](#20-cómo-hago-zoom-con-dos-dedos)
21. [¿Puedo ver mis vuelos desde el móvil?](#21-puedo-ver-mis-vuelos-desde-el-móvil)

---

## 1. ¿Qué drones son compatibles?

- **DJI Neo (Wi-Fi):** el único verificado en campo, con el dron en el suelo según el autor. El vuelo libre no está validado. Conecta sin el **RC-N3**: si el mando DJI está enlazado al Neo, el dron usa su enlace propietario del mando y Cometa no puede verlo por Bluetooth ni por la Wi-Fi del dron. Apaga el mando o desenlázalo del Neo y reinicia el dron antes de usar Cometa.
- **ELRS / CRSF** se conecta por una interfaz serie compatible. Se probó en banco, sin hélices, el 2026-12-18; falta validarlo en vuelo. El perfil BETAFPV separa la entrada de vídeo y la de radio. No permite despegue, aterrizaje automático ni retorno.
- **F1 → Betaflight** abre el banco USB de solo lectura, sin pilotaje. **F1 → MAVLink** ofrece telemetría y misiones por UDP en fase experimental. Con un perfil DroneBridge o SITL y telemetría de vehículo se puede quitar SEGURO: tras 0,25 s de neutro los sticks pilotan por `MANUAL_CONTROL`, y el despegue y el aterrizaje son órdenes explícitas. Sin ese perfil se queda en SEGURO. No está validado en vuelo.

Más detalle en [DRIVERS.md](DRIVERS.md).

## 2. ¿Necesita internet?

La demo integrada, la inferencia local y el enlace directo no requieren internet. Sí lo usan estas funciones.

- **F2 → Tienda de modelos** consulta Hugging Face o GitHub al descargar o buscar actualizaciones. Cometa publica en GitHub sus conversiones de MegaDetector V6 MIT y RF-DETR Medium. La verificación y el análisis se realizan en local.
- En **F4 → Mapa**, **Calcular tamaño** y **Descargar** consultan el índice y los archivos de Protomaps para los mapas sin conexión (hasta `z15` en **Zona visible**). Si el índice no responde, Cometa comprueba el archivo diario oficial de Protomaps. Si todavía no existe, busca en los dos días anteriores. Valida el formato y el tamaño antes de ofrecer la descarga. En **Ortofotos, capas y coordenadas**, **Descargar** solicita al IGN o al ICGC el área elegida (hasta **8K cosido** en mosaico 2×2, JPEG o PNG, con progreso cancelable). Los mapas guardados se abren sin conexión y se pueden exportar a PNG/JPEG o borrar.
- **Usar la ubicación de Windows** está desactivada por defecto. Si la activas, Windows puede utilizar sus servicios de localización para estimar la posición del piloto.
- **Usar ubicación por internet (IP)** está activada por defecto en **Ajustes › Posición del piloto**: si no hay GPS ni ubicación de Windows, Cometa pide a un servicio público (ipwho.is, o ipapi.co si falla) una posición aproximada a partir de tu IP.

- **Buscar actualizaciones** (al arrancar, desactivable en Ajustes › Sistema › Actualizaciones › «Buscar al arrancar»). GitHub ve tu IP.
- **ASISTENTE** con OpenAI, Anthropic, QDivZero o NaN builders: envía telemetría, la posición redondeada a ~100 m, el último informe de vuelo y los últimos avistamientos. Con Ollama (local) no sale nada del equipo.

Las novedades y las licencias de Ajustes › Sistema › Acerca de van dentro del ejecutable y se leen sin conexión.

## 3. Windows SmartScreen bloquea el ejecutable

El ejecutable no lleva firma Authenticode de Windows. Desde la versión 1.0.0, el actualizador de Cometa comprueba la firma Ed25519 del archivo de sumas y el SHA-256 del ejecutable. Para una descarga manual, sigue la [guía de verificación](instalar.md#2-verificar-el-sha-256).

## 4. ¿Por qué arranca siempre en SEGURO?

Es deliberado: SEGURO significa solo vídeo y telemetría, sin enviar sticks al dron, y **no se recuerda entre sesiones**. Solo `--demo` arranca sin él, porque no hay dron. La opción `--dry` ya no hace nada.

Para armar, toca el botón SEGURO del raíl izquierdo o desactiva «Modo seguro (solo vídeo)» en AJUSTES › Seguridad. Tras armar, los controles esperan 0,25 s con sticks centrados y botones sueltos. Poner SEGURO en vuelo pide confirmación; un aterrizaje en curso continúa y los descensos automáticos con motores en el OSD no se suprimen.

## 5. Aviso «MANDO MUDO»: los sticks no responden

Significa que el mando se mueve (Cometa lo ve por HID en la Legion Go) pero XInput llega a cero. La causa habitual es que **Steam o Legion Space** retienen el mando. Cometa solo detecta Steam; si es Legion Space (o su modo escritorio), ciérralo a mano.

1. Abre MENÚ › MANDO (F5).
2. Si detecta Steam, pulsa **CERRAR STEAM**.
3. Comprueba que en MANDO aparece «Mando conectado · XInput N».

Otros puntos: los botones traseros de la Legion (Y1–Y3, M2, M3) no llegan por XInput y no están mapeados. Si el mando se desconecta, los sticks pasan a neutro sin cambiar de fuente; si quieres volar con teclado, elige **Teclado** en Mando (F5) o la cabina en tierra, en SEGURO y con 0,25 s de neutro.

## 6. El vídeo se ve a bloques o la pantalla está en negro

Si ves mosaicos grises y el mensaje `Could not find ref with POC`, FFmpeg no tiene una imagen de referencia que necesita para reconstruir las siguientes. Desde la versión 1.0.3, Cometa descarta las imágenes que detecta como dañadas y pide una referencia nueva. Durante la recuperación, la última imagen puede estar congelada. Espera a que se estabilice antes de iniciar el despegue. Si persiste, usa **F3 → Enviar**: revisa la vista previa redactada y abre la incidencia en GitHub. Incluye los contadores de errores y descartes.

- **Vídeo detenido tras unos segundos:** pulsa **K** para pedir un fotograma clave. El HUD avisa «Vídeo detenido · pulsa K para recuperarlo» pasados 1,5 s sin frames.
- **Nunca llega vídeo.** En Windows, usa el [instalador completo](instalar.md) o extrae todo el ZIP portátil. Mantén las DLL de FFmpeg junto a `cometa.exe`. En Mac, [Cometa.app](macos.md#instalación-en-mac) incluye esas bibliotecas. Para una capturadora USB, revisa el permiso de cámara y selecciona la fuente en **F7 → Enlaces**.
- **Enlace degradado:** el chip del HUD muestra latencia, Hz y fps. Con calidad MALO se bloquea el despegue.
- **Arranque en frío** (dron en modo SDR, sin vídeo ni telemetría): la conmutación Wi-Fi está implementada pero **no se ha probado con el dron real**.

## 7. ¿D3D11VA o software? ¿Cómo lo fuerzo?

En Cometa 1.13.4, el vídeo HEVC de red empieza por CPU. Mientras tanto, Windows prueba la GPU con el mismo vídeo. Solo pasa a D3D11VA si consigue procesar las imágenes pendientes. Si el equipo tarda demasiado o el flujo no trae las cabeceras necesarias, sigue por CPU. En macOS y Linux se usa la CPU.

En el diagnóstico de una sesión de red, `frames_gpu` cuenta imágenes que la GPU ha transferido y Cometa ha convertido a RGB. Un valor positivo confirma que se usó la GPU en algún momento de la sesión. [Cómo interpretar los descartes](flight-review.md#revisar-un-vuelo-grabado).

Para comparar la misma escena con decodificación por CPU en Windows, ejecuta `cometa.exe --sw-decode` o define `COMETA_FORCE_SW=1` para ese proceso. Para volver al modo automático, cierra Cometa y ábrela sin la opción y con la variable eliminada.

## 8. ¿Puedo volar sin GPS?

Cometa pide confirmación en pantalla en cada despegue sin GPS o sin punto de retorno. El vuelo libre con este flujo está pendiente de validación física.

- Sin GPS no hay RTH y la geocerca de distancia no te protege.
- La confirmación vale **solo para esa sesión** y se pide cada vez.
- El botón **Y** del mando no acepta la confirmación de vuelo sin GPS.

Por defecto Cometa espera 12 satélites estables durante 10 s. Puedes ajustar esos valores en **Ajustes › Seguridad**. Con menos de 6 satélites siempre pide la confirmación de vuelo sin GPS en pantalla.

## 9. El botón DESPEGAR no hace nada

Comprueba el seguro, los controles centrados, la batería y el enlace. Si aparece «Sin punto de retorno», Cometa no dispone de un origen confirmado para el regreso automático.

En un DJI Neo sin mando, pulsa **T** con la ventana activa y las teclas de vuelo sueltas. Comprueba que aparece **Teclado verificado** antes de confirmar. **Esc** cancela. Para revisar un mando conectado abre **F5**.

## 10. Al buscar actualizaciones sale «GitHub limita las consultas»

GitHub responde 403 o 429 cuando una IP hace demasiadas consultas anónimas (en torno a 60 por hora). Espera un rato y vuelve a pulsar BUSCAR en Ajustes › Sistema › Actualizaciones. Si no tienes red, el mensaje es «sin conexión con GitHub». Puedes evitar la consulta automática desactivando «Buscar al arrancar».

## 11. No puedo actualizar con el dron conectado

El reinicio cortaría el enlace. En Windows, **Actualizar** y **Reiniciar ahora** también se desactivan al grabar, usar vídeo externo, trabajar en el banco USB, iniciar una conexión o practicar en la demo. El aviso bajo el botón indica qué actividad debes terminar.

El actualizador de Windows comprueba la firma Ed25519 del archivo de sumas y el SHA-256 del ejecutable. Sustituye solo `cometa.exe`. Si una versión necesita otras bibliotecas, usa el [instalador completo](instalar.md). Los modelos se gestionan desde **F2 → Tienda de modelos**. Si después de actualizar el dron deja de aparecer por Bluetooth, descarga el ZIP o el instalador completo de esa versión, instálalo encima (o extrae todo el ZIP) y reconecta: el aviso de actualización de la app no sustituye las DLL ni los recursos del paquete. En F3 quedan registrados los recuentos del escaneo BLE para diagnosticarlo.

En Mac con Apple Silicon y macOS 14 o posterior, la actualización es manual. Descarga el [ZIP para Mac de la versión 1.13.4](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip) o el de la [versión que quieras instalar](https://github.com/josete734/cometa/releases). Desconecta el equipo, cierra Cometa, descomprime el ZIP y sustituye `Cometa.app` en **Aplicaciones** o en `~/Applications`, donde la instalaste. Consulta la [guía de Mac](macos.md#instalación-en-mac). En Linux se compila desde el repositorio.

## 12. ¿Por qué la carpeta de datos se llama «cometa-rs»?

Por compatibilidad con las primeras versiones (0.1/0.2, cuando la app se llamaba Cometa RS), para no perder los datos ya guardados. El producto es **Cometa**, pero la configuración vive en `%LOCALAPPDATA%\cometa-rs` (Windows) o `~/.cometa-rs` (resto). Allí están `settings.json`, `perfiles.json`, las credenciales Wi-Fi del dron, `cometa.log` y `crash.log`. El mismo nombre aparece como `app_id` de la ventana.

Los **datos de vuelo** pueden ir a otra carpeta. En Mac, sin unidad extraíble ni ruta personalizada, comparten la carpeta de configuración. Consulta la pregunta 15.

## 13. ¿Dónde están los logs y el crash.log?

En la carpeta de configuración (pregunta 12):

- `cometa.log`: se rota a `cometa.log.1` al pasar de 5 MB.
- `crash.log`: lo escribe el gestor de pánicos (versión, hilo y backtrace). Pasa a `crash.log.1` a partir de 1 MB.

Ajustes › Atajos › Sesión › CARPETA DE LOGS la abre directamente. Cometa redacta claves, redes, seriales, rutas y coordenadas al escribir el log; el paquete de diagnóstico copiado o guardado incluye el resumen y el registro ya redactado.

## 14. ¿Cómo copio un diagnóstico para pedir ayuda?

- **Ajustes › Sistema › Acerca de › Copiar diagnóstico** genera un resumen de la versión, las fases de conexión y los contadores de la sesión.
- En **F3**, Copiar, Guardar y Enviar incluyen el mismo paquete redactado (resumen y registro técnico en inglés).
- **Enviar** muestra la vista previa y abre una incidencia de GitHub; el formulario lo envías tú. Si el paquete no cabe en la URL se guarda `cometa-diagnostic-*.txt` para adjuntarlo.

Indica también la fase y el mensaje de error sin datos personales. Revisa siempre la vista previa antes de publicar.

## 15. ¿Dónde se guardan vídeos, fotos y telemetría?

En la carpeta de datos de vuelo, elegida **una vez por proceso** con esta prioridad:

1. La clave `flights_dir_override` de `settings.json` (no hay control en la interfaz).
2. Variable `COMETA_FLIGHTS`.
3. Primera unidad extraíble disponible. En Windows, `<unidad>\cometa` en las unidades que el sistema marca como extraíbles. En Mac, `/Volumes/<unidad>/cometa`.
4. `Documentos\cometa-rs` (o `~/.cometa-rs`).

La carpeta puede contener `vuelo-*.hevc`, la copia MP4 sin recodificar, `foto-*.png`, `telemetria-*.csv`, `informe-*.md` y `avistamientos/`. También encontrarás `video-*/` para [grabación doble](field-preview.md#hud-y-grabación-doble), `missions/`, `reports/`, `ultima-posicion.json` y `posiciones-AAAA-MM-DD.csv` (posición del dron, cada segundo mientras se conoce). Con HDMI, REC guarda las dos versiones de vídeo y la pista de datos.

En **F4 → Misiones** puedes revisar fotos, avistamientos y recorridos con GPS y generar un PDF y un GeoJSON. En **Gráficas** puedes abrir un CSV y en **Reproductor** puedes ver el vídeo del vuelo.

### ¿Por qué me pide otro nombre al exportar?

En Cometa 1.13.4, [**Reproductor → Exportar**](flight-review.md#guardar-un-json-o-srt-nuevo) siempre crea un JSON o SRT nuevo. El archivo anterior se conserva aunque el sistema añada la extensión o confirmes la sustitución. Vuelve a pulsar **Exportar** y elige otro nombre. Los informes PDF y GeoJSON siguen igual.

Cambiar de vuelo descarta la selección pendiente del anterior, incluso si cierras Cometa inmediatamente después. Las escrituras iniciadas se completan antes de salir.

## 16. La pestaña VISIÓN dice «no disponible»

El instalador y el ZIP portátil de Windows y la aplicación de Mac incluyen ONNX Runtime. Los pesos se descargan por separado. Abre **F2 → Tienda de modelos** y busca por nombre o variante.

- **Falta un modelo.** Hay 21 pesos descargables para 11 modelos. Pulsa **Descargar** en la lista si el modelo tiene un solo peso o **Ver opciones** para elegir una variante. La duodécima ficha, BAMBI, requiere **Importar ONNX** con el archivo térmico correspondiente.
- **El archivo está dañado.** Pulsa **Verificar archivos** para revisar también los pesos inactivos. Abre el modelo y vuelve a descargar el peso que falló. Para BAMBI, importa de nuevo el archivo correcto.
- **Está verificado pero no funciona.** Pulsa **Probar** para comprobar el motor. La verificación comprueba la integridad del archivo y la prueba ejecuta el modelo en tu equipo.

En Windows, busca la carpeta `models` junto a `cometa.exe`. En Mac, abre **Finder → Ir → Ir a la carpeta…** e introduce `~/.cometa-rs/models`. Si definiste `COMETA_MODELS_DIR`, revisa esa ruta. Consulta [Visión](vision.md) para comprobar las bibliotecas y el proveedor de ejecución.

Elige YOLO26 para **Vigilancia**, Fire & Smoke para **Incendio** y DeepForest para **Censo**. **Este equipo** estima cómo funcionará cada variante. French Trees y European Birds analizan fotografías. Revisa las predicciones antes de interpretarlas. [Ejemplos de uso](field-preview.md#comprobación-de-visión).

## 17. ¿Cómo pruebo Cometa sin dron?

En Windows y Mac, elige **Volar en simulador** o pulsa **F9** desde el inicio. La [demo de campo](field-preview.md#presentación-sin-dron) empieza en vuelo estacionario y funciona sin conexión. **Esc** abre la pausa y **F9** permite salir. Los ejemplos de visión distinguen las anotaciones **GUÍA** de las detecciones del modelo.

En la release de Windows el ejecutable es de subsistema GUI: `--version`, `--selftest` y `--firefight` solo muestran salida si la rediriges, por ejemplo con `Start-Process -Wait -RedirectStandardOutput`.

## 18. ¿Autopilot pilota el dron?

No. **Sígueme**, **Vigilar** y **Buscar** solo mueven el dron del [simulador local](grafito-salida.md). Con equipo conectado, F10 muestra la información disponible y permite abrir Visión. El cambio de modo requiere una acción del usuario.

En **F10 → Misión → Ejemplo de recuento** abre un [recuento de ejemplo](grafito-salida.md#ensayar-una-regla-de-observación). Puedes comparar dos pistas, cambiar las preferencias y volver a la misión. Los datos son fijos y las preferencias duran una sesión. El DJI Neo sigue bajo control manual.

## 19. ¿Por qué la emisión no llega a mi servidor?

**F7 → Emisión** y **Mayús+E** abren un [ensayo local](grafito-salida.md#ensayar-la-salida-de-cámara). Prueba el ejemplo con el simulador activo. Solo se admiten destinos ficticios terminados en `.example`. La prueba verifica el formato de los datos. No abre conexiones RTMP ni RTMPS. Usa una clave ficticia. La grabación local **REC** es independiente.

La única publicación real es RTMP hacia `127.0.0.1`, con tu consentimiento ([EMISION.md](EMISION.md)): un destino público no se abre, así que no llegará a un servidor de internet. Si publicas en local, el vídeo se ajusta al tamaño de la emisión conservando la proporción, con bandas negras si hace falta, y las marcas de tiempo siguen el reloj. Los fotogramas que Cometa descarta (formato no válido, cola llena o cola ocupada) se cuentan en las métricas de la emisión con el motivo del último.

---

¿No encuentras tu caso? Revisa [uso.md](uso.md), el [CHANGELOG](../CHANGELOG.md) o abre una incidencia en el repositorio con el diagnóstico copiado.

## 20. ¿Cómo hago zoom con dos dedos?

En **F4 → Misiones → Mapa** o en el **Estudio de mapas** (**Mayús+M**), separa los dedos para acercarte y júntalos para alejarte. Si usas un trackpad, coloca primero el puntero sobre el mapa. En una pantalla táctil, inicia el gesto con los dos dedos dentro del mapa. [Ver el zoom en Cometa (GIF)](img/grafito/map-zoom.gif).

## 21. ¿Puedo ver mis vuelos desde el móvil?

Sí, de dos formas. En tu red, con el **panel web local**: actívalo en **F7 → Sistema → Panel web local**, elige **Red local** o **Tailscale** y escanea el código QR o escribe el código de 6 dígitos en el navegador del móvil. Y desde cualquier navegador, con **Cometapp Cloud** (opcional): activa **Panel en la nube**, entra con Google o GitHub y vincula este equipo; la app sube una copia de tus vuelos y puedes verlos en `app.cometapp.org`. Los dos paneles son de **solo lectura**: muestran historial con el mapa de todos los vuelos, vuelo con reproductor, gráficas y comparador, galería de fotos, vídeos y avistamientos y una cabina en vivo sin controles; no vuelan, no graban ni cambian ajustes. En el panel local, el tráfico de **Red local** va sin HTTPS: úsalo en una red de confianza o elige **Tailscale**. [Guía del panel local](PANEL-WEB.md) · [Guía de Cometapp Cloud](COMETAPP-CLOUD.md).
