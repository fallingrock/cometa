# Registro de modelos

Qué modelos de detección conoce Cometa, de dónde vienen, con qué licencia y cómo añadir uno propio. La detección está en la pestaña **VISIÓN** (F2), es **experimental** y viene **apagada** por defecto.

## Lo que hay que saber antes

- En la versión 1.1.1, **F2 → Tienda de modelos** ofrece 15 pesos descargables para cinco familias y tres importaciones ONNX con hash de referencia. Los archivos se descargan al pulsar desde el repositorio de cada publicador. **Probar** ejecuta el modelo en este equipo y muestra la mediana de tres mediciones.
- Los modelos viven en `models/` junto al ejecutable o en la carpeta de configuración si usas la app de macOS. `COMETA_MODELS_DIR` permite cambiar el destino. El repositorio incluye `models/manifest.json` y las versiones se distribuyen sin pesos.
- Si el modelo o la DLL de ONNX Runtime no cargan, la app sigue funcionando y no se dibuja ninguna caja. Con la detección activada, el chip de VISIÓN muestra «no disponible: <motivo>»; una tarjeta de modelo con fichero ausente o hash distinto aparece deshabilitada con el motivo en su subtítulo.
- El motor es ONNX Runtime: DirectML en Windows, con CPU como alternativa si falla; fuera de Windows, solo CPU.

## Catálogo (`models/manifest.json`)

Hay doce entradas y ocho hashes de referencia. Esos hashes sirven para **Importar ONNX** y para reconocer archivos copiados a mano. La tienda no los necesita para validar una descarga: consulta en Hugging Face la última revisión, su tamaño y su SHA-256, y guarda esos datos junto al archivo en `<id>.weights.json`. Si el SHA-256 coincide con el de su ficha, guarda el archivo directamente; uno desconocido se prueba antes con ONNX Runtime. Los archivos con hash incorrecto quedan fuera del motor. El estado **Verificado** confirma la identidad del archivo. Para comprobar la ejecución hay que observar el proveedor y la frecuencia de inferencia en [Visión](vision.md).

| `id` | Archivo | Tarea | Clases (orden del manifest) | Entrada | Umbral (declarativo) | Preproceso | Proveedores | Licencia declarada |
|---|---|---|---|---|---|---|---|---|
| `yolo26n-coco` | `yolo26n-coco.onnx` | detect | persona, vehiculo, animal (grupos COCO) | 640 | 0.25 | `letterbox114` | directml, cpu | AGPL-3.0 |
| `yolo26m-bambi` | `poc-m640-fp16.onnx` | detect | animal (térmico) | 640 | 0.25 | `letterbox114` | directml, cpu | AGPL-3.0 |
| `m1-vigilancia` | `m1-vigilancia.onnx` | detect | persona, animal, vehiculo, fuego, humo | 640 | 0.25 | `letterbox114` | directml, cpu | AGPL-3.0 (Ultralytics YOLO26: cubre también los pesos entrenados) |
| `megadetector-mit` | `megadetector-mit.onnx` | detect | animal, person, vehicle | 640 | 0.25 | `letterbox114` | directml, cpu | MIT |
| `rfdetr-medium` | `rfdetr-medium.onnx` | detect | person, animal, vehicle | 640 | 0.25 | `stretch_imagenet_in_graph` | directml, cpu | MIT (DroneMegaDetector) |
| `m2-copas` | `m2-copas.onnx` | point-detect | copa | 1024 | 0.30 | `letterbox114` | cpu | Apache-2.0 |
| `m3-especie` | `m3-especie.onnx` | classify | pino, encina, roble, alcornoque, otra | 224 | 0.40 | `stretch_imagenet_in_graph` | cpu | Apache-2.0 |
| `m4-salud` | `m4-salud.onnx` | classify | sano, estresado, seco | 224 | 0.40 | `stretch_imagenet_in_graph` | cpu | Apache-2.0 |
| `forest-fire` | `forest-fire-03e53bbf9.onnx` | detect | humo, fuego | 640 | 0.25 | `letterbox114` | directml, cpu | AGPL-3.0 (ONNX) |
| `forest-crowns` | `forest-crowns-2e7f4599b.onnx` | detect | copa | 448 | 0.25 | `stretch_imagenet_in_graph` | directml, cpu | MIT |
| `tree-photo` | `tree-photo-f0fbefd19.onnx` | classify | 71 especies y otra | 252 | 3 sugerencias | `center_imagenet` | directml, cpu | CC BY-NC 4.0 |
| `leaf-photo` | `leaf-photo-6f742c5f3.onnx` | classify | 38 combinaciones de cultivo y estado | 224 | 3 sugerencias | `center_imagenet` | directml, cpu | Sin licencia declarada |

