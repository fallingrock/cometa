# Registro de modelos

**Cometa 1.4.0** ofrece **13 fichas** en **F2 → Tienda de modelos**. Hay 12 familias con descarga y un total de **23 variantes**. BAMBI requiere una importación local. La detección comienza apagada. Para elegir una variante y probarla, consulta la [guía de Visión](vision.md).

## Catálogo y procedencia

El [manifiesto](../models/manifest.json) contiene 17 entradas, 13 con SHA-256. Las cuatro restantes son fichas antiguas sin pesos de referencia. M1 admite un archivo externo compatible. M2, M3 y M4 declaran formatos que el motor actual no admite. Estas cuatro entradas no aparecen en una tienda recién instalada.

La [lista de descargas](../crates/core/src/detect/library/weights.rs) define las variantes de cada ficha. Los instaladores se distribuyen sin pesos. Cometa comprueba el archivo antes de instalarlo.

| Procedencia | Familias | Variantes descargables | Cómo se elige el archivo |
|---|---:|---:|---|
| Hugging Face | 10 | 21 | Al pulsar **Descargar** o **Buscar actualización**, se consulta la revisión actual del repositorio y se fija esa revisión para la transferencia. |
| [Paquete de Cometa en GitHub](https://github.com/josete734/cometa/releases/tag/models-2026.12.1) | 2 | 2 | El ejecutable fija la versión, el tamaño y el SHA-256 de cada conversión ONNX. |
| **ONNX local** | 1 | 0 | BAMBI solo acepta el archivo térmico de referencia mediante **Importar ONNX**. |

### Vídeo y foto

La columna de entrada indica el lado del tensor cuadrado en píxeles. En los detectores, el umbral del manifiesto se utiliza en la prueba de la tienda. En directo se aplica el umbral global de Visión.

| Familia y origen | `id` | Entrada | Resultado | Variantes |
|---|---|---:|---|---:|
| [YOLO26](https://huggingface.co/flotek/yolo26n-onnx) | `yolo26n-coco` | 640 | Grupos COCO de personas, vehículos y animales | 10 |
| [MegaDetector V6 MIT](https://zenodo.org/records/15398270) | `megadetector-mit` | 640 | Animal, persona, vehículo | 1 |
| [DroneMegaDetector RF-DETR Medium](https://github.com/ConservationDronesAI/DroneMegaDetector/releases/tag/v1.1) | `rfdetr-medium` | 640 | Persona, animal, vehículo | 1 |
| [UWyo · Wildlife](https://huggingface.co/UWyo/wildlife-north-american-wildlife) | `wildlife-na` | 640 | 26 clases de fauna norteamericana | 1 |
| [Fire & Smoke](https://huggingface.co/DarshanM0di/fireandsmoke) | `forest-fire` | 640 | Humo, fuego | 1 |
| [Wildfire Smoke](https://huggingface.co/kenantabak/yolo26s-wildfire-smoke-early-detection-tr) | `forest-smoke` | 640 | Humo | 1 |
| [FireSmockDetect v6A](https://huggingface.co/TianchenGuan/FireSmockDetect-models) | `forest-smoke-nano` | 1280 | Humo | 1 |
| [Thermal Fire](https://huggingface.co/lukasiktar11/thremal-fire-detector) | `thermal-fire` | 640 | Fuego en termografía | 1 |
| [DeepForest](https://huggingface.co/lambdaz2404/aerial-tree-detection-and-counting-deepforest) | `forest-crowns` | 448 | Copas de árboles | 1 |
| [French Trees · DINOv2](https://huggingface.co/Maximaxou2/french-trees-vit-small) | `tree-photo` | 252 | Foto de árbol, 71 especies y `other` | 1 |
| [PlantVillage · EfficientNetV2](https://huggingface.co/baovm/plantvillage-efficientnetv2s) | `leaf-photo` | 224 | Foto de hoja, 38 combinaciones de cultivo y estado | 2 |
| [European Birds · ConvNeXt](https://huggingface.co/lakhaniabhi/convnext-tiny-european-birds) | `bird-photo` | 224 | Foto de ave, 50 especies europeas | 2 |
| BAMBI | `yolo26m-bambi` | 640 | Fauna en termografía | 0 |

Los dos detectores de humo devuelven una única clase. FireSmockDetect usa un umbral de prueba de 0,68. Los demás detectores de la tabla usan 0,25. Cometa convierte las etiquetas locales al vocabulario del modo activo antes del seguimiento. Las etiquetas personalizadas de UWyo se conservan en **Vigilancia**.

Las variantes de PlantVillage son FP32 (80 752 642 bytes) e INT8 (21 075 890 bytes). European Birds ofrece INT8 (33 842 006 bytes) y FP32 (111 512 129 bytes). El ejemplo de Aves es [`great-tit.jpg`](../crates/cometa/assets/demo/great-tit.jpg), un carbonero común. Los tres clasificadores trabajan a petición con un recorte central de la imagen y devuelven hasta tres sugerencias.

**Thermal Fire y BAMBI** se prueban con imágenes térmicas propias. La interfaz no ofrece un ejemplo RGB para estos detectores. Comprobar que el motor admite un tensor sintético solo verifica que el modelo se ejecuta.

### Variantes de YOLO26

Cada combinación de tamaño y precisión corresponde a un archivo. Las cifras son tamaños aproximados en MB decimales. El tamaño en disco no predice la velocidad de inferencia. Las claves originales `n`, `s`, `m`, `l` y `x` conservan su significado para las instalaciones anteriores.

| Tamaño | FP16 | FP32 | Repositorio de ONNX Community |
|---|---|---|---|
| N | 5,0 · `n` | 9,9 · `n-fp32` | [YOLO26n FP32](https://huggingface.co/onnx-community/yolo26n-ONNX/tree/main/onnx) |
| S | 19,2 · `s-fp16` | 38,2 · `s` | [YOLO26s](https://huggingface.co/onnx-community/yolo26s-ONNX/tree/main/onnx) |
| M | 41,0 · `m-fp16` | 81,9 · `m` | [YOLO26m](https://huggingface.co/onnx-community/yolo26m-ONNX/tree/main/onnx) |
| L | 49,8 · `l-fp16` | 99,6 · `l` | [YOLO26l](https://huggingface.co/onnx-community/yolo26l-ONNX/tree/main/onnx) |
| X | 111,7 · `x-fp16` | 223,2 · `x` | [YOLO26x](https://huggingface.co/onnx-community/yolo26x-ONNX/tree/main/onnx) |

N FP16 conserva el [archivo de flotek](https://huggingface.co/flotek/yolo26n-onnx) con salida de seis columnas. Los otros nueve proceden de ONNX Community. Los archivos `onnx/model.onnx` y `onnx/model_fp16.onnx` reciben RGB de 640 × 640 y devuelven `logits` de 300 × 80 y `pred_boxes` de 300 × 4 por imagen. La precisión de los pesos no cambia el tipo float32 de la entrada y las salidas.

En **Vigilancia**, Cometa conserva las clases COCO de persona (0), vehículo (1–8) y animal (14–23). La prueba de una imagen con bisontes permite revisar el decodificador y la posición de las cajas. No mide la precisión en vuelo.

### Conversiones de Cometa en GitHub

MegaDetector V6 MIT y RF-DETR Medium se descargan individualmente desde `models-2026.12.1`. El enlace de procedencia en la ficha identifica al autor del modelo. La descarga entrega una conversión ONNX de Cometa, de modo que no hace falta instalar Python ni cargar archivos `.ckpt` o `.pth`.

| Archivo publicado | Bytes | SHA-256 fijado en Cometa 1.4.0 |
|---|---:|---|
| `megadetector-mit.onnx` | 29 205 894 | `9ae7cbc6e9ee8f39cbb1b3427ffa375afd1e6b15fae49f7c327f04f02620aa7a` |
| `rfdetr-medium.onnx` | 131 947 886 | `4b6d42ad326636e00bfb85ac179258d93845c38e722580bdbf81771fdfffb27a` |

Las dos conversiones reciben un tensor `float32` de forma `[1, 3, 640, 640]` en el intervalo 0–1 y devuelven `[1, 300, 6]` con las dos esquinas de cada caja en píxeles, confianza y clase. MegaDetector mantiene las proporciones, rellena los márgenes con 114 y aplica supresión de solapamientos por clase. RF-DETR estira la imagen a 640 × 640 e incluye la normalización ImageNet dentro del grafo. **El primer índice de MegaDetector es animal y el de RF-DETR es persona**. Consulta la [receta de exportación](model-exports.md) y los [avisos de los modelos](model-notices.txt).

### Importaciones y compatibilidad con versiones anteriores

**Importar ONNX** compara el SHA-256 con los valores del manifiesto integrado y con tres referencias adicionales de `weights.rs`. Esas referencias son las dos conversiones anteriores y la variante FP32 de Aves. La importación desde una ficha también exige que coincida el identificador de familia. Un nombre de archivo idéntico no basta.

| Referencia local | SHA-256 |
|---|---|
| BAMBI · `poc-m640-fp16.onnx` · 40 934 604 bytes | `13da6c15effdec1a685b441b858144b9e65f5d4ef8ad7ebbb7088c1f5e3be478` |
| European Birds · FP32 | `b1754f17ecbfab6579570a57d6d793afea3e99778f2e4e1c188f6957a7a210d1` |
| MegaDetector V6 MIT · exportación antigua | `fa3c9d7613e13a0b8554281a9b8af185876aa08609cffede6d74741e410965fa` |
| RF-DETR Medium · exportación antigua | `10cfbb117acd69dc2c2d0456836d3208f7c80e3931e2aed58e5674ed1c9f3f86` |

El manifiesto conserva los dos hashes antiguos para que las instalaciones previas funcionen sin conexión. La tienda guarda las nuevas conversiones con un nombre que incluye la variante y un prefijo del hash. Puede conservarse así una copia anterior importada antes de que hubiera descargador. Para comparar un archivo del paquete de GitHub, usa la tabla de **conversiones**.

## Cómo busca Cometa los modelos

1. Cometa busca `models/manifest.json` o el archivo elegido con `COMETA_MANIFEST`. Si falta, usa el incluido en el ejecutable. Si hay un error de lectura o formato, usa el integrado y muestra un aviso. Las fichas descargables siempre utilizan las definiciones del ejecutable.
2. En la carpeta de modelos, `<id>.weights.json` indica qué variante está activa y registra la clave, la revisión, el tamaño y el SHA-256 de las descargas. Los pesos de Hugging Face se obtienen mediante la revisión exacta que se consultó al pulsar. Para las conversiones de GitHub, una versión nueva requiere actualizar las referencias en Cometa.
3. La transferencia utiliza un archivo temporal. Cometa verifica el tamaño y el SHA-256 antes de instalarlo. Si el hash difiere del modelo base del manifiesto, se comprueba además la ejecución con ONNX Runtime. Si falla la descarga o la comprobación, se conserva la copia anterior.
4. Una segunda variante queda inactiva mientras haya una seleccionada y disponible. **Usar este peso** comprueba el archivo antes del cambio. **Peso activo** identifica la selección de la familia. **Usar en directo** activa la detección en el modo compatible.
5. El inventario rápido de **Instalados** evita calcular de nuevo todos los hashes. **Verificar archivos** comprueba en segundo plano los pesos activos e inactivos y detecta descargas registradas cuyo archivo falta. Si aparece **Integridad incorrecta**, abre **Reparar** y pulsa **Volver a descargar** para la variante afectada. Para BAMBI se necesita la copia térmica local.

**Verificado** indica que el archivo coincide con la referencia. Para comprobar la ejecución, consulta el proveedor y la mediana de tres mediciones en [Visión](vision.md). En Windows Cometa intenta DirectML cuando está disponible y puede recurrir a la CPU. En macOS usa la CPU.

## Añade tu modelo

Guarda el archivo ONNX en la carpeta de modelos. Añade un objeto con un identificador propio a la lista `models` de un manifiesto de versión 1 y reinicia Cometa. El manifiesto local permite registrar modelos compatibles sin recompilar. No habilita URL de descarga personalizadas.

| Campo | Obligatorio | Significado |
|---|---|---|
| `id` | Sí | Identificador único y estable que usan los ajustes. |
| `display_name` | Sí | Nombre visible. |
| `file` | Sí | Nombre terminado en `.onnx`, sin directorios. Solo letras y cifras ASCII, punto, guion y guion bajo. Se excluyen los nombres reservados de dispositivos de Windows. |
| `sha256` | Recomendado | 64 dígitos hexadecimales. Si el hash difiere, el motor rechaza el archivo. |
| `size_bytes` | No | Tamaño exacto en bytes. |
| `task` | Sí | `detect` para detección y `classify` para foto. `point-detect` sigue reservado. |
| `classes` | Sí para detección y para interpretar clasificaciones | Etiquetas en el orden de salida. En clasificadores debe coincidir con el número de puntuaciones. |
| `imgsz` | Sí | Lado del tensor de entrada, entre 1 y 2048. |
| `conf_threshold` | No | Umbral de la prueba de un detector. El valor predeterminado es 0,25. |
| `preprocess` | Sí | `letterbox114`, `stretch_imagenet_in_graph` o `center_imagenet`, según la tabla siguiente. |
| `output_format` | No | Si se omite se usa `yolo-end2end`. |
| `providers` | No | Preferencia declarada. Por defecto, `directml` y `cpu`. |
| `default` | No | Preferencia de catálogo para un modelo disponible. |
| `license` | Recomendado | Licencia declarada de los pesos. |

### Formatos admitidos

La entrada tiene forma `[1, 3, alto, ancho]`. La aplicación solo acepta las combinaciones que reconoce el [validador](../crates/core/src/detect/manifest.rs).

| Salida | Preproceso | Interpretación |
|---|---|---|
| `yolo-end2end`, `rfdetr`, `yolo-coco80` | `letterbox114` o `stretch_imagenet_in_graph` | Seis columnas por caja. |
| `detr-coco80` | `stretch_imagenet_in_graph` | `logits` y `pred_boxes` en orden COCO. |
| `yolo-single-raw` | `letterbox114` | Una sola clase. Tensor `[1, 5, N]` con centro, ancho, alto y probabilidad. El [decodificador](../crates/core/src/detect/single.rs) descarta solapamientos y conserva hasta 100 cajas. |
| `deepforest` | `stretch_imagenet_in_graph` | Cajas y puntuaciones separadas. |
| `tree-logits`, `leaf-logits`, `bird-logits` | `center_imagenet` | Clasificación de foto con salida `[1, clases]`. |

Cometa rechaza los campos desconocidos de una ficha, un catálogo vacío, los identificadores duplicados y las entradas de detector sin clases. Comprueba el archivo antes de registrar su hash.

```sh
# macOS
shasum -a 256 models/mi-modelo.onnx
# Linux
sha256sum models/mi-modelo.onnx
```

```powershell
# Windows
Get-FileHash models\mi-modelo.onnx -Algorithm SHA256
```

## Licencias

El código de Cometa se distribuye bajo GPL-3.0-only. Cada modelo conserva sus propios avisos. El [manifiesto](../models/manifest.json) recoge las licencias declaradas y [THIRD-PARTY.md](../THIRD-PARTY.md) documenta las fuentes. Revisa en especial los casos con metadatos distintos entre el grafo y el repositorio.

- El catálogo marca YOLO26 y BAMBI como AGPL-3.0. En Fire & Smoke aparecen MIT en el repositorio y AGPL-3.0 en el grafo. Wildfire Smoke y UWyo indican CC BY 4.0 en Hugging Face y AGPL-3.0 en ONNX. FireSmockDetect y Thermal Fire figuran como AGPL-3.0.
- MegaDetector V6 MIT y DroneMegaDetector indican MIT. Para el archivo de origen de MegaDetector de Zenodo, los [avisos de las conversiones](model-notices.txt) identifican además CC BY 4.0 y sus autores.
- DeepForest y European Birds indican MIT. French Trees indica CC BY-NC 4.0. El catálogo no recoge una licencia declarada para PlantVillage.

## Limitaciones conocidas

Los ejemplos comprueban ejecución y etiquetas en imágenes concretas. Su resultado no establece una tasa de aciertos en vuelo. La detección es experimental. En el JSON de cada avistamiento automático, `model` enumera los detectores activos separados por `+`. La lista identifica la sesión de análisis, sin atribuir cada caja a un modelo concreto. Las marcas manuales llevan `Manual`.

## Variables de entorno

| Variable | Uso |
|---|---|
| `COMETA_MODELS_DIR` | Carpeta de modelos. Por defecto, `models/` junto al ejecutable o dentro de la carpeta de configuración al usar la app de macOS. |
| `COMETA_MANIFEST` | Ruta alternativa del manifiesto. |
| `ORT_DYLIB_PATH` | Ruta de la biblioteca de ONNX Runtime. |
| `COMETA_MODEL`, `ALLY_NEO_MODEL`, `COMETA_MODEL_MDV6_MIT_YOLOV9_C`, `COMETA_MODEL_RFDETR_MEDIUM` | Rutas compatibles con la API anterior `FaunaModel`. |

Consulta también la [guía de Visión](vision.md) y el [README](../README.md).
