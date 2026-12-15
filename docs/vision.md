# Visión y tienda de modelos

En **Cometa 1.3.0**, pulsa **F2** para abrir Visión. Puedes analizar vídeo, probar el motor con una imagen o clasificar una foto. La detección es experimental y empieza apagada. La instalación incluye ONNX Runtime y las imágenes de ejemplo. Tú eliges qué pesos descargar.

## Model store · Quick start

Go to **F2 → Model store**. A clean installation shows **13 cards**. Twelve offer **23 downloadable variants**. BAMBI requires a local thermal ONNX file. No model weights ship with the app.

1. For a first RGB test, choose **YOLO26 → View options → N FP16** (about 5 MB). **This device** estimates how the variant will run. Press **Download** when ready. Cards with a single variant also offer a direct download from the list.
2. **Active variant** marks the file selected for that family. Downloading another size keeps the current selection. Choose **Use this variant** to switch, **Test** to run a sample where available, or **Use live** for a compatible detector. The three **Photo** classifiers run on individual images. Try **ConvNeXt** on the supplied great tit photo.
3. **Verify files** checks active and inactive variants. If you see **Integrity failure**, choose **Repair** and then **Download again** for the affected file. Test thermal models with your own thermal imagery. They have no RGB sample.

The store checks 21 variants against the publisher’s current Hugging Face revision. The two [Cometa ONNX conversions](model-exports.md) come from a separate GitHub model pack with fixed sizes and SHA-256 hashes. Opening a card or changing a selection starts no transfer.

[Watch the model store in action](img/grafito/model-store.gif) · [Source and conversion notes](model-exports.md)

## Qué hace y qué no

- **Visión informa y registra avistamientos.** Dibuja cajas sobre el vídeo y muestra avisos. La detección no envía órdenes al dron.
- Funciona sobre el vídeo en vivo del dron y también sobre una capturadora HDMI (vídeo externo).
- Si el modelo o ONNX Runtime no cargan, Cometa sigue funcionando sin cajas. Consulta el motivo en **Motor de detección**.
- Para ajustar el aviso de nuevos avistamientos, abre **Ajustes → Seguridad → Alertas sonoras**. **Probar sonido** reproduce el tono con el volumen elegido. La vibración se configura por separado en Visión.
- Al enviar una pregunta al **Asistente (F6)**, el proveedor seleccionado recibe un resumen de hasta 10 avistamientos recientes. Incluye la hora, la confianza y las coordenadas redondeadas a tres decimales cuando hay posición. Las fotos quedan en el equipo.

## Qué modelo elegir

En **F2 → Tienda de modelos** hay **13 fichas** en una instalación limpia. Doce ofrecen **23 variantes descargables**. BAMBI solo admite la importación de un archivo térmico verificado. Los filtros **En directo**, **Foto** y **ONNX local** separan los usos y las fuentes. **Instalados** incluye los pesos inactivos.

| Modelo | Imagen y tarea | Variantes |
|---|---|---|
| YOLO26 | Vídeo RGB de fauna, personas y vehículos | N, S, M, L y X en FP16 y FP32 |
| MegaDetector V6 MIT | Vídeo RGB de fauna, personas y vehículos | ONNX de Cometa · 29 MB |
| RF-DETR Medium | Vídeo RGB de fauna, personas y vehículos | ONNX de Cometa · 132 MB |
| UWyo · Wildlife | Fauna de Norteamérica en vídeo RGB | 26 clases · 38 MB |
| Fire & Smoke | Fuego y humo en vídeo RGB | 9,8 MB |
| YOLO26s · Wildfire Smoke | Humo en vídeo RGB | 38 MB |
| YOLO11n · FireSmockDetect | Humo en vídeo RGB | 11 MB |
| YOLO26 · Thermal Fire | Fuego en imágenes térmicas | 38 MB |
| DeepForest | Copas de árboles en vistas aéreas | 129 MB |
| DINOv2 · French Trees | Foto cercana de un árbol, 71 especies y otra categoría | 43 MB |
| PlantVillage · EfficientNetV2 | Foto de una hoja, 38 combinaciones de cultivo y estado | INT8 · 21 MB y FP32 · 81 MB |
| ConvNeXt · European Birds | Foto de un ave, 50 especies europeas | INT8 · 34 MB y FP32 · 112 MB |
| BAMBI | Fauna en imágenes térmicas | Solo **Importar ONNX** |

