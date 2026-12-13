# Visión (FAUNA)

La pestaña **VISIÓN** (atajo **F2**) ejecuta un detector ONNX sobre el vídeo en vivo y guarda foto, posición y JSON de cada avistamiento. En el código y en documentos antiguos se sigue llamando FAUNA.

![Pestaña Visión sin modelos, con Descargar RGB, Importar ONNX y los motores pendientes de instalar](img/vision-ajustes.jpg)

> **Experimental**. La detección empieza apagada. Desde la 0.8.0 los modelos se descargan en la **Tienda de modelos** (F2). Consulta la [guía de campo](field-preview.md#comprobación-de-visión).

## Qué hace y qué no

- **Informa, nunca toca el vuelo.** La detección solo dibuja cajas, avisa y guarda avistamientos. No envía órdenes al dron ni cambia sticks, modos o seguridad.
- Funciona sobre el vídeo en vivo del dron y también sobre una capturadora HDMI (vídeo externo).
- Si el modelo o la biblioteca no cargan, Cometa sigue funcionando sin cajas. El motivo aparece en un chip «no disponible: …» (por ejemplo «modelo no encontrado» u «onnxruntime no carga»).
- No hay aviso sonoro. El ajuste `detect_sound` existe en `settings.json`, pero ningún código lo usa.
- El asistente (F7) no ve imágenes ni controla nada, pero si lo activas recibe en su contexto un resumen en texto de los últimos 10 avistamientos (con posición aproximada) y lo envía a tu proveedor LLM.

## Qué necesitas y dónde ponerlo

Cada versión publica solo `cometa.exe` y su `.sha256`. **No incluye modelos ni bibliotecas de inferencia.** Los modelos se descargan desde la Tienda de modelos. ONNX Runtime y DirectML se colocan junto al exe.

| Qué | Dónde |
|---|---|
| ONNX Runtime | `onnxruntime.dll` (Windows) o `libonnxruntime.dylib` junto al exe, o la ruta indicada en la variable `ORT_DYLIB_PATH` |
| DirectML (Windows, opcional) | `DirectML.dll` junto al exe |
| Modelos `.onnx` | carpeta `models/` junto al exe (se cambia con `COMETA_MODELS_DIR`) |
| Catálogo | Incluido en Cometa. Puede ampliarse con `models/manifest.json` o `COMETA_MANIFEST`. |

**F2 → Tienda de modelos** ofrece cinco fuentes y no descarga nada hasta que pulsas. Cada descarga consulta la última revisión publicada en Hugging Face y comprueba el tamaño y el SHA-256 que el repositorio publica para esa revisión. Si ese SHA-256 ya figura en el catálogo incorporado en el ejecutable, el archivo se guarda directamente; si es nuevo, Cometa hace antes una inferencia de prueba. YOLO26 tiene cinco tamaños (n, s, m, l y x) y PlantVillage dos (FP32 e INT8). Bajo el selector, la línea **Este equipo** calcula en segundo plano, con la memoria libre y los núcleos, si el tamaño elegido es **Recomendado** o **Viable**, o si hay **Poca memoria libre**. Es una estimación optimista: puedes probar cualquier tamaño. **Probar** usa la imagen de ejemplo. **Analizar foto** abre una imagen local y **Fotograma** toma la imagen de vídeo actual. La prueba muestra las predicciones, el proveedor y la mediana de tres ejecuciones en este equipo.

![Tienda de modelos con dos modelos descargados y verificados, sus pruebas locales y los que faltan por descargar](img/tienda-modelos.jpg)

**F2 → En directo → Descargar RGB** obtiene la última revisión de [YOLO26n](https://huggingface.co/flotek/yolo26n-onnx) por HTTPS. **Importar ONNX** solo admite un archivo que coincida por SHA-256 con una referencia incluida. **Verificar** relee la carpeta y vuelve a preparar los motores. El instalador no sobrescribe un archivo diferente con el mismo nombre.

1. Comprueba el archivo. **Verificado** indica coincidencia con el SHA-256. **Local · sin hash** indica que falta una referencia. Si hay un error de integridad, el modelo queda fuera de uso.
2. Comprueba el motor. El nombre del proveedor en la biblioteca indica que se ha cargado. En Windows se intenta DirectML y hay una ruta CPU. Un archivo correcto puede necesitar bibliotecas adicionales.
3. Comprueba el análisis. Activa la detección sobre el vídeo y observa la frecuencia de inferencia. En **Vigilancia**, el modelo RGB reconoce grupos de animales, personas y vehículos. BAMBI se entrenó para imagen térmica y no se ha validado en vídeo RGB.

### Formato del modelo

- Una entrada ONNX RGB en orden de canales, altura y anchura, con forma `[1, 3, imgsz, imgsz]`.
- En YOLO y RF-DETR se espera una salida de seis columnas con las coordenadas de la caja, su puntuación y la clase. El modelo debe incluir NMS. DeepForest entrega cajas y puntuaciones en tensores separados.
- Los detectores admiten `letterbox114` o `stretch_imagenet_in_graph`. Las fichas de foto con `center_imagenet` usan un recorte central y normalización ImageNet. El motor calcula las tres sugerencias con mayor puntuación.
- El manifest rechaza campos desconocidos. Si `manifest.json` existe pero es inválido, se ignora y el aviso «manifest ignorado: …» aparece en VISIÓN › Avanzado · umbral (plegado por defecto). Los cambios del manifest exigen reiniciar.
- Ocho fichas incluyen SHA-256. Las cinco descargables comprueban también el tamaño y el SHA-256 que publica Hugging Face para la última revisión, y Cometa guarda esa revisión junto al archivo; el ejecutable no la fija.

El esquema completo del manifest, cómo añadir un modelo y las consideraciones de licencia están en [MODELO-REGISTRO.md](MODELO-REGISTRO.md).

## Ajustes

| Ajuste | Dónde | Por defecto |
|---|---|---|
| Activar detección | VISIÓN (o el cubo VISIÓN del raíl izquierdo) | apagada |
| Umbral de confianza | VISIÓN › Avanzado · umbral (rango 0,05–0,95, paso 0,05) | 0,25 |
| Vibración del mando al avistar | VISIÓN | activada (depende de que el mando la soporte) |
| Modo de detección | VISIÓN | Vigilancia |
| Modelos activos | VISIÓN, tarjetas seleccionadas con un punto | Según el catálogo disponible y la selección guardada |

**Vigilancia** usa YOLO26n para agrupar personas, animales y vehículos. **Censo** utiliza DeepForest para detectar copas. **Incendio** utiliza Fire & Smoke. Los modos seleccionan un detector compatible cuando está instalado. Desde la tienda, **Usar en directo** activa el detector y su modo.

Con varios modelos marcados, las cajas se suman en el mismo lienzo. Cada uno recibe menos análisis por segundo, no más.

También hay un botón **MARCAR AVISTAMIENTO**, que guarda la foto del fotograma actual con las cajas vigentes (origen `manual`, confianza 1,0). Está desactivado sin vídeo.

## Pipeline

1. **Fotograma.** Se toma siempre el fotograma vigente, sin cola, a unos 12 Hz como objetivo. El chip muestra los fps reales.
2. **Letterbox.** Se reescala al `imgsz` del modelo (o se estira, según su preprocesado).
3. **ONNX.** Inferencia con DirectML o CPU. Las inferencias del proceso se serializan con un cerrojo global. Si ningún modelo carga al activar la detección, queda «no disponible: motivo». Un fallo de inferencia en marcha no se avisa: ese modelo devuelve cero cajas.
4. **Filtro.** Se descartan las cajas por debajo del umbral y se recortan al fotograma.
5. **Confirmación N de M.** Una detección se confirma cuando aparece en **3 de las últimas 5 inferencias**. Las cajas se asocian por IoU ≥ 0,3 o, si no, por distancia entre centros. Un encuentro sin verse durante 8 s se cierra, y uno confirmado que reaparece dentro de esa gracia no genera aviso nuevo.
6. **Fusión por distancia.** Un encuentro nuevo con GPS se fusiona con uno cerrado a ≤ 15 m (haversine) y ≤ 90 s. Sin posición no hay fusión por distancia.
7. **Registro.** Al confirmar, Cometa guarda foto con cajas, miniatura y JSON, muestra el aviso «VISIÓN: N avistamiento(s) · foto guardada» y hace vibrar el mando. En una fusión, solo se reemplaza la foto si la confianza nueva es mayor.

## Dónde se guarda

Todo cuelga de la carpeta de datos de vuelo. Su prioridad es: ajuste manual (`flights_dir_override`) → variable `COMETA_FLIGHTS` → primera unidad extraíble (`<unidad>\cometa`) → `Documentos\cometa-rs` (Windows) o `~/.cometa-rs` (o `COMETA_HOME` si está definida). `<unidad>\cometa` es solo Windows.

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

- **Experimental.** El repositorio no incluye pesos ni métricas de ningún modelo; no hay validación de aciertos con el dron real. No cuentes con una tasa de aciertos concreta.
- Las cajas se filtran por clase antes del seguimiento. Las clases de cada detector se convierten al vocabulario compartido. Un mapeo incorrecto en el catálogo puede producir etiquetas erróneas.
- El verdor relativo de DeepForest depende de la luz. French Trees y PlantVillage requieren primeros planos de árboles u hojas de cultivo. Sus sugerencias deben verificarse. La ficha M1 y las fichas antiguas M2, M3 y M4 siguen sin una versión de pesos verificada aquí; M2, M3 y M4 además no tienen motor compatible.
- **Sin sonido.** Solo toast y vibración.
- **Licencias de los pesos.** Cada modelo trae la suya (por ejemplo YOLO de Ultralytics es AGPL-3.0; MegaDetector, MIT). Cometa es GPL-3.0-only y no distribuye pesos. Consulta [MODELO-REGISTRO.md](MODELO-REGISTRO.md) y [THIRD-PARTY.md](../THIRD-PARTY.md) antes de redistribuir ninguno.

## Demo

Con **F9** o `cometa.exe --demo` se vuela un dron simulado que arranca en vuelo estacionario, sobre la ortofoto PNOA del IGN. **Ver ejemplos de visión** abre los capítulos **Bosque**, **Fauna** e **Incendio**; sobre esos clips se ocultan los instrumentos de vuelo. **GUÍA** identifica las anotaciones sincronizadas, que se ocultan al activar la detección. Las cajas de Visión se calculan sobre la imagen mediante ONNX. La demo no registra avistamientos ni activa la vibración por detección. Prueba **Fauna** con YOLO26n para comparar ambos modos.

## Más información

- [uso.md](uso.md): recorrido de la interfaz.
- [MODELO-REGISTRO.md](MODELO-REGISTRO.md): manifest, modelos y licencias.
- [instalar.md](instalar.md): qué archivos van junto al exe.
