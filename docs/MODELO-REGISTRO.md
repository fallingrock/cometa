# Registro de modelos

Qué modelos de detección conoce Cometa, de dónde vienen, con qué licencia y cómo añadir uno propio. La detección está en la pestaña **VISIÓN** (F2), es **experimental** y viene **apagada** por defecto.

## Lo que hay que saber antes

- La versión 0.7.0 en desarrollo incorpora el catálogo. F2 permite descargar YOLO26n RGB o importar archivos por SHA-256. Los pesos y las DLL del motor siguen fuera del ejecutable.
- Los modelos viven en `models/` junto al ejecutable (`COMETA_MODELS_DIR` cambia la carpeta). `models/manifest.json` está versionado; el repo no tiene ningún `.onnx` (ni las releases los incluyen).
- Si el modelo o la DLL de ONNX Runtime no cargan, la app sigue funcionando y no se dibuja ninguna caja. Con la detección activada, el chip de VISIÓN muestra «no disponible: <motivo>»; una tarjeta de modelo con fichero ausente o hash distinto aparece deshabilitada con el motivo en su subtítulo.
- El motor es ONNX Runtime: DirectML en Windows, con CPU como alternativa si falla; fuera de Windows, solo CPU.

## Catálogo (`models/manifest.json`)

Hay ocho entradas y cuatro hashes de referencia. Los archivos con hash incorrecto quedan fuera del motor. El estado **Verificado** confirma la identidad del archivo. Para comprobar la ejecución hay que observar el proveedor y la frecuencia de inferencia en [Visión](vision.md).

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

### Disponibilidad y modos