### Elegir y descargar

![Visión con las pestañas de vídeo, tienda y ejemplos](img/grafito/vision.webp)

1. Para empezar con una cámara RGB, abre **YOLO26 → Ver opciones** y selecciona **N FP16** (unos 5 MB). También puedes usar **F2 → En directo → Descargar RGB**. Cuando solo existe una variante, puedes pulsar **Descargar** directamente en la lista. **Volver a la tienda** conserva la búsqueda.
2. Consulta **Este equipo**. La recomendación se calcula en segundo plano a partir de la memoria libre y los núcleos del procesador. Puedes probar un peso aunque la estimación sea desfavorable. El tamaño mostrado corresponde al archivo en disco.
3. Pulsa **Descargar**. Puedes cancelar durante la transferencia. Si el primer peso queda activo y tiene imagen de ejemplo, Cometa lanza automáticamente una prueba local. **Peso activo** identifica la variante elegida dentro de esa familia. Descargar otra deja la anterior seleccionada. Cambia con **Usar este peso**.
4. Si necesitas detección en vídeo, elige **Usar en directo** en la ficha de un detector compatible. Para una foto, pulsa **Analizar foto** y elige un JPG o PNG. **Fotograma** utiliza la imagen actual del vídeo. Los clasificadores de foto proponen hasta tres etiquetas para la imagen.

### Probar con imágenes

**Ejemplos** contiene imágenes de referencia. **Probar** ejecuta el modelo activo en este equipo. El resultado incluye el proveedor de ejecución y la mediana de tres mediciones. Esa cifra mide tiempo de cálculo. La calidad de las predicciones se evalúa aparte con imágenes representativas.

Para comparar las dos variantes de **Aves europeas**, abre **Foto → ConvNeXt**. Descarga INT8, prueba la [foto de carbonero común](../crates/cometa/assets/demo/great-tit.jpg) y anota el resultado. Descarga FP32, pulsa **Usar este peso** y repite la prueba con la misma imagen. La etiqueta de referencia es `Great tit`. Centra el ave en las fotos propias porque el clasificador usa un recorte central.

**Thermal Fire** y **BAMBI** requieren imágenes térmicas. Sus fichas omiten **Probar** con una foto RGB. Usa **Analizar foto** con una captura térmica compatible o **Fotograma** con la fuente térmica conectada.

[![Resultado de una prueba local con la fotografía de un carbonero común](img/grafito/bird-trial.webp)](img/grafito/model-store.gif)

La imagen muestra una ejecución real de INT8 con el ejemplo incluido. A la derecha aparecen las tres primeras predicciones para el recorte central. Los porcentajes corresponden a esta foto. La mediana de tiempo depende del equipo. [Ver la secuencia completa](img/grafito/model-store.gif).

### Verificar, reparar y actualizar

- **Verificar archivos** vuelve a comprobar los pesos activos e inactivos en segundo plano, incluidos los que faltan pero conservan su registro de descarga. En la vista **En directo** la acción se llama **Verificar**.
- Si aparece **Integridad incorrecta**, pulsa **Reparar**. Comprueba qué variante se ha marcado y elige **Volver a descargar**. Repite la verificación si hay varios archivos afectados. Cometa comprueba el sustituto antes de reemplazar la copia local. **Eliminar peso** permite quitar una variante por separado.
- **Buscar actualización** comprueba la variante elegida y puede descargar una revisión nueva. Para 21 variantes, Cometa consulta la revisión actual en Hugging Face y comprueba su tamaño y SHA-256. Para MegaDetector V6 MIT y RF-DETR Medium, usa las [conversiones de Cometa](model-exports.md) en un paquete de GitHub con versión, tamaño y SHA-256 fijados en la aplicación.
- **Importar ONNX** reconoce los [archivos de referencia](MODELO-REGISTRO.md) por su SHA-256. Si lo haces desde una ficha, el archivo debe corresponder a esa familia. Para BAMBI se necesita la copia local correcta. Si la carpeta contiene una copia dañada con el mismo nombre, retírala antes de importar.
- Si las acciones de archivos aparecen deshabilitadas durante una conexión real, termina la sesión y desconecta el dron antes de cambiar los pesos.