### Variantes de YOLO26

Cada botón representa un archivo descargable. Las cifras son tamaños aproximados en MB decimales. El tamaño en disco no predice la velocidad de inferencia. Las claves originales `n`, `s`, `m`, `l` y `x` conservan su significado para las instalaciones anteriores.

| Tamaño | FP16 | FP32 | Repositorio de ONNX Community |
|---|---|---|---|
| N | 5,0 · `n` | 9,9 · `n-fp32` | [YOLO26n FP32](https://huggingface.co/onnx-community/yolo26n-ONNX/tree/main/onnx) |
| S | 19,2 · `s-fp16` | 38,2 · `s` | [YOLO26s](https://huggingface.co/onnx-community/yolo26s-ONNX/tree/main/onnx) |
| M | 41,0 · `m-fp16` | 81,9 · `m` | [YOLO26m](https://huggingface.co/onnx-community/yolo26m-ONNX/tree/main/onnx) |
| L | 49,8 · `l-fp16` | 99,6 · `l` | [YOLO26l](https://huggingface.co/onnx-community/yolo26l-ONNX/tree/main/onnx) |
| X | 111,7 · `x-fp16` | 223,2 · `x` | [YOLO26x](https://huggingface.co/onnx-community/yolo26x-ONNX/tree/main/onnx) |

N FP16 conserva el [archivo de flotek](https://huggingface.co/flotek/yolo26n-onnx) con salida de seis columnas. Los otros nueve proceden de ONNX Community. Los archivos `onnx/model.onnx` y `onnx/model_fp16.onnx` reciben RGB de 640 × 640 y devuelven `logits` de 300 × 80 y `pred_boxes` de 300 × 4 por imagen. La precisión de los pesos no cambia el tipo float32 de la entrada y las salidas.

En **Vigilancia**, Cometa agrupa el resultado COCO en persona (0), vehículo (1–8) y animal (14–23). Para comprobar la compatibilidad de las cinco variantes nuevas se verificaron tamaño, SHA-256, entrada, salidas y detección de un animal en la imagen de bisontes del ejemplo con ONNX Runtime 1.32.0 en CPU. Esta prueba no mide precisión en vuelo ni identifica especies.

### Disponibilidad y modos

- **BAMBI**. El hash corresponde a una copia térmica experimental de 40 934 604 bytes. No acredita rendimiento con la cámara RGB.
- **Incendio** usa [Fire & Smoke](https://huggingface.co/DarshanM0di/fireandsmoke). Su exportación ONNX indica AGPL-3.0 y el repositorio de origen indica MIT. M1 queda como opción externa sin pesos verificados.
- **Censo** usa [DeepForest](https://huggingface.co/lambdaz2404/aerial-tree-detection-and-counting-deepforest) para localizar posibles copas. La prueba sobre una imagen calcula el verdor relativo (ExG) por recuadro. La iluminación y las sombras alteran ese valor.
- **Especies de árboles** usa [French Trees](https://huggingface.co/Maximaxou2/french-trees-vit-small) en un primer plano. La clase `other` permite indicar que la foto queda fuera de las especies conocidas. La ficha de origen indica CC BY-NC 4.0.
- **Daños en hojas** usa [PlantVillage](https://huggingface.co/baovm/plantvillage-efficientnetv2s) con fotos cercanas de cultivos. El repositorio de pesos carece de licencia declarada. Revisa las [condiciones de los modelos](../THIRD-PARTY.md#field-catalogue-in-08).
- M1 es una ficha antigua sin pesos verificados; M2, M3 y M4 son fichas antiguas sin motor compatible. Las dos clasificaciones nuevas se ejecutan a petición sobre una imagen. Sus resultados requieren revisión y no constituyen un diagnóstico forestal.

Se pueden elegir varios detectores compatibles. Los índices locales se normalizan a nombres compartidos. El filtro por modo se aplica antes del seguimiento y del registro de avistamientos. Si se desconoce el orden de clases de un export hay que comprobarlo antes de interpretar una etiqueta.

## Modelos exportados y verificados (8-dic-2026)

Los dos ONNX alternativos se exportaron desde PyTorch (los pesos oficiales son `.pth`/`.ckpt` y Cometa ejecuta ONNX). Los scripts de exportación están en `scripts/`. Las cifras de esta sección (hashes, parámetros, tamaños, paridad, latencias) las midió el autor y no tienen registro ni log en el repo: no son verificables desde aquí.

| Archivo | Origen | Licencia | Params | Tamaño | SHA-256 |
|---|---|---|---|---|---|
| `megadetector-mit.onnx` | MDV6-mit-yolov9-c (Zenodo 15398270, vía PytorchWildlife) | MIT | 9.744.978 | sin verificar | `fa3c9d7613e13a0b8554281a9b8af185876aa08609cffede6d74741e410965fa` |
| `rfdetr-medium.onnx` | DroneMegaDetector RF-DETR Medium v1.1 (GitHub ConservationDronesAI) | MIT (DroneMegaDetector) | 35.334.368 | 135 MB | `10cfbb117acd69dc2c2d0456836d3208f7c80e3931e2aed58e5674ed1c9f3f86` |

El catálogo incluye los dos hashes de estas exportaciones. Sus tamaños no se han fijado.

Ambos tienen entrada `[1,3,640,640]` y salida `[1,300,6]` (x1, y1, x2, y2, conf, clase, en píxeles del canvas 640). Paridad PyTorch↔ONNX verificada: diff 0.0 con el mismo tensor.

El [catálogo oficial de DroneMegaDetector](https://github.com/ConservationDronesAI/DroneMegaDetector#model-categories) asigna 0 a persona, 1 a animal y 2 a vehículo. MDV6 asigna 0 a animal, 1 a persona y 2 a vehículo. Desde la 0.8.0 el orden se corrige para el archivo RF-DETR conocido incluso al cargar un catálogo anterior.

Latencia medida en CPU de un Mac con chip M (4 hilos de ORT): MDV6 p50 148 ms / p95 184 ms; RF-DETR p50 346 ms / p95 528 ms (a su resolución nativa de 1280: 2210 ms). No son cifras de la app en Windows ni con DirectML.

### Preproceso

- **MDV6 (YOLOv9)**: letterbox con relleno 114/255, isotrópico.
- **RF-DETR**: el frame se **estira** a 640×640 sin letterbox, con normalización ImageNet **dentro** del ONNX (el código solo divide entre 255). Es el preproceso del `predict()` oficial; con letterbox la confianza cae en torno a un 30 %.

### MegaDetector V6 MIT

Variante MIT del zoológico oficial (https://github.com/microsoft/MegaDetector, model zoo en https://microsoft.github.io/MegaDetector/model_zoo/). Los pesos `MDV6-mit-yolov9-c` (9,7M parámetros, MIT) se descargan de Zenodo (registro 15398270) la primera vez que PytorchWildlife los carga.

```bash
modelenv/bin/python scripts/export_mdv6_mit.py
```

El script escribe en la ruta relativa fija `cometa-rs/models/megadetector-mit.onnx` (nombre antiguo de la carpeta del repo). Si tu clon se llama `cometa`, cambia `OUT` a `models/megadetector-mit.onnx` y ejecútalo desde la raíz del repo.

El script mete `Vec2Box`, sigmoid y NMS por clase (IoU 0.5, top-k 300) dentro del grafo, de modo que la salida `[1,300,6]` en píxeles del canvas la consume el mismo post-proceso de Cometa. No hace falta deshacer el letterbox en el modelo: Cometa ya resuelve canvas→frame en Rust.

Alternativa descartada: el ONNX comunitario de Zenodo (`MDV6-yolov9-c.onnx`, CC-BY-4.0, pesos AGPL); habría que verificar la licencia antes de redistribuirlo.

### DroneMegaDetector / RF-DETR Medium

Pesos oficiales: https://github.com/ConservationDronesAI/DroneMegaDetector (release v1.1, `DroneMegaDetector_RFDETRMedium_2026.10.04.pth`).

```bash
modelenv/bin/python scripts/export_rfdetr.py
```

Sale a la ruta relativa fija `cometa-rs/models/rfdetr-medium.onnx` (nombre antiguo de la carpeta del repo) y lee el `.pth` de `models_src/` relativo al directorio de trabajo (su docstring dice `../models_src/`, que no coincide con el código). Si tu clon se llama `cometa`, ajusta `OUT` a `models/rfdetr-medium.onnx` y `PTH` según dónde dejes el `.pth`.

La exportación nativa `RFDETRMedium().export()` de rfdetr 1.9 deja dos salidas crudas (`dets` en cxcywh normalizado y `labels` como logits con hueco de fondo) y exige un decodificador externo. El script envuelve LWDETR con normalización ImageNet, sigmoid y top-k 300 dentro del grafo, y escala a píxeles del canvas 640, para que Cometa use su post-proceso de una sola salida. La resolución nativa del checkpoint es 1280.

## Cómo busca Cometa los modelos

1. Cometa lee `models/manifest.json` o `COMETA_MANIFEST` si existe. El catálogo incorporado aporta las fichas que falten y completa hashes antiguos de archivos conocidos. Si el manifest es inválido, se usa el incorporado y se muestra un aviso.
2. Las fichas de las cinco familias descargables siempre provienen del ejecutable. Cada descarga y **Buscar actualización** consultan la última revisión publicada en Hugging Face y guardan en `<id>.weights.json` la revisión y el SHA-256 verificados. La importación comprueba el SHA-256 antes de copiar y antes de publicar el archivo definitivo.
3. Se validan tarea, formato, nombre, existencia, tamaño y hash cuando corresponda. Sin selección explícita se busca el modelo heredado disponible o el predeterminado del catálogo y, en su defecto, el primero disponible.

## Añade tu modelo

Añadir una entrada al manifest no requiere recompilar: copia el `.onnx` a `models/`, añade su entrada y reinicia Cometa.

| Campo | Obligatorio | Qué es |
|---|---|---|
| `id` | sí | Identificador estable. Se guarda en ajustes: no lo cambies si ya hay datos. |
| `display_name` | sí | Nombre visible. |
| `file` | sí | Nombre de archivo ONNX sin directorios, compuesto por letras ASCII, números, punto, guion o guion bajo. |
| `sha256` | recomendado | Integridad. Si no coincide, el modelo se marca no disponible. |
| `size_bytes` | no | Comprobación rápida antes del hash. |
| `task` | sí | `detect` para vídeo o foto y `classify` para los clasificadores de foto admitidos. `point-detect` queda reservado. |
| `classes` | sí para vídeo y clasificadores | Etiquetas en el orden de salida del modelo. En los clasificadores debe coincidir con el número de logits. |
| `imgsz` | sí | Tamaño de entrada de 1 a 2048. El calentamiento usa este valor. |
| `conf_threshold` | no (0.25) | Se usa al probar un detector en la tienda. En directo se usa el umbral global de Visión. |
| `preprocess` | sí | `letterbox114`, `stretch_imagenet_in_graph` o `center_imagenet` para los clasificadores de foto. |
| `output_format` | no (`yolo-end2end`) | Seis columnas en `yolo-end2end`, `yolo-coco80` y `rfdetr`. `deepforest` usa cajas y puntuaciones separadas. `tree-logits` y `leaf-logits` se reservan para los dos clasificadores. |
| `providers` | no (`directml`, `cpu`) | Informativo hoy: Windows intenta DirectML y luego CPU; fuera de Windows, CPU. |
| `default` | no | Preferencia de catálogo para un modelo disponible. |
| `license` | recomendado | Licencia de los pesos; se muestra bajo las tarjetas al pasar el ratón o pulsar, para modelos disponibles («sin licencia» si falta). |

Un campo desconocido es un **error de parseo** (a propósito: mejor fallar que cargar con el preproceso equivocado). También es error un manifest vacío, un `id` duplicado, `imgsz` 0 o un `detect` sin clases.

El motor pasa un único tensor RGB de forma `[1, 3, alto, ancho]` por posición. Los modelos de seis columnas deben incluir el filtrado de cajas en el grafo. DeepForest necesita el adaptador de dos salidas. Los clasificadores usan un recorte central, normalización ImageNet y una salida `[1, clases]`. La tienda muestra también las entradas locales compatibles que ya estén instaladas. Solo se ofrecen descargas desde los repositorios declarados en la aplicación.

Calcular el SHA-256 (en minúsculas; la comparación ignora mayúsculas):

```bash
# macOS
shasum -a 256 models/mi-modelo.onnx | cut -d' ' -f1
# Linux
sha256sum models/mi-modelo.onnx | cut -d' ' -f1
# Windows (PowerShell)
Get-FileHash models\mi-modelo.onnx -Algorithm SHA256 | Select -Expand Hash
```

Para comprobar que quedó bien, abre VISIÓN (F2): la tarjeta aparece con su `display_name`; si el modelo está disponible, el subtítulo indica tarea, tamaño y nº de clases; si falta o el hash no cuadra, queda deshabilitada y el subtítulo da el motivo.

## Licencias

La licencia del código no basta: los pesos heredan la de su origen.

| Origen | Licencia | Consecuencia |
|---|---|---|
| YOLO26 / Ultralytics (los diez pesos de la tienda, M1 y `yolo26m-bambi`) | AGPL-3.0; Ultralytics indica que cubre también los modelos que produce su entrenamiento | Incluir un peso así en un repo con otra licencia plantea un conflicto de licencias que no está resuelto aquí |
| MegaDetector V6 MIT | MIT | Sin restricciones relevantes |
| DroneMegaDetector RF-DETR | [MIT según el proyecto](https://github.com/ConservationDronesAI/DroneMegaDetector) | Revisar las condiciones del artefacto específico antes de redistribuirlo |

Cometa es GPL-3.0-only. Los modelos **no** van en el repo ni en las releases (`THIRD-PARTY.md`), cada uno conserva la licencia de su origen. Distribuir pesos AGPL (M1) junto a Cometa es una cuestión legal **sin resolver**: el patrón habitual (Frigate, Viseron) es código permisivo y pesos descargados en tiempo de ejecución, cada uno con su licencia. Más detalle en [THIRD-PARTY.md](../THIRD-PARTY.md).

## Limitaciones conocidas

- En el JSON de cada avistamiento automático, `model` identifica los detectores activos separados por `+`. Con varios motores, la lista describe la sesión de análisis y no atribuye cada caja a un modelo concreto. Las marcas manuales llevan `Manual`.
- **YOLO sin validar en campo.** M1 y `yolo26m-bambi` no tienen cifras de validación publicadas aquí; la detección es experimental y cada aviso debe revisarse.
- Las latencias de arriba son de CPU de Mac, no de la app en Windows. La cadencia objetivo de inferencia es 12 Hz; el chip de VISIÓN muestra los fps reales.

## Variables de entorno

- `COMETA_MODELS_DIR`: carpeta de modelos (por defecto `models/` junto al exe).
- `COMETA_MANIFEST`: ruta alternativa del manifest.
- `COMETA_MODEL` / `ALLY_NEO_MODEL` / `COMETA_MODEL_MDV6_MIT_YOLOV9_C` / `COMETA_MODEL_RFDETR_MEDIUM`: solo en el camino heredado (enum `FaunaModel`), cuando no hay modelo del manifest elegido y disponible; ese camino ignora `COMETA_MODELS_DIR`.
- `ORT_DYLIB_PATH`: ruta de la DLL de ONNX Runtime si no está junto al exe.

Ver también [vision.md](vision.md) y [README](../README.md).
