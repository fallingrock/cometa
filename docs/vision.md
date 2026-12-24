# Visión

Cometa busca personas, animales, vehículos, copas de árbol, humo o fuego sobre el vídeo del dron o de una capturadora HDMI. El análisis se hace en tu equipo. Es experimental y empieza apagado. **Informa, no manda nada al dron.**

El catálogo, los tamaños y las licencias están en el [registro de modelos](MODELO-REGISTRO.md). [English](#english-quick-start).

## Primera vez

Los pesos no vienen con Cometa: descargas el modelo una vez y después analiza sin conexión.

1. Abre **Visión** en la barra lateral (**F2**) y ve a **Modelos**.
2. Elige **Fauna y entorno · YOLO26n · RGB** (unos 5 MB). Es el primero que conviene probar.
3. Pulsa **Descargar**. Puedes cancelar mientras baja.
4. Pulsa **Usar**. Cometa enciende Visión con ese modelo y vuelve a **En directo**.

![Lista de modelos de Visión a la izquierda y la ficha del modelo elegido a la derecha](img/app/models-es.webp)

## En directo

Sobre el vídeo salen las cajas. Debajo ves cuántas cosas hay de cada tipo, si están confirmadas y cuántas **imágenes por segundo** se analizan. A la derecha:

| Control | Qué hace | Al principio |
|---|---|---|
| Interruptor **Visión** | Enciende o apaga el análisis | apagada |
| **Qué buscar** | **Vigilancia**, **Censo** o **Incendio** | Vigilancia |
| **Confianza mínima** | De 5 % a 95 %, en pasos de 5. Más baja: más cajas y más errores | 25 % |
| **Modelos en uso** | Con varios compatibles, activa o quita cada uno. Las cajas se suman y cada modelo analiza menos imágenes | según lo descargado |
| **Tarjeta gráfica** | Solo en Windows: descarga, prueba o quita la pieza con la que la visión usa la gráfica. [Cómo va](instalar.md#visión-con-la-tarjeta-gráfica-en-windows) | sin descargar |
| **Aviso sonoro** | Suena al ver algo nuevo. Los sonidos generales se ajustan en **Ajustes › Seguridad** | activado |
| **Vibrar el mando** | Vibra al ver algo nuevo, si el mando puede | activado |
| **Marcar avistamiento** | Guarda la foto del momento con las cajas | necesita vídeo real |

- **Vigilancia**: YOLO26, MegaDetector V6 MIT, RF-DETR Medium, UWyo (fauna de Norteamérica) o BAMBI (solo cámara térmica).
- **Censo**: DeepForest, para posibles copas vistas desde arriba.
- **Incendio**: Fire & Smoke, Wildfire Smoke, FireSmockDetect (humo) o Thermal Fire (solo cámara térmica). Puede no ver un fuego. No sustituye a un sistema contra incendios.

Si la pantalla dice:

- **Falta un modelo**: pulsa **Ver el modelo recomendado** y descárgalo.
- **Sin vídeo**: conecta el dron o la capturadora con **Ir a Conexión**, o prueba con **Ver ejemplos en el simulador**.
- **El motor de visión ha fallado**: Cometa lo intenta de nuevo. El vuelo y el vídeo siguen funcionando. Si no carga el motor, reinstala Cometa; si falla un modelo, compruébalo en **Modelos**.

## Modelos

La lista se filtra por **Instalados**, **Para el vídeo en directo**, **Solo para fotos** o por tema. La ficha dice para qué sirve el modelo y para qué no, qué reconoce, su licencia y de dónde sale.

| Botón | Qué hace |
|---|---|
| **Descargar** | Baja la variante elegida. Las más grandes suelen acertar más y van más lentas |
| **Usar esta variante** | Cambia a otra variante ya descargada |
| **Usar** / **Ver en directo** | Pone el detector en el vídeo |
| **Probar con una foto** | Analiza un JPG o PNG tuyo |
| **Medir la velocidad** | 30 pasadas en tu equipo sobre el vídeo o la imagen de ejemplo |
| **Comprobar el archivo** | Vuelve a verificar ese modelo |
| **Buscar actualización** | Mira si hay una revisión nueva de la variante elegida |
| **Quitar** | Borra el archivo de tu equipo |
| **Importar un modelo ONNX** | Añade un archivo que ya tengas. Solo admite [los que Cometa reconoce](MODELO-REGISTRO.md#importaciones-y-compatibilidad-con-versiones-anteriores) |

- Descargar otra variante no cambia la que está elegida.
- Con un dron conectado no se pueden cambiar archivos, probar ni medir. Sí puedes elegir entre los que ya tienes en **En directo**. El simulador no lo impide.
- Si sale **El archivo está dañado o no es el publicado**, pulsa **Descargar de nuevo** (con BAMBI, impórtalo otra vez).
- **BAMBI** no se descarga: importa el ONNX térmico. Ni BAMBI ni Thermal Fire sirven con una imagen de color.
- Los clasificadores de **Aves europeas** y **Especies de árboles** solo trabajan con fotos. Miran el centro de la imagen y proponen hasta tres nombres, aunque la especie no esté en su lista. Centra el ave o el árbol.

Para ver el resultado de **Medir la velocidad**: **Sigue el vídeo en directo** (casi todas las pasadas por debajo de unos 83 ms), **Va lento para el directo** (por debajo de 500 ms) o **Para fotos, no para el directo**. No mide aciertos, ni la captura y la decodificación del vídeo real.

## Cómo se confirma lo que ve

Una caja no es una certeza. La marca **+** dice que se ha visto varias veces; **?** marca un humo sin confirmar. Las dos pueden equivocarse.

1. Se analiza la imagen más reciente, con un objetivo de 12 por segundo (4 en **Ahorro**, o al contar copas en **Equilibrado**). Una imagen congelada no suma, y los resultados que llegan más de 500 ms tarde se descartan.
2. Hacen falta **3 votos en las últimas 5 inferencias** para confirmar. La pista se cierra tras 8 s sin voto. Si reaparece antes, no avisa otra vez.
3. Con GPS, un encuentro nuevo a 15 m o menos y 90 s o menos de uno cerrado se junta con él.
4. Al confirmar, Cometa avisa y guarda la foto. Si no puede guardar, también avisa.

Con el humo se pide más. Un voto necesita 0,60 de confianza (0,68 en FireSmockDetect) o, por debajo, una mancha clara, poco saturada y de bordes suaves dentro de la caja. Una caja que no llega no abre una pista ni hace sonar el aviso. El filtro puede perder humo oscuro, pequeño o tenue y aceptar nubes o niebla.

## Dónde se guarda

Los avistamientos van a la carpeta de vuelos ([dónde está](uso.md)):

```
<carpeta de vuelos>/avistamientos/<AAAA-MM-DD_HHMMSS>/
    001.png        foto con las cajas (ámbar: automático; blanco: a mano)
    001-mini.png   miniatura
    001.json       fecha, posición, altura, confianza, umbral, origen, modelo, tamaño y cajas
```

- La posición es la del dron o la cámara, no la de lo que se ve. Sin posición válida, `lat` y `lon` quedan a `null`.
- `model` enumera los detectores activos, separados por `+`; en las marcas a mano pone `Manual`.
- Se revisan en **Vuelos**, con el filtro **Avistamientos** ([revisar un vuelo](flight-review.md)).
- Si preguntas al [asistente](VOZ.md) con un proveedor de IA y dejas marcado **Tus vuelos**, recibe un resumen de hasta 10 avistamientos desde que abriste Cometa, con las coordenadas a tres decimales. Las fotos no se le envían.

## Ensayo local con el vídeo incluido

En diciembre de 2026, con una versión anterior, cuatro modelos (YOLO26n, Fire & Smoke, FireSmockDetect y Wildfire Smoke) analizaron por separado el vídeo incluido de 30 s en un Mac (CPU) y en una Legion Go (DirectML). **El mismo vídeo sirvió para ajustar el filtro: no mide la precisión en vuelo.**

- YOLO26n confirmó al bisonte en 117 de sus 120 imágenes y lo contó una sola vez.
- Los tres modelos de humo confirmaron el humo, y Fire & Smoke también las llamas. Wildfire Smoke tardó unos 3 s en confirmar.
- Los falsos avisos fuera de escena bajaron con el ajuste de 6 a 0 en el Mac y de 7 a 0 en la Legion Go. Siguen saliendo cajas provisionales que no llegan a confirmarse.

Para repetir la [prueba de vídeo](../crates/core/tests/vision_field.rs) se necesita FFmpeg en el PATH, ONNX Runtime y los cuatro archivos exactos de [models/manifest.json](../models/manifest.json). El ensayo verifica los SHA-256 antes de cargar cada uno. No descarga modelos ni utiliza credenciales.

```sh
COMETA_QA_MODELS="/ruta/a/los/cuatro/pesos" ORT_DYLIB_PATH="/ruta/a/la/biblioteca/onnxruntime" \
  cargo test --release --locked -p cometa-core --test integration vision_field:: -- --ignored --nocapture
```

## Ejemplos en el simulador

En el simulador, abre la **Pausa** (**Esc**) y pulsa **Ejemplos de visión**. Hay tres capítulos: **Bosque**, **Fauna** e **Incendio**. Las cajas que dicen **Guía** están puestas a mano y se ocultan al encender Visión. Las demás las calcula el modelo en ese momento. El simulador no guarda avistamientos ni vibra por ellos.

## Carpetas y motor

| Qué | Dónde |
|---|---|
| Modelos | `models/` junto al ejecutable; en la app de macOS, en la carpeta de datos de Cometa. Se cambia con `COMETA_MODELS_DIR` |
| ONNX Runtime | Incluido en la instalación. Se puede indicar otro con `ORT_DYLIB_PATH` |

El motor intenta usar la GPU, con DirectML en Windows y CoreML en Mac, y, si no puede, la CPU. En Windows, DirectML [se descarga desde Cometa](instalar.md#visión-con-la-tarjeta-gráfica-en-windows); hasta entonces analiza la CPU. La ficha y **Modelos en uso** dicen cuál está usando. El [formato del modelo y del manifiesto](MODELO-REGISTRO.md#añade-tu-modelo) está en el registro.

## English: quick start

Vision looks for people, animals, vehicles, tree crowns, smoke or fire on the drone or HDMI capture video. It runs on your computer, it is experimental, it starts off and it never sends commands to the drone.

![Model list on the left and the card of the chosen model on the right](img/app/models-en.webp)

1. Open **Vision** in the side bar (**F2**) and go to **Models**. No weights ship with Cometa.
2. Pick **Wildlife and surroundings · YOLO26n · RGB** (about 5 MB) and press **Download**.
3. Press **Use**. Cometa turns Vision on with that model.

**Check the file** verifies a model again. **Try with a photo** runs it on your own picture, **Time the speed** measures it on your computer, and **Import an ONNX model** takes a file Cometa recognises. With a drone connected, files cannot be changed. A box is not a certainty: check every prediction. The two converted models are described in [model exports](model-exports.md).