### Carpetas y motores

| Qué | Dónde |
|---|---|
| ONNX Runtime | `onnxruntime.dll` en Windows, `libonnxruntime.dylib` en macOS o la ruta indicada en `ORT_DYLIB_PATH` |
| DirectML (Windows, opcional) | `DirectML.dll` junto al ejecutable |
| Modelos | `models/` junto al ejecutable o en la carpeta de configuración al usar la app de macOS. Se puede cambiar con `COMETA_MODELS_DIR` |
| Catálogo | Integrado en Cometa. Se amplía con `models/manifest.json` o `COMETA_MANIFEST` |

1. Comprueba el archivo. **Verificado** indica coincidencia con el SHA-256. **Local · sin hash** indica que falta una referencia. Si hay un error de integridad, el modelo queda fuera de uso.
2. Comprueba el motor. El nombre del proveedor en la biblioteca indica que se ha cargado. En Windows se intenta DirectML y hay una ruta CPU. Un archivo correcto puede necesitar bibliotecas adicionales.
3. Comprueba el análisis. Activa la detección sobre el vídeo y observa la frecuencia de inferencia. En **Vigilancia**, el modelo RGB reconoce grupos de animales, personas y vehículos. BAMBI se entrenó para imagen térmica y no se ha validado en vídeo RGB.

### Formato del modelo

- Una entrada ONNX RGB en orden de canales, altura y anchura, con forma `[1, 3, imgsz, imgsz]`.
- YOLO26n de flotek y las conversiones de MegaDetector y RF-DETR usan seis columnas. Los pesos YOLO26 de ONNX Community entregan `logits` y `pred_boxes`. DeepForest entrega cajas y puntuaciones por separado. Los dos detectores de humo de una clase usan el adaptador `yolo-single-raw`.
- Los detectores admiten `letterbox114` o `stretch_imagenet_in_graph`. Las fichas de foto con `center_imagenet` usan un recorte central y normalización ImageNet. El motor calcula las tres sugerencias con mayor puntuación.
- El manifiesto rechaza campos desconocidos en las fichas. Si `manifest.json` es inválido, Cometa usa el catálogo integrado. Consulta el aviso en **Visión → Avanzado · umbral**. Reinicia la aplicación después de editar el manifiesto.
- Cada descarga guarda su revisión y SHA-256 en un registro junto al archivo. Las revisiones que difieren del manifiesto integrado pasan además una comprobación local con ONNX Runtime antes de instalarse.

El [registro de modelos](MODELO-REGISTRO.md) describe el esquema completo del manifiesto, la incorporación de un modelo y las licencias declaradas.

## Ajustes

| Ajuste | Dónde | Por defecto |
|---|---|---|
| Activar detección | F2 → En directo | apagada |
| Umbral de confianza | Visión → Avanzado · umbral (rango 0,05–0,95, paso 0,05) | 0,25 |
| Vibración del mando al avistar | Visión | activada (depende de que el mando la soporte) |
| Modo de detección | Visión | Vigilancia |
| Modelos activos | Visión → En directo | Según el catálogo disponible y la selección guardada |

- **Vigilancia** admite YOLO26 RGB, MegaDetector V6 MIT y RF-DETR Medium para fauna, personas y vehículos. UWyo proporciona etiquetas de fauna norteamericana. BAMBI requiere una fuente térmica.
- **Censo** utiliza DeepForest para localizar posibles copas.
- **Incendio** admite Fire & Smoke para fuego y humo, Wildfire Smoke y FireSmockDetect para humo, y Thermal Fire para fuego en termografía. Revisa cada aviso y ten en cuenta que el modelo puede omitir eventos.

Con varios modelos marcados, las cajas se suman en el mismo lienzo. La frecuencia de análisis se reparte entre los modelos.

También hay un botón **MARCAR AVISTAMIENTO**, que guarda la foto del fotograma actual con las cajas vigentes (origen `manual`, confianza 1,0). Está desactivado sin vídeo.

