# Guía de uso de la interfaz

Esta guía describe [Cometa 1.13.4](grafito.md). Las capturas proceden de la aplicación compilada. La [guía de campo](field-preview.md#guía-de-campo) incluye ejercicios para practicar sin dron. Consulta también el [registro](LOGS.md), los [modelos](MODELOS.md), el [ADS-B](ADSB.md), [ENAIRE](ENAIRE.md), la [emisión](EMISION.md) y el [panel web local](PANEL-WEB.md).

En algunos teclados de Mac hay que mantener pulsada **Fn** al usar las teclas de función. Cometa usa el idioma del sistema al arrancar. Si no está disponible, se abre en inglés. Puedes guardar otro idioma en **F7 → Sistema → Idioma** o al pie del menú **M**. Elige **Sistema** para volver a usar el idioma del dispositivo.

Cometa arranca en **SEGURO** y espera a que lo armes en cada sesión. La excepción es `--demo`, que simula una sesión sin dron.

## Anatomía de la pantalla

### Inicio

**Conectar dron** y **F1** abren el selector. Elige **DJI Neo** para Bluetooth y Wi-Fi, **BETAFPV** para el Micro TX y la capturadora, **Betaflight** para el banco USB de solo lectura o **MAVLink** para el puente configurado. El enlace se inicia al elegir. Con varios puertos posibles, selecciona el del equipo. **Volver** conserva la sesión abierta. **HUD**, junto a Autopilot, abre **Ajustes → Vídeo** y baja hasta el editor. **F8** sigue alternando Visor y Cabina. Consulta los [drones probados y el estado de cada integración](COMPATIBILITY.md). Un **RC-N3** enlazado al Neo lo oculta por Bluetooth y por la Wi-Fi del dron: apaga o desenlaza el mando y reinicia el aparato.

![Inicio de Cometa](img/grafito/inicio.webp)

### Barra superior

- El nombre **Cometa** sale del simulador y vuelve a Inicio. Durante una conexión activa abre Conexión sin cortar el enlace.
- La fuente identifica la sesión. En la demo verás **Simulador**. Pulsa la fuente para consultar el enlace y el reloj para abrir **Registro** (F3).
- **Autopilot** (F10) abre el ensayo local. Permite elegir entre tres maniobras y revisar la última en F4. El piloto conserva el control del DJI Neo.
- A la derecha aparecen la antigüedad de la telemetría y la carga. El voltaje se consulta sobre la batería. Las medidas ausentes se indican con una raya.
- **Menú** (M) abre las secciones. **Novedad** lleva a **Ajustes → Sistema** si hay una actualización disponible.

![Simulación en la cabina de Cometa con vídeo central y telemetría inferior](img/grafito/cabina.webp)

### Raíl izquierdo: VUELO

En el enlace Wi-Fi verás estos controles de arriba abajo.

| Control | Qué hace |
|---|---|
| **SEGURO / ARMADO** | Alterna el modo solo vídeo. Subtítulos: «toca para armar», «mandos activos», «sin enlace», «simulado». |
| **DESPEGAR** (Y · T) | Despega. Mientras vuelas se sustituye por el panel verde «En vuelo». |
| **Normal / Sport** | Cambia el modo. Tab hace lo mismo desde la cabina. |
| **VOLVER A CASA** (RTH) | Solo con botón en pantalla, sin tecla ni botón de mando. Pide confirmación («VOLVER Y ATERRIZAR»). |
| **Visión** | Activa la detección local e indica si está apagada, cargando, sin motor o con modelos activos. |
| **ATERRIZAR** (B · L) | Descenso con el acelerador al mínimo. |
| **ATERRIZAR YA** (MANTENER 1 s) | Aterrizaje forzado. Solo está activo con los motores en marcha. |

El raíl reparte las alturas según el espacio disponible: reduce botones y oculta el tiempo en ventanas pequeñas, sin scroll ni controles tapados. La fuente de control solo se muestra en tierra (en vuelo está bloqueada) y los dos botones de aterrizaje aparecen en vuelo, fijos abajo.

**DESPEGAR** comprueba el seguro, los mandos en neutro, la telemetría reciente, la batería y la calidad del enlace. Si falta el punto de retorno o el GPS es insuficiente, Cometa pide confirmación en pantalla en cada intento. Sin posición fiable no cuentes con el regreso automático ni con la geocerca de distancia.

**DJI Neo con teclado.** Elige **Teclado** como fuente de control en **Mando (F5)** o en la cabina (solo en tierra, en SEGURO y con 0,25 s de neutro). Un mando conectado y quieto no inhibe WASD/flechas; con **Mando** elegido, el teclado no se usa. Pulsa **T** con la ventana activa y las teclas de vuelo sueltas. Comprueba el aviso y confirma en pantalla o cancela con **Esc**. La tecla **T** por sí sola no inicia el despegue con teclado. El diálogo se cancela si la ventana pierde el foco. Si el teclado deja de estar disponible, la muestra caduca o se pulsa una dirección, se anulan los intentos de envío pendientes. Recuperar el foco o soltar las teclas no vuelve a autorizarlos. Si conectas o desconectas el mando antes de confirmar, vuelve a iniciar el prevuelo; con Teclado elegido, el mando no cuenta como fuente. El botón del mando requiere un origen fijado y GPS estable según los ajustes. El estado se vuelve a comprobar al enviar la solicitud y antes de cada reintento. El registro de envío local no acredita que el dron haya aceptado la orden.

**VOLVER A CASA** se niega con SEGURO puesto, sin enlace o sin punto de casa.

**ATERRIZAR YA** se dispara de tres formas, todas manteniendo 1 s: el botón en pantalla, la tecla F o el botón Vista del mando. Un anillo de progreso marca el avance; si sueltas el botón antes, aparece «Mantén ATERRIZAR YA 1 s · no probado en vuelo»; con la tecla F, «Mantén F 1 s para aterrizar ya»; con Vista no hay aviso en pantalla. Ni el aterrizaje forzado ni el descenso automático tienen validación en vuelo real (ver [primer-vuelo.md](primer-vuelo.md)).

### Raíl derecho: CÁMARA

Los controles disponibles dependen del enlace activo.

- **FOTO** (A · P).
- **Grabar** (X · R). Durante la grabación cambia a **Parar** y muestra el tiempo transcurrido.
- **Emitir** abre el [ensayo local RTMP y RTMPS](grafito-salida.md). La prueba de formato, el directo simulado y los cortes son independientes de REC. Usa datos ficticios.
- **GIMBAL +N°**: deslizador entre -90° y +10°, y botones **0°** y **−90°**; con el dron en tierra el gimbal no se mueve.

### Telemetría inferior

Junto al indicador de los sticks aparecen altitud, velocidad, velocidad vertical, distancia, rumbo y GPS. Una raya indica que falta la lectura. El punto cardinal se muestra junto a **RUMBO** y **GPS · HOME** indica que hay un punto de origen fijado.

### HUD sobre el vídeo

- Chip superior con `{alto}p · salud del enlace`, y un chip de estado: ATERRIZANDO, ATERR. FORZADO, VOLVIENDO o DESPEGANDO.
- Chip **REC mm:ss** parpadeante mientras grabas.
- **VISIÓN** indica el estado del motor de detección. Las cajas confirmadas llevan un signo **+**.
- Cinta de rumbo y horizonte artificial.
- Alertas de vuelo (batería, enlace, necesidad de neutro, rechazo de despegue), que se repintan incluso con el menú abierto.
- Placa de la capturadora HDMI con su fase (abriendo, esperando señal, en vivo, hueco, perdida o hay que elegir) y el formato negociado; sigue visible con ELRS y con el menú cerrado.
- Si el vídeo se detiene más de 1,5 s, una banda roja dice «Vídeo detenido · pulsa K para recuperarlo».

La tecla **H** y el interruptor «HUD sobre el vídeo» ocultan **solo** la cinta de rumbo y el horizonte de la cabina; los chips de REC, VISIÓN y enlace, y las alertas, siguen visibles. En la vista **F8** ocultan además el minimapa, la velocidad, la altitud, la resolución del vídeo, el chip de VISIÓN, el pie de información y la batería (salvo con un 30 % o menos). REC, el estado del enlace y las alertas siguen visibles.

![Visor del simulador con instrumentos de vuelo, minimapa y salida visible](img/grafito/visor.webp)

## El menú

Usa **M**, **Menú** o la tecla indicada para abrir una sección. La ayuda está en **Ajustes → Atajos** y **Ajustes → Sistema**.

| Grupo | Pestaña | Tecla |
|---|---|---|
| OPERAR | Conexión | F1 |
| OPERAR | Visión | F2 |
| REVISAR | Registro | F3 |
| REVISAR | Misiones (antes Replay) | F4 |
| CONTROLES | Mando | F5 |
| CONTROLES | Asistente | F6 |
| CONTROLES | Ajustes | F7 |
| CONTROLES | Autopilot · simulación | F10 |

La cabecera y **Cerrar** permanecen visibles mientras desplazas el contenido. Con el mando, usa la cruceta hacia arriba o abajo para cambiar de pestaña y hacia la izquierda para cerrar el menú.

### Conexión (F1)

![Pestaña Conexión](img/grafito/conexion.webp)

El selector distingue cuatro enlaces. En la demo verás una lista de comprobación simulada. Para establecer una conexión física, arranca Cometa sin `--demo`.

- **DJI Neo (Wi-Fi)**: la única verificada en campo. Botón principal **CONECTAR POR BLUETOOTH**, más DESCONECTAR, REEMPAREJAR y una lista de comprobación. Un bloque plegado «Conexión manual (Wi-Fi)» ofrece SSID y CLAVE y los botones **WI-FI + UDP** y **SOLO UDP**. El Wi-Fi gestionado valida SSID y BSSID contra las credenciales emparejadas; si faltaba la MAC, vuelve a emparejar por BLE. No da por buena una IP 192.168.2.x de otra red.
- **BETAFPV** agrupa la capturadora HDMI y el puerto serie CRSF. La radio y la imagen se comprueban por separado. [Límites del perfil Meteor75 Pro P1](field-preview.md#vídeo-y-mando-por-separado).
- **F1 → Betaflight** abre el banco USB de solo lectura. **F1 → MAVLink** ofrece telemetría y misiones por UDP en fase experimental. Ninguno de estos dos paneles habilita el pilotaje manual.

En **Ajustes › Enlaces** y en la ficha BETAFPV, Cometa busca puertos y capturadoras en segundo plano. Si hay varios puertos, selecciona el del módulo. Pulsa **Buscar** para actualizar la lista después de conectar un dispositivo.

En ELRS cada conexión arranca en **SEGURO**. El armado requiere confirmación, el mando físico, gas abajo del todo, los demás ejes centrados y telemetría reciente. Los motores pueden arrancar al armar. Comprueba este comportamiento en banco sin hélices antes de usar la nueva versión.

- Con el armado confirmado, centra ambas palancas. **Iniciar subida** habilita el gas manual desde el mínimo. Pulsar el botón por sí solo no aumenta el gas.
- La palanca hacia arriba aumenta el porcentaje y hacia abajo lo reduce. En el centro se conserva el último gas. El Meteor puede seguir subiendo o bajando con el mismo porcentaje. No se controla la altura.
- **Abajo del todo bloquea el gas al mínimo** de inmediato. También se conserva **Gas mínimo** (L/F) con control armado, enlace Live, gas mínimo y demás ejes centrados. Para regular de nuevo el gas hay que centrar las palancas y pulsar **Iniciar subida**.
- Si Betaflight confirma el desarmado, Cometa vuelve a **SEGURO**. Si falla el vídeo, comprueba el estado de la radio por separado. El visor HDMI puede tener retardo o perder la señal.

### Visión (F2)

![Tienda de modelos con buscador, variantes y opciones de descarga](img/grafito/vision.webp)

Detección en directo sobre el vídeo. Es experimental y está apagada por defecto. No interviene en el control de vuelo.

- Interruptor **Activar detección**.
- Elección del modo (Vigilancia, Censo, Incendio) y de los motores. Se pueden marcar varios a la vez.
- Vibración del mando al avistar (activada por defecto).
- **MARCAR AVISTAMIENTO**: guarda una foto del fotograma con las cajas y el GPS si lo hay.
- «Avanzado · umbral»: confianza mínima (0,25 por defecto, de 0,05 a 0,95).

En **F2 → Tienda de modelos** hay 12 fichas. De ellas, 11 ofrecen **21 pesos descargables**. BAMBI requiere un archivo ONNX local. Abrir la tienda o consultar una ficha no inicia la descarga. [Recorrer la tienda de modelos (GIF)](img/grafito/model-store.gif).

1. Busca por modelo o variante. Si solo tiene un peso, pulsa **Descargar** desde la lista. Si tiene varios, pulsa **Ver opciones**, elige una variante y selecciona **Descargar**.
2. Cometa comprueba el tamaño y el SHA-256 del archivo. Las conversiones a ONNX de MegaDetector V6 MIT y RF-DETR Medium las publica Cometa en GitHub. Los demás modelos descargables proceden de Hugging Face.
3. Pulsa **Verificar archivos** para comprobar los pesos instalados, incluidos los inactivos. Si una descarga está dañada, abre la ficha y vuelve a descargar la variante afectada. Para BAMBI, usa **Importar ONNX** con el archivo correspondiente.

Para YOLO26 puedes elegir entre cinco tamaños y precisión FP16 o FP32. **Este equipo** estima si la variante encaja con los recursos disponibles. Usa **Probar**, **Analizar foto** o **Fotograma**. Para vídeo, **Usar en directo** activa el detector y su modo. Prueba Fire & Smoke para humo y llamas o DeepForest para copas de árboles. European Birds clasifica fotografías de aves. Los ejemplos ilustran cada uso y las predicciones requieren revisión.

El instalador de Windows, el ZIP portátil y la aplicación de Mac incluyen ONNX Runtime para CPU. Los pesos se descargan por separado.

- **Windows** · Se guardan en `models` junto a `cometa.exe`. La aceleración por GPU mediante DirectML es opcional.
- **Mac** · Se guardan en `~/.cometa-rs/models`. Se conservan al sustituir `Cometa.app`.

La variable `COMETA_MODELS_DIR` permite elegir otra carpeta. Consulta [Visión](vision.md) y el [registro de modelos](MODELO-REGISTRO.md).

### Registro (F3)

Al pulsar una fila se abre el mensaje completo. El reloj de la cabina permite volver a esta sección.

**Control y avisos** reúne los cambios de control y los avisos sonoros recientes. En sesiones Neo puedes distinguir la fuente elegida (Mando o Teclado), el estado del envío local y la actividad del enlace; el diagnóstico incluye la referencia de altitud, el modo negociado de la capturadora y un resumen de red redactado. **Envío local** indica que el sistema aceptó el envío. La recepción y el movimiento del dron siguen sin confirmar. El vídeo puede seguir llegando aunque se detengan los envíos.

Si ves **Suelta las teclas de vuelo**, libera todas las teclas de dirección antes de una nueva pulsación. Así se descartan las teclas que quedaron mantenidas al abrir un menú, cambiar de ventana o desconectar un mando. Si oyes un pitido, consulta la causa y el estado del audio en F3. **Guardar** y **Copiar** conservan el paquete redactado (resumen y registro técnico en inglés) para estudiar la incidencia sin repetir la maniobra.

Selecciona el nivel mínimo y escribe una hora o parte del mensaje para acotar la lista. **Avisos** incluye también los errores. **Restablecer filtros** borra la búsqueda y devuelve el filtro a **Todos**.

**Copiar** y **Guardar** incluyen las fases y los contadores de sesión. El texto libre de los registros se queda en el equipo.

- **COPIAR**: al portapapeles.
- **GUARDAR**: un `.txt` de diagnóstico.
- **CARPETA**: abre la carpeta de configuración.
- **LIMPIAR**: vacía solo la vista.

### Misiones (F4)

En **Historial** puedes combinar palabras del nombre, la carpeta y la fuente de vídeo. Por ejemplo, si guardaste una misión de cámara exterior en la carpeta Alba, escribe `alba exterior`. Elige **Vídeo**, **Avistamientos** o **GPS** para acotar la lista. **Todos** conserva la búsqueda. Si no queda ninguna coincidencia, **Restablecer filtros** recupera la lista completa.

En **Misiones → Mapa** y en el **Estudio de mapas**, separa dos dedos para acercarte y júntalos para alejarte. En el trackpad, sitúa primero el puntero sobre la zona que te interesa. En una pantalla táctil, inicia el gesto con ambos dedos dentro del mapa. [Ver el zoom del mapa (GIF)](img/grafito/map-zoom.gif).

En **Mapa** se cambia la cartografía sobre la propia vista. Usa **Mayús + M** para abrir el estudio y **Esc** para volver al origen. **Reproductor**, **Gráficas** y la tabla comparten el instante seleccionado. [Ejercicio de revisión con el recorrido incluido](grafito-mapas.md).

**Historial** muestra fotos, estadísticas y avistamientos. Si hay posiciones GPS, **Mapa** permite seguir la ruta en pantalla HiDPI, descargar extractos vectoriales (hasta **Casa · z15** en zona visible) y hojas WMS en **1K/2K/4K/8K cosido** (JPEG/PNG, área estándar o zona visible) con progreso cancelable y exportación a **PNG/JPEG**. **Registro local de misiones** guarda las sesiones y genera `report.pdf` (con la hoja WMS más nítida o respaldo vectorial sin conexión) y `track.geojson`. [Consulta las capas y los datos guardados](field-preview.md#misiones-y-mapas-sin-conexión).

En **Mapas guardados** puedes exportar una hoja como PNG o JPEG. La vista previa se ajusta a la tarjeta gráfica y el archivo conserva la resolución original. Para abrirlo en un SIG, conserva juntos la imagen, su fichero de georreferencia (`.pgw` para PNG o `.jgw` para JPEG) y el `.prj`.

Descarga el [registro de ejemplo](examples/oaks.csv?raw=true) y ábrelo en **F4 → Misiones → Historial → Abrir CSV…**. En **Gráficas**, pulsa en el pico de **03:14**. Selecciona **Ver tabla** para inspeccionar la muestra más cercana. **Volver a gráficas** conserva el instante seleccionado. En ese instante se ven 26,8 m de altitud, 74 % de batería y 74 ms desde el último dato de telemetría. La latencia del vídeo es otra medida. Los tramos sin datos quedan en blanco.

![Gráficas en el minuto 3:14 de una sesión de 4:32](img/grafito/charts.webp)

Abre **Reproductor** para revisar el mismo instante. Si hay vídeo, alterna entre la imagen limpia y la grabación con instrumentos. En los huecos entre clips desaparece la imagen. Si falta la pista de tiempos, se indica que el ajuste es aproximado. El CSV de ejemplo solo incluye telemetría. Pulsa **Reproducir** para seguir la ruta y toca la imagen del recorrido para abrir **Mapa**. [Revisa un vuelo grabado](flight-review.md#revisar-un-vuelo-grabado) para comparar pistas, localizar lecturas ausentes y exportar SRT o JSON.

Para registrar el próximo vuelo, activa **Telemetría CSV** en **Ajustes › Vídeo**. Cuando la lista está vacía, **Configurar CSV** te lleva a esa categoría.

### Mando (F5)

![Diagnóstico del mando y asignación de los controles](img/grafito/mando.webp)

La asignación refleja el modo elegido y el enlace activo. En modo 1, el enlace Wi-Fi intercambia ambos sticks y CRSF intercambia los ejes verticales.

Muestra «Mando conectado · <nombre del mando>» o «Sin mando», la lista de mandos conectados cuando hay más de uno (**USAR ESTE** elige con cuál volar), el perfil del mando activo con **CONFIGURAR**, un bloque plegable de diagnóstico y la asignación de botones. Recuerda que en SEGURO los sticks no se envían. Avisa de que los botones traseros de la Legion Go (Y1 a Y3, M2, M3) y la rueda no llegan por XInput. En Windows avisa «MANDO MUDO» si los sticks se mueven por HID pero XInput llega a cero, y si Steam está abierto muestra un recuadro con **CERRAR STEAM**. Legion Space no se detecta.

### Ajustes (F7)

![Pestaña Ajustes](img/grafito/ajustes.webp)

**Buscar en todos los ajustes** acepta varias palabras en cualquier orden e ignora las tildes. Por ejemplo, `version diagnostico` encuentra **Acerca de**. Pulsa **Limpiar** para volver a la categoría anterior o elige otra para ir directamente a ella.

| Categoría | Contenido |
|---|---|
| **Vuelo** | Perfiles, ganancia, expo, zona muerta, modo de sticks e inversión de ejes |
| **Seguridad** | Batería, geocerca, GPS, modo seguro y posición del piloto |
| **Zonas UAS** | Capas oficiales de ENAIRE en el mapa y comprobación de posición |
| **Vídeo** | HUD, grabación, telemetría CSV y fuente de vídeo si se inició con `--demo` |
| **Práctica** | Simulador, controles y calidad gráfica |
| **Enlaces** | Puerto serie ELRS/CRSF y capturadora HDMI |
| **Atajos** | Teclado, cruceta y controles de sesión para salir o abrir la carpeta de registros |
| **Autopilot** | Misión, Voz y lenguaje, Visión y seguimiento, Memoria y Límites de la simulación |
| **Emisión** | Ensayo RTMPS o RTMP con servidor y clave ficticios |
| **Sistema** | Panel web local, panel en la nube, actualizaciones, Acerca de, diagnóstico, novedades y licencias |

Valores por defecto de **Seguridad** (los rangos son los que admite el menú):

| Ajuste | Por defecto | Rango |
|---|---|---|
| Batería: aterrizaje automático | 12 % | 5 a 40 % |
| Geocerca, altura | 60 m | 10 a 120 m |
| Geocerca, distancia | 60 m | 10 a 200 m |
| Despegue GPS, satélites | 12 | 0 a 20 (con menos de 6 satélites se pide confirmación sin GPS aunque el mínimo sea inferior) |
| Despegue GPS, estabilidad | 10 s | 0 a 120 s |
| Descender fuera de la geocerca | desactivado | |
| Modo seguro (solo vídeo) | activado al arrancar (salvo en `--demo`) | |

La geocerca solo **registra** el aviso salvo que actives «Descender fuera de la geocerca»; entonces inicia el descenso al superar el 120 % del límite.

**Posición del piloto** (también en **Seguridad**) usa un receptor GNSS NMEA por puerto serie, la ubicación de Windows como respaldo y, por último, una ubicación aproximada por internet (IP, dos proveedores, unos 5 km) si las demás no responden. El respaldo por IP se desactiva en la demo y las capturas. Muestra además la última posición del dron, con **Copiar coordenadas**. Mientras se conoce la posición del dron, Cometa sobrescribe `ultima-posicion.json` y añade una línea a `posiciones-AAAA-MM-DD.csv` en la carpeta de vuelos, cada segundo aproximadamente.

**Meteorología** (también en **Seguridad**) está apagada por defecto. Al activarla, Cometa consulta Open-Meteo con tu posición redondeada a dos decimales (~1 km) en dos peticiones separadas: `icon_eu` para viento a 10/80/120 m, dirección y racha a 10 m, y `ecmwf_ifs` para visibilidad y cielo. Nunca usa `best_match` ni otro modelo fuera del dominio de ICON-EU. Guarda la última consulta en `weather.json`, distingue datos frescos (<15 min), antiguos (15–60 min), caducados (>60 min) y sin datos, y muestra dos líneas en el raíl. Con Neo, avisa a 5 m/s de viento medio o 6 m/s de racha y marca el límite a 8 m/s; un segundo interruptor, también apagado por defecto, bloquea el despegue solo con datos frescos en el límite. Batería, enlace y GPS tienen prioridad. El viento se muestra como información: no es permiso ni orden de vuelo. En la demo se usa el viento del simulador sin red. Atribución: *Weather data by Open-Meteo.com*. El límite de 8 m/s se aplica al viento medio sostenido en Neo; una racha de 8 m/s sin media ≥ 8 m/s queda en aviso. El uso gratuito de Open-Meteo es no comercial (datos CC BY 4.0; servidor AGPL-3). Para uso comercial, guarda tu clave en `weather.key` dentro de la carpeta de datos, con permisos privados; Cometa no la muestra ni la incluye en ajustes, diagnóstico, errores o registros.


En **F7 → Zonas UAS**, descarga o actualiza las zonas geográficas oficiales de ENAIRE (AIP UAS: aeronáuticas, entorno urbano e infraestructuras). Activa la capa y sus categorías; en el mapa de Misiones y en el Estudio de mapas aparecen con su color, nombres al acercarte y una tarjeta al pasar el cursor con tipo, límites y contacto. La página comprueba tu posición y la del dron frente a las zonas cargadas. **Mi ubicación**, en ambos mapas, centra la vista en la posición del piloto o, si no la hay, en el dron, el despegue o la última posición conocida. La capa es orientativa y no sustituye al visor oficial de ENAIRE ni a la normativa vigente.

**Vídeo y grabación** incluye el editor del HUD. Elige Minimalista, Instrumental o Cinemático, arrastra los indicadores o enfócalos con Tab y muévelos con las flechas. Mantén Mayús para afinar la posición. Comprueba el resultado en **F8**. También puedes configurar el recorte, el render, la grabación y los registros de red y telemetría CSV de los enlaces compatibles.

En **F7 → Sistema → Actualizaciones**, pulsa **Buscar**. **Buscar al arrancar** está activo por defecto. GitHub recibe tu IP durante la consulta. La app omite la comprobación al arrancar con `--demo`.

- **Windows** · Para actualizar el ejecutable y reiniciar, termina la sesión y desconecta. Si el botón sigue desactivado, revisa el aviso sobre grabación, vídeo externo, banco USB o demo. Las bibliotecas y los modelos se conservan. Si la nueva versión necesita otras bibliotecas, utiliza el [instalador completo](instalar.md).
- **Mac** · La [actualización es manual](macos.md#instalación-en-mac). Cierra Cometa, descomprime el ZIP de la nueva versión y sustituye `Cometa.app` en la misma carpeta.

**Acerca de** muestra versión y entorno, y ofrece **COPIAR DIAGNÓSTICO**, **CARPETA DE DATOS**, las novedades de cada versión y las licencias, todo sin conexión.

**Panel web local** está apagado por defecto. Al activarlo en **F7 → Sistema → Panel web local**, Cometa escucha en `127.0.0.1:8090` (puerto configurable) y permite consultar el historial (con el mapa de todos los recorridos), el vuelo (reproductor, gráficas, comparador de dos misiones y archivos), la **galería** de vídeos, fotos y avistamientos, y la **cabina en vivo** de solo lectura desde un navegador. Es **solo lectura**: no vuela, no graba ni cambia ajustes y no escribe en la carpeta de vuelos. El alcance **Red local** o **Tailscale** es opt-in y pide un código de 6 dígitos o el QR para emparejar cada dispositivo; los emparejados se pueden revocar en la misma pantalla y la sesión caduca a los 30 días. La interfaz web está en español. [Guía del panel web](PANEL-WEB.md).

**Panel en la nube** (Cometapp Cloud, opcional): en **F7 → Sistema → Panel en la nube**, activa la sincronización, pulsa **Crear cuenta o iniciar sesión** y autoriza el equipo con el código en `app.cometapp.org` usando Google o GitHub. La app sincroniza copias de los vuelos y puede compartir la cabina en vivo en modo de lectura. Puedes elegir si incluye vídeos MP4, fotos y avistamientos, sincronizar a mano o desvincular el equipo. La copia local no se toca y la nube no permite volar ni cambiar ajustes. [Guía de Cometapp Cloud](COMETAPP-CLOUD.md).

### Ensayos de Autopilot y emisión

Abre **F10 → Misión** sin equipo conectado. Elige **Sígueme**, **Vigilar** o **Buscar**, revisa el mapa y pulsa **Preparar simulación**. Confirma en el visor. Para interrumpir, pulsa **Tomar control** o Espacio. Prueba también **Simular pérdida → Ver qué pasó**. F4 permite volver a la repetición y F9 borra la traza al salir. En **Vigilar**, F4 permite volver al cruce simulado. En **Buscar → Ajustar zona**, arrastra el punto blanco o usa los botones de ancho y fondo. F4 muestra las franjas pendientes y permite reutilizar las dimensiones para el siguiente ensayo. **Borrar repetición** pide confirmación y conserva tus vuelos guardados. Consulta la [guía de práctica con capturas](grafito-salida.md).

En **F10 → Misión → Ejemplo de recuento**, abre **Revisar el cruce de ejemplo** para comparar un vehículo contado y otro descartado. Los datos son fijos y las preferencias solo se conservan durante esta sesión. El ejercicio mantiene el control manual del DJI Neo.

En la demo, abre **F7 → Emisión** o pulsa **Mayús + E**. Elige el ejemplo, comprueba los datos ficticios, inicia el ensayo y prueba la reconexión. La app no publica vídeo. Al finalizar, REC conserva su estado. [Guía de ambos ensayos](grafito-salida.md).

### Asistente (F6)

![Selección de proveedor local y servicios externos del Asistente](img/grafito/asistente.webp)

Chat de texto, «copiloto de sesión: informa, nunca vuela». **No tiene herramientas y no puede actuar sobre el vuelo.**

- Proveedores: OpenAI, Anthropic, Ollama (local, sin clave), QDivZero y NaN builders. Hasta que configures uno, la pestaña muestra el formulario de configuración. El modelo se elige de la lista que devuelve el proveedor (botón RECARGAR) o se escribe a mano; no hay modelo por defecto.
- **Datos para el proveedor** permite revisar qué se enviará. Con un servicio externo, el contexto del vuelo, los informes y el historial están desactivados inicialmente. Puedes incluir por separado la telemetría y la posición aproximada, el último informe y los diez avistamientos recientes, o el historial. La vista previa refleja el instante de la consulta. La app rechaza cifras demasiado precisas antes del envío. Ollama en localhost procesa el contexto en tu equipo.
- La app guarda la clave en `keys/<proveedor>.key` con DPAPI en Windows y permisos 0600 en macOS. El archivo tiene prioridad sobre la variable de entorno.
- **ENVIAR** (Enter) inicia la respuesta en streaming. **PARAR** la interrumpe. **LIMPIAR CHAT** borra la conversación y desactiva las opciones de compartir. Al cambiar de proveedor, revisa de nuevo qué datos quieres incluir.
- Si una pregunta contiene coordenadas precisas, el historial que se prepara para un proveedor externo excluye también la respuesta correspondiente.

## Atajos de teclado

La tabla corresponde al enlace Wi-Fi. En ELRS, revisa **Ajustes › Atajos** para ver las acciones de esa sesión.

| Tecla | Acción |
|---|---|
| T | DESPEGAR |
| L | ATERRIZAR |
| F (mantener 1 s) | ATERRIZAR YA |
| R | Grabar / Parar |
| P | FOTO |
| K | Pedir un fotograma clave (recupera el vídeo detenido) |
| H | Ocultar o mostrar cinta de rumbo y horizonte; en F8, también el minimapa y los demás indicadores |
| M | Abrir o cerrar el menú |
| Mayús+M | Abrir o cerrar el Estudio de mapas |
| Tab | Alternar NORMAL / SPORT |
| F8 | Visor / Cabina: ampliar el vídeo con HUD configurable o volver a la cabina |
| F9 | Entrar o salir de la demo de campo |
| F11 | Pantalla completa (Windows arranca así) |
| F1…F7 | Abrir el menú en esa pestaña |
| F10 | Abrir Autopilot |
| Mayús + E | Abrir el ensayo de emisión |
| Esc | Vuelve un paso: cierra el diálogo, el menú o la imagen sola (F8). Sin nada abierto, en el simulador abre la pausa, en tierra abre el menú y en vuelo pregunta antes de salir. Nunca cierra Cometa por sí sola |

Con un diálogo de confirmación abierto se ignoran T, L, R, P, K, H, M y F1…F7; F (mantener 1 s) y Tab siguen funcionando.

Con **Teclado** elegido, **W/S** y **A/D** actúan sobre los ejes vertical y horizontal del stick izquierdo aunque haya un mando conectado. Las **flechas** corresponden al derecho y **Q/E** al gimbal. El despegue con teclado está disponible para el DJI Neo y requiere confirmación en pantalla; con Teclado, los botones Y/B/Vista del mando no despegan ni aterrizan. En **Ajustes › Atajos** se distinguen los controles de teclado de la navegación con la cruceta.

## Mando

Asignación para un mando XInput en Modo 2. El Modo 1 se elige en Ajustes. La asignación se probó en una Legion Go en versiones anteriores. Falta repetir la prueba con un mando físico en esta versión de Cometa.

| Control | Acción |
|---|---|
| Stick izquierdo | Acelerador (arriba/abajo) y guiñada |
| Stick derecho | Cabeceo (arriba/abajo) y alabeo |
| LT / LB | Gimbal hacia abajo |
| RT / RB | Gimbal hacia arriba |
| L3 / R3 (clic de stick, «rueda» en la Legion) | Gimbal; tiene prioridad sobre los gatillos |
| Y | DESPEGAR (no despega sin GPS) |
| B | ATERRIZAR |
| Vista / Back (mantener 1 s) | ATERRIZAR YA |
| Menú / Start | Alternar SPORT |
| A | FOTO |
| X | Grabar / Parar |
| Cruceta arriba/abajo (con el menú abierto) | Cambiar de pestaña |
| Cruceta izquierda (con el menú abierto) | Cerrar el menú |

A y X se ignoran con el menú abierto. Al conectar o reconectar el mando, al cambiar de mando o tras quitar SEGURO, los controles esperan 0,25 s con los sticks centrados y sin botones pulsados antes de activarse. Si el mando se desconecta, los sticks pasan a neutro y salta el aviso «¡MANDO DESCONECTADO!» sin cambiar de fuente. Si quieres pasar a teclado, elige **Teclado** en tierra, en SEGURO y con 0,25 s de neutro.

### Otros mandos y radios

Un mando que Cometa no reconoce, o una radio EdgeTX o Radiomaster en modo joystick por USB, se configura una vez en **Mando** (F5) con **CONFIGURAR**. El asistente pide mover los dos sticks hasta los topes, empujar cada stick en la dirección que indica y pulsar el botón o mover el interruptor de cada acción: despegar, aterrizar, aterrizar ya, sport, foto, vídeo y gimbal (las acciones se pueden omitir; los cuatro ejes no). Al final muestra la lectura en vivo para probarla antes de **GUARDAR**. El perfil se guarda por mando en `mandos.json`, junto a los ajustes. Con un perfil propio, la cruceta no navega por el menú.

- Si el gas de la radio no tiene muelle, el centro queda a media carrera: ahí el dron mantiene la altura. Al conectar la radio, Cometa no sabe dónde está ese gas hasta que se mueve, así que hasta entonces la trata como si no hubiera mando («Mueve los sticks» en **Mando**).
- Con un dron conectado no se puede configurar ni borrar un perfil ni cambiar de mando con **USAR ESTE**, porque los sticks cambiarían de golpe.
- **BORRAR PERFIL** vuelve a la asignación estándar del mando.

## Grabar y hacer fotos

- **REC** (botón, tecla R o botón X del mando) graba el flujo HEVC original en `vuelo-<fecha>-<hora>.hevc` en los enlaces compatibles. Si el nombre ya está ocupado, se añade un sufijo como `-1` para separar las grabaciones. En **F7 → Vídeo** puedes activar la [grabación doble](flight-review.md#revisar-un-vuelo-grabado) antes de empezar.
- Al parar, el vídeo se convierte a `.mp4` sin recodificar y el `.hevc` se conserva. Si paras con los motores en marcha, la conversión se difiere hasta aterrizar o cerrar («Grabación detenida · MP4 al aterrizar»). Para el MP4 se asumen 30 fps.
- **FOTO** (botón, P o A) guarda un PNG `foto-<fecha>-<hora>-<ms>.png` (p. ej. `foto-20261211-153012-481.png`). Si no consigue el fotograma nativo, usa el de pantalla y lo avisa.
- Con una capturadora HDMI, **FOTO** guarda la imagen y **REC** inicia la [grabación doble](field-preview.md#hud-y-grabación-doble). Los MP4 limpio y con HUD comparten los tiempos de `timeline.jsonl`. La captura v2 rechaza 4K y YUYV422 1080p sin comprimir, pide NV12 en macOS y MJPEG en Windows, limita la grabación a 30 fps, mantiene el MP4 abierto durante un hueco breve con una fila `gap` en la cronología sin repetir el fotograma anterior, avisa si quedan menos de 1,9 GB libres y cierra el hilo en 2 s como máximo. Con sesión Neo y capturadora a la vez hay PiP de doble fuente: una imagen principal completa y una secundaria de hasta 426×240, sin horizonte ni altitud; **V** o un toque en el recuadro intercambian cuál se ve grande sin cambiar la fuente de la grabación, foto, Visión ni HUD. Al pausar Visión el recuadro se oculta tras 400 ms sin alterar el mando; en demo o con una sola fuente no hay PiP. El arnés puede escribir `pipeline-p95.json` y deja `approved_on_legion` en falso: sin esa medición en la Legion Go el PiP no está autorizado para vuelo. En la demo REC solo simula el estado.

## Perfiles de vuelo

En **Ajustes › Vuelo › Perfiles de vuelo** hay tres perfiles predefinidos (se pueden sobrescribir guardando con el mismo nombre):

| Perfil | Ganancia / expo | Batería | Geocerca | Aterrizaje por geocerca |
|---|---|---|---|---|
| primer-vuelo | 0,35 / 0,2 | 20 % | 30 m de altura y 30 m de distancia | sí |
| fauna | 0,5 / 0,3 | 20 % | 60 m / 60 m | sí |
| bosque | 0,5 / 0,3 | 25 % | 100 m / 100 m | no |

Puedes guardar los ajustes actuales como perfil propio (hasta 8; al pasar de 8 se descarta el más antiguo, y uno con el mismo nombre lo reemplaza). Un perfil propio con el nombre de uno predefinido lo sobrescribe (sigue apareciendo con ese nombre). `fauna` activa la detección (Visión); los otros dos la dejan apagada. Los perfiles también cambian la zona muerta (primer-vuelo 12 %, fauna y bosque 10 %). Se guardan en `perfiles.json`.

## Modo demo

Pulsa **Volar en simulador** o **F9** sin dron ni capturadora. La demo empieza en vuelo estacionario con la batería al 100 %. Usa las palancas o **WASD** y las flechas para moverte. Pulsa **B** para aterrizar.

La escena combina la ortofoto PNOA de una dehesa al norte de Madrid, el relieve del IGN y árboles en 3D. Funciona sin internet. En **F7 → Práctica** puedes cambiar el perfil del simulador, el ángulo de cámara y la calidad gráfica.

La demo simula inercia, viento y consumo de batería. Usa los ajustes de batería, geocerca, vuelta a casa y mandos que ya tenías. Los cambios durante la práctica solo duran esa sesión, salvo el idioma.

**Esc**, la cruceta ↑ o el botón **Pausa** abren el menú de pausa. Puedes continuar, reiniciar, empezar en tierra, ver ejemplos de visión o salir. **F9** también cierra la demo.

En **Conexión › Modo demo** puedes cambiar a los capítulos **Bosque**, **Fauna** e **Incendio** de los ejemplos de visión, reproducir tu propio archivo (**ELEGIR VÍDEO…**) o volver a la cámara del simulador (**SIMULADOR**). Sobre los clips de ejemplo se ocultan los instrumentos de vuelo. Con un vídeo puedes pausar y saltar de capítulo, y las marcas **GUÍA** desaparecen al activar Visión. En **F8** la demo muestra **ATERRIZAR** y **Salir de la demo**. Consulta la [guía de la demo](field-preview.md#presentación-sin-dron).

En el ejercicio manual, la barra de la cabina indica el progreso de las tres etapas. Mantén cada posición durante tres segundos. En el menú de práctica puedes cancelar el ejercicio o volver a empezar.

## Informe de vuelo

Al detener cada sesión con el Neo, Cometa escribe `informe-<fecha>-<hora>.md` en la carpeta de vuelos. Contiene fecha, duración de la sesión, vuelos, tiempo en el aire, altitud y distancia máximas, velocidad máxima, batería final, estadísticas de enlace y de vídeo, e incidencias (líneas de aviso o error del registro). La fecha es la del final de la sesión. El último informe se pasa al Asistente como contexto.

## Datos en una unidad extraíble

Los vídeos, fotos, CSV, capturas de red, informes, avistamientos, posiciones (`ultima-posicion.json` y `posiciones-AAAA-MM-DD.csv`) y las carpetas `video-*/` (grabación doble), `missions/` y `reports/` van a la **carpeta de vuelos**, elegida **una sola vez** al arrancar con esta prioridad:

1. La clave `flights_dir_override` de settings.json (no hay control en la interfaz).
2. La variable de entorno `COMETA_FLIGHTS`.
3. La primera unidad extraíble detectada (`<unidad>\cometa` en Windows).
4. `Documentos\cometa-rs` en Windows (`~/.cometa-rs` en el resto). En macOS la unidad extraíble se usa como `/Volumes/<unidad>/cometa`.

En Windows solo cuentan las unidades que el sistema marca como extraíbles: un disco USB marcado como fijo cae en la carpeta local. Al arrancar, el registro anota dónde guarda los datos. Los avistamientos van a `avistamientos/<fecha_hora>/`. Se guardan solos con la detección activa o a mano con MARCAR AVISTAMIENTO (que funciona con la detección apagada). La carpeta de la sesión se crea al arrancar y se borra al cerrar si no tiene ninguno.

La configuración (ajustes, credenciales, registros) vive aparte, en `%LOCALAPPDATA%\cometa-rs` (`~/.cometa-rs` fuera de Windows).

## Más información

- [primer-vuelo.md](primer-vuelo.md): checklist y procedimiento del primer vuelo.
- [vision.md](vision.md): detección y modelos.
- [DRIVERS.md](DRIVERS.md): ELRS y el resto de drivers.
- [FAQ.md](FAQ.md): preguntas frecuentes.
- [CHANGELOG.md](../CHANGELOG.md): novedades de cada versión.