- **Vigilancia**. El [export RGB de YOLO26n](https://huggingface.co/flotek/yolo26n-onnx/tree/7f58af7369f612d0ce97faacf70cea4ba44d4404) ocupa 5 040 417 bytes. La descarga está fijada a esa revisión y al SHA-256 de `models/manifest.json`. La salida COCO se agrupa en persona (0), vehículo (1–8) y animal (14–23). El resto se descarta. La prueba del capítulo de bisontes reconoce la categoría animal en CPU y DirectML. No mide precisión ni identifica la especie.
- **BAMBI**. El hash corresponde a una copia térmica experimental de 40 934 604 bytes. No acredita rendimiento con la cámara RGB.
- **Incendio**. M1 está declarado como preferido para Vigilancia e Incendio. No se distribuye ni se ha verificado un peso M1. Las marcas de humo y fuego de la demo son guías.
- **Censo**. Las tareas de puntos y clasificación de M2, M3 y M4 no tienen motor en directo. F2 muestra ese estado e impide activarlas.

Se pueden elegir varios detectores compatibles. Los índices locales se normalizan a nombres compartidos. El filtro por modo se aplica antes del seguimiento y del registro de avistamientos. Si se desconoce el orden de clases de un export hay que comprobarlo antes de interpretar una etiqueta.

## Modelos exportados y verificados (8-dic-2026)

Los dos ONNX alternativos se exportaron desde PyTorch (los pesos oficiales son `.pth`/`.ckpt` y Cometa ejecuta ONNX). Los scripts de exportación están en `scripts/`. Las cifras de esta sección (hashes, parámetros, tamaños, paridad, latencias) las midió el autor y no tienen registro ni log en el repo: no son verificables desde aquí.

| Archivo | Origen | Licencia | Params | Tamaño | SHA-256 |
|---|---|---|---|---|---|
| `megadetector-mit.onnx` | MDV6-mit-yolov9-c (Zenodo 15398270, vía PytorchWildlife) | MIT | 9.744.978 | sin verificar | `fa3c9d7613e13a0b8554281a9b8af185876aa08609cffede6d74741e410965fa` |
| `rfdetr-medium.onnx` | DroneMegaDetector RF-DETR Medium v1.1 (GitHub ConservationDronesAI) | MIT (DroneMegaDetector) | 35.334.368 | 135 MB | `10cfbb117acd69dc2c2d0456836d3208f7c80e3931e2aed58e5674ed1c9f3f86` |

El catálogo incluye los dos hashes de estas exportaciones. Sus tamaños no se han fijado.

Ambos tienen entrada `[1,3,640,640]` y salida `[1,300,6]` (x1, y1, x2, y2, conf, clase, en píxeles del canvas 640). Paridad PyTorch↔ONNX verificada: diff 0.0 con el mismo tensor.

El [catálogo oficial de DroneMegaDetector](https://github.com/ConservationDronesAI/DroneMegaDetector#model-categories) asigna 0 a persona, 1 a animal y 2 a vehículo. MDV6 asigna 0 a animal, 1 a persona y 2 a vehículo. La 0.7.0 corrige el orden para el archivo RF-DETR conocido incluso al cargar un catálogo anterior.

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
2. La ficha de la descarga RGB siempre proviene del ejecutable. La importación comprueba el SHA-256 antes de copiar y antes de publicar el archivo definitivo.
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
| `task` | sí | `detect`, `point-detect` o `classify` (las dos últimas, sin implementación propia hoy). |
| `classes` | sí en `detect` | En el orden de salida del modelo: el índice es el id de clase. |
| `imgsz` | sí | Tamaño de entrada de 1 a 2048. El calentamiento usa este valor. |
| `conf_threshold` | no (0.25) | No se aplica hoy: el umbral lo fija el ajuste global de VISIÓN (por defecto 0,25). |
| `preprocess` | sí | `letterbox114` o `stretch_imagenet_in_graph`. Enum cerrado. |
| `output_format` | no (`yolo-end2end`) | El motor admite `yolo-end2end`, `yolo-coco80` y `rfdetr` con salida de seis columnas. |
| `providers` | no (`directml`, `cpu`) | Informativo hoy: Windows intenta DirectML y luego CPU; fuera de Windows, CPU. |
| `default` | no | Preferencia de catálogo para un modelo disponible. |
| `license` | recomendado | Licencia de los pesos; se muestra bajo las tarjetas al pasar el ratón o pulsar, para modelos disponibles («sin licencia» si falta). |

Un campo desconocido es un **error de parseo** (a propósito: mejor fallar que cargar con el preproceso equivocado). También es error un manifest vacío, un `id` duplicado, `imgsz` 0 o un `detect` sin clases.

El modelo debe tener entrada llamada `images` y salida `[1,300,6]` ya con NMS aplicado: Cometa no hace NMS.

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
| YOLO26 / Ultralytics (M1, `yolo26m-bambi`) | AGPL-3.0; Ultralytics indica que cubre también los modelos que produce su entrenamiento | Incluir un peso así en un repo con otra licencia plantea un conflicto de licencias que no está resuelto aquí |
| MegaDetector V6 MIT | MIT | Sin restricciones relevantes |
| DroneMegaDetector RF-DETR | [MIT según el proyecto](https://github.com/ConservationDronesAI/DroneMegaDetector) | Revisar las condiciones del artefacto específico antes de redistribuirlo |

Cometa es GPL-3.0-only. Los modelos **no** van en el repo ni en las releases (`THIRD-PARTY.md`), cada uno conserva la licencia de su origen. Distribuir pesos AGPL (M1) junto a Cometa es una cuestión legal **sin resolver**: el patrón habitual (Frigate, Viseron) es código permisivo y pesos descargados en tiempo de ejecución, cada uno con su licencia. Más detalle en [THIRD-PARTY.md](../THIRD-PARTY.md).

## Limitaciones conocidas

- **Nombre del modelo en el JSON del avistamiento:** con modelos del manifest no es fiable (los avistamientos manuales guardan siempre «YOLO»).
- **YOLO sin validar en campo.** M1 y `yolo26m-bambi` no tienen cifras de validación publicadas aquí; la detección es experimental y cada aviso debe revisarse.
- Las latencias de arriba son de CPU de Mac, no de la app en Windows. La cadencia objetivo de inferencia es 12 Hz; el chip de VISIÓN muestra los fps reales.

## Variables de entorno

- `COMETA_MODELS_DIR`: carpeta de modelos (por defecto `models/` junto al exe).
- `COMETA_MANIFEST`: ruta alternativa del manifest.
- `COMETA_MODEL` / `ALLY_NEO_MODEL` / `COMETA_MODEL_MDV6_MIT_YOLOV9_C` / `COMETA_MODEL_RFDETR_MEDIUM`: solo en el camino heredado (enum `FaunaModel`), cuando no hay modelo del manifest elegido y disponible; ese camino ignora `COMETA_MODELS_DIR`.
- `ORT_DYLIB_PATH`: ruta de la DLL de ONNX Runtime si no está junto al exe.

Ver también [vision.md](vision.md) y [README](../README.md).