## Cómo se confirma un avistamiento

En la revisión de desarrollo, un aviso de Visión indica una posible detección. Puede haber errores incluso si la caja se mantiene durante varios fotogramas. Una caja confirmada significa que el algoritmo la ha visto varias veces. La foto y el GPS describen la cámara. No se conoce la posición del objeto.

1. Cometa toma la imagen más reciente, sin cola. El objetivo es analizar 12 imágenes por segundo. El indicador muestra la frecuencia real. Una imagen congelada no aporta más votos. Se descartan resultados y avisos que llegan más de 500 ms después de la captura o que no corresponden a la resolución actual. Una interrupción del vídeo o un cambio de fuente reinicia el seguimiento.
2. Adapta la imagen al tamaño de entrada del modelo. Según la ficha, añade márgenes o estira la imagen.
3. ONNX Runtime ejecuta los modelos por turnos. Si falla una inferencia, el detector puede devolver cero cajas sin emitir un aviso.
4. Cometa descarta las cajas por debajo del umbral y recorta las restantes a los límites del fotograma. Para contar votos de la misma clase conserva la caja de mayor confianza si el solapamiento es muy alto o una está casi contenida en la otra. Dos objetos muy juntos pueden confundirse.
5. Una detección se confirma cuando aparece en **3 de las últimas 5 inferencias**. Las cajas se asocian por IoU ≥ 0,3. Si no se alcanza ese solapamiento se comprueban la distancia entre centros y la escala. Un cambio de diagonal superior al doble impide la asociación por centro. Un encuentro sin verse durante 8 s se cierra, y uno confirmado que reaparece dentro de esa gracia no genera aviso nuevo.
6. Un encuentro nuevo con GPS se fusiona con uno cerrado a ≤ 15 m (haversine) y ≤ 90 s. Cada registro cerrado solo se puede asignar a una pista a la vez. Sin posición no hay fusión por distancia.
7. Al confirmar un avistamiento, Cometa muestra el aviso y pone en cola la foto con cajas, la miniatura y el JSON. En una fusión, solo reemplaza la foto si mejora la confianza. La detección se avisa aunque no haya almacenamiento. Al marcar una foto aparece **Guardando foto…** hasta que termine la escritura. Si falla, aparece **No se pudo guardar el avistamiento** y se registra el error sin incluir rutas privadas.

### Ensayo local con el vídeo incluido

Se compararon cuatro pesos del catálogo sobre el mismo vídeo de 30 segundos. Se revisaron las escenas a mano y se analizaron 360 imágenes por modelo, a 12 muestras por segundo de vídeo, con umbral 0,25 y ONNX Runtime en CPU. El seguimiento se mantuvo entre escenas. Se ejecutó sin cámara, sin conexión a una aeronave y sin usar la guía del vídeo. Se ajustó la asociación de cajas al observar duplicados en este material. **Es una prueba de regresión sobre el mismo clip, sin validación independiente de precisión.**

Cada celda indica fotogramas con la clase confirmada sobre el total del tramo. En negativos se cuenta cualquier clase confirmada por el modelo. Un aviso nuevo se cuenta al abrir una pista, una sola vez aunque siga siendo visible.

| Modelo | Bosque sin humo ni fauna, 0–10 s | Bisonte, 10–20 s | Humo, 20–24 s | Humo y fuego, 24–30 s | Avisos fuera de su escena |
| --- | ---: | --- | --- | --- | ---: |
| YOLO26n RGB | 0/120 | Animal 117/120 | 0/48 | 0/72 | 0 |
| Fire & Smoke | 0/120 | Humo 8/120 | Humo 46/48 | Humo 72/72, fuego 70/72 | 1 |
| YOLO11n FireSmockDetect | 1/120 | Humo 49/120 | Humo 48/48 | Humo 72/72 | 2 |
| YOLO26s Wildfire Smoke | 24/120 | Humo 1/120 | Humo 3/48 | Humo 72/72 | 3 |

YOLO26n contó al bisonte una vez en vez de dos. Fire & Smoke marcó humo erróneamente a los 18,417 s y abrió otra pista al aparecer el humo real a los 20,167 s. Antes del ajuste, esa segunda pista heredaba la confirmación del falso positivo. A los 24,167 s hubo dos avisos de fuego en zonas distintas. Los instantes son posiciones dentro del vídeo, sin medición de latencia de extremo a extremo. El ensayo cuenta eventos del detector. La demo conserva desactivados el guardado y la vibración.

Para repetir la [prueba de vídeo](../crates/core/tests/vision_field.rs) se necesita FFmpeg en el PATH, ONNX Runtime y los cuatro archivos exactos de [models/manifest.json](../models/manifest.json). El ensayo verifica los SHA-256 antes de cargar cada uno. No descarga modelos ni utiliza credenciales.

```sh
COMETA_QA_MODELS="/ruta/a/los/cuatro/pesos" ORT_DYLIB_PATH="/ruta/a/la/biblioteca/onnxruntime" \
  cargo test --release --locked -p cometa-core --test vision_field -- --ignored --nocapture
```

## Dónde se guarda

Cometa guarda los avistamientos en la carpeta de vuelos. Tiene prioridad la carpeta elegida en Ajustes, seguida de `COMETA_FLIGHTS` y de la carpeta `cometa` de la primera unidad extraíble. Si no encuentra una unidad o no puede crear la carpeta, usa la ubicación local. Consulta las [rutas por plataforma](instalar.md).

```
<carpeta de vuelo>/
└── avistamientos/
    └── <sesión AAAA-MM-DD_HHMMSS>/
        ├── 001.png        foto con las cajas pintadas (ámbar: auto, blanco: manual)
        ├── 001-mini.png   miniatura 176×112
        └── 001.json       id, session, ts, lat, lon, height_m, conf,
                           threshold, source, model, frame [w,h], boxes
```

- `lat` y `lon` requieren coordenadas válidas y satélites en una sesión activa. Se descartan la pareja 0,0 y las posiciones caducadas. Sin posición, ambos campos quedan a `null`. Una latitud o longitud cero es válida. El punto representa al receptor cuando se hizo la observación.
- Las escrituras son atómicas (fichero temporal y renombrado), en un hilo aparte.
- El campo `model` registra los detectores activos en los avisos automáticos y `Manual` en las marcas del usuario. Con varios modelos se guarda la lista de identificadores separada por `+`.
- En **F4 → Misiones** puedes revisar la galería, localizar los avisos con GPS y [exportar PDF y GeoJSON](field-preview.md#misiones-y-mapas-sin-conexión). La vista **Gráficas** mantiene la lista de la sesión.

## Límites

- **Experimental.** Las pruebas de ejemplo no miden aciertos en vuelo real. Verifica las predicciones antes de utilizarlas.
- Las cajas se filtran por clase antes del seguimiento. Las clases de cada detector se convierten al vocabulario compartido. Un mapeo incorrecto en el catálogo puede producir etiquetas erróneas.
- El verdor relativo de DeepForest depende de la luz. French Trees, PlantVillage y European Birds requieren primeros planos. Los clasificadores pueden proponer una de sus etiquetas aunque la especie esté fuera del catálogo.
- **Licencias de los pesos.** Cada modelo tiene sus propias condiciones. Consulta el [registro](MODELO-REGISTRO.md), los [avisos de las conversiones](model-notices.txt) y [los créditos de terceros](../THIRD-PARTY.md).

## Demo

Con **F9** o `cometa.exe --demo` se vuela un dron simulado que arranca en vuelo estacionario, sobre la ortofoto PNOA del IGN. **Ver ejemplos de visión** abre los capítulos **Bosque**, **Fauna** e **Incendio**. Durante esos clips se ocultan los instrumentos de vuelo. **GUÍA** identifica las anotaciones sincronizadas, que se ocultan al activar la detección. Las cajas de Visión se calculan sobre la imagen mediante ONNX. La demo no registra avistamientos ni activa la vibración por detección. Prueba **Fauna** con YOLO26n para comparar ambos modos.

## Más información

- [Recorrido de la interfaz](uso.md)
- [Manifiesto, modelos y licencias](MODELO-REGISTRO.md)
- [Instalación y rutas de los archivos](instalar.md)
