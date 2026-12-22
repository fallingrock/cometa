# Licencias de terceros

Cometa se distribuye bajo **GPL-3.0-only** (ver `LICENSE`). Usa este software de terceros:

## Vídeo de la demo de campo

field.mp4 es un montaje de fragmentos recortados, sin sonido, escalados a
960 × 540 y recodificados a 24 fps. Las anotaciones las añade Cometa durante la
reproducción. Las fuentes y sus autores originales son los siguientes.

- 00–10 s · [Aerial views of a forest in Belarus](https://commons.wikimedia.org/wiki/File:Aerial_views_of_a_forest_in_Belarus.webm), Vladislav Sanikovich, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
- 10–20 s · [Bison Wallowing](https://commons.wikimedia.org/wiki/File:Bison_Wallowing_%2816435120353%29.webm), U.S. Fish and Wildlife Service, Midwest Region, dominio público.
- 20–24 s · [Hess Fire](https://commons.wikimedia.org/wiki/File:Hess_Fire.webm), BLM Alaska, Upper Yukon Zone, dominio público.
- 24–30 s · [Wildfires 101 · Day b roll](https://svs.gsfc.nasa.gov/14286/), NASA’s Goddard Space Flight Center.

Los créditos no implican respaldo de los autores a Cometa.

## Incluido en el ejecutable

- **Ortofoto PNOA** bajo el simulador de la demo: tres mosaicos de una dehesa al norte
  de Madrid (`crates/core/assets/demo-ortho-z*.jpg`), del servicio WMTS PNOA-MA del
  [IGN / CNIG](https://pnoa.ign.es/web/portal/pnoa-imagen/visualizadores-y-servicios-web),
  [CC BY 4.0 scne.es](https://www.scne.es/). Cometa muestra el crédito «PNOA · IGN / CNIG ·
  CC BY 4.0 scne.es» sobre el vídeo del simulador. Los regenera
  `scripts/build-demo-ortho.py`.
- **Modelo de terreno MDT05** de la demo 3D: rejilla de 241×241 celdas de 5 m sobre
  ±600 m del punto de inicio (`crates/core/assets/demo-terrain.bin`, con la lista de
  árboles detectados en la ortofoto `demo-trees.csv`), del servicio WCS INSPIRE MDT del
  [IGN / CNIG](https://servicios.idee.es/wcs-inspire/mdt) (cobertura `Elevacion4258_5`,
  PNOA-LiDAR), [CC BY 4.0 scne.es](https://www.scne.es/). Cometa muestra el crédito
  «MDT · IGN · CC BY 4.0 scne.es» junto al de PNOA sobre el vídeo del simulador. Los
  regenera `scripts/build-demo-world.py`.
- **Interfaz**. Preact y Preact Signals (MIT) y MapLibre GL JS (BSD de 3 cláusulas). Los avisos
  completos están en [interface-licenses.md](crates/cometa/assets/ui/interface-licenses.md), que
  se genera al compilarla. Los estilos parten de Tailwind CSS (MIT, © Tailwind Labs, Inc.).
- **Big Shoulders** (titulares y cifras). © 2019 The Big Shoulders Project Authors,
  https://github.com/xotypeco/big_shoulders.
  [SIL Open Font License 1.1](crates/cometa/assets/fonts/OFL-BigShoulders.txt).
- **Inter** (panel web). © 2020 The Inter Project Authors. Inter a 14 pt ópticos,
  pesos 400, 500, 600 y 700, generados con FontTools a partir de
  [Google Fonts](https://github.com/google/fonts/tree/main/ofl/inter).
  [SIL Open Font License 1.1](crates/cometa/assets/fonts/OFL-Inter.txt).
- **Lucide**. Iconos de la cabina y del menú con [licencias ISC y MIT](crates/cometa/assets/grafito/Lucide.txt).
- **Geist y Geist Mono** (interfaz y grabación). SIL Open Font License 1.1.
  © The Geist Project Authors, https://github.com/vercel/geist-font. El texto
  completo está en `crates/cometa/assets/fonts/OFL.txt` y se ve en AJUSTES ›
  Acerca de.
- **Crates de Rust** (wry, tao, muda, tungstenite, tokio, reqwest, rustls, serde, sha2, qrcode, ort,
  btleplug, windows, image, ab_glyph, pmtiles y el resto de `Cargo.lock`). Casi todos son MIT o
  Apache-2.0. Para listarlos con su licencia: `cargo tree` o `cargo about`.

## Bibliotecas y herramientas incluidas

- **FFmpeg 9.1 para Windows**, build «win64-gpl-shared» de BtbN
  (https://github.com/BtbN/FFmpeg-Builds). Es una build **GPL**; su código
  fuente está en https://github.com/FFmpeg/FFmpeg y la build exacta que usa la
  CI está fijada en `.github/workflows/build-artifact.yml`. El paquete portátil usa las DLL de esa misma compilación e incluye su licencia.
- **FFmpeg 9.1 para Mac**. La descarga oficial de Apple Silicon enlaza las bibliotecas dinámicas de FFmpeg bajo LGPL 2.1 o posterior. El paquete contiene el código fuente original (sin modificar), la licencia y las instrucciones de compilación en `Cometa.app/Contents/Resources/Licenses`; el parche de `avfoundation` aplicado al compilar (`a0058c20`: interrupciones, primer fotograma y desconexión USB) se incluye como `FFmpeg-patches.txt`. This software is based in part on the work of the Independent JPEG Group.
- **ONNX Runtime 1.32.0** para CPU, MIT, © Microsoft Corporation. El [paquete oficial](https://pypi.org/project/onnxruntime/1.32.0/) se verifica por SHA-256. Los paquetes de Windows y Mac incluyen la licencia y los avisos de terceros.
- **DirectML** (`DirectML.dll`). Opcional, se obtiene por separado bajo la licencia de Microsoft
  que acompaña al paquete NuGet `Microsoft.AI.DirectML`.

## Modelos de detección (VISIÓN)

Los instaladores de Cometa no incluyen pesos. La tienda ofrece 21 archivos desde la última revisión del repositorio de Hugging Face correspondiente y [dos conversiones ONNX](docs/model-exports.md) alojadas en una publicación opcional de GitHub. En ambos casos comprueba el tamaño y el SHA-256. Para las conversiones, los valores de referencia están fijados en Cometa.

[YOLO26n de flotek](https://huggingface.co/flotek/yolo26n-onnx) declara AGPL-3.0.
[YOLO26 s, m, l y x de onnx-community](https://huggingface.co/onnx-community/yolo26s-ONNX)
no declaran licencia. Son conversiones de Ultralytics YOLO26, que es AGPL-3.0.

Las conversiones de [MegaDetector V6 MIT](https://github.com/microsoft/MegaDetector) y [DroneMegaDetector RF-DETR](https://github.com/ConservationDronesAI/DroneMegaDetector) incluyen sus [avisos de licencia y atribución](docs/model-notices.txt) en el paquete de modelos. El registro de [PyTorch Wildlife](https://zenodo.org/records/15398270) utiliza CC BY 4.0.

## Wildlife and fire models in 1.3

- [UWyo Wildlife](https://huggingface.co/UWyo/wildlife-north-american-wildlife) and [Wildfire Smoke](https://huggingface.co/kenantabak/yolo26s-wildfire-smoke-early-detection-tr) list CC BY 4.0 in their model cards and AGPL-3.0 in the ONNX metadata. Cometa fetches them from the authors. Consult the authors before redistribution.
- [FireSmockDetect v6A](https://huggingface.co/TianchenGuan/FireSmockDetect-models) and [Thermal Fire](https://huggingface.co/lukasiktar11/thremal-fire-detector) list AGPL-3.0.
- [ConvNeXt European Birds](https://huggingface.co/lakhaniabhi/convnext-tiny-european-birds) lists MIT. Both variants use the same 50 labels.
- [Great tit](https://commons.wikimedia.org/wiki/File:20220713-great-tit.jpg) by Jethro Busby, [CC0](https://creativecommons.org/publicdomain/zero/1.0/). The 960-pixel Wikimedia preview is included as `great-tit.jpg` for offline tests.

## Field catalogue in 0.8

The stills named frame-*.jpg are extracted from the credited field.mp4 above.
The unmodified [apple scab photograph](https://raw.githubusercontent.com/spMohanty/PlantVillage-Dataset/master/raw/color/Apple___Apple_scab/00075aa8-d81a-4184-8541-b692b78d398a___FREC_Scab%203335.JPG)
comes from PlantVillage, Mohanty, Hughes & Salathé. The
[dataset card](https://huggingface.co/datasets/mohanty/PlantVillage)
lists [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/) for the photo.

Weights are separate, optional user downloads. For the models below, pressing Download reads the latest revision, byte count and SHA-256 from Hugging Face. Cometa verifies the file and keeps those values in a receipt next to it.

- [Fire & Smoke](https://huggingface.co/DarshanM0di/fireandsmoke) has conflicting metadata. The graph identifies AGPL-3.0 and the repository lists MIT. Review before redistribution.
- [DeepForest ONNX](https://huggingface.co/lambdaz2404/aerial-tree-detection-and-counting-deepforest) lists MIT.
- [French Trees](https://huggingface.co/Maximaxou2/french-trees-vit-small) lists CC BY-NC 4.0. The ordered species names and temperature come from its configuration.
- [PlantVillage EfficientNetV2](https://huggingface.co/baovm/plantvillage-efficientnetv2s) provided the class order for the former leaf-photo card. Its weights repository does not specify a license, so the card was removed from the 1.6.0 store. Check with the author before any future redistribution.

## Offline maps

The site videos and Map Studio screenshots show a simulated flight and route over
[PNOA imagery](https://pnoa.ign.es/web/portal/pnoa-imagen/visualizadores-y-servicios-web)
from IGN/CNIG, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) via scne.es.
The example images in `field-missions.jpg` and `field-store.jpg`
are stills from the credited field video. The app retrieves map sheets only on request.
Regional satellite imagery and topographic maps use IGN/CNIG services.
The Catalan land-cover layer uses [ICGC, Cobertes del sòl 2024](https://www.icgc.cat/es/Geoinformacion-y-mapas/Servicios-en-linea-Geoservicios/WMS-Cubiertas-del-suelo),
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Offline vector maps are extracted on request from the [Protomaps daily builds](https://maps.protomaps.com/builds/).
Map data © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright),
available under the [Open Database License 1.0](https://opendatacommons.org/licenses/odbl/1-0/).
The map shows this attribution. The world overview and the offline city search bundled in the
executable come from [Natural Earth](https://www.naturalearthdata.com/) (public domain),
built with `scripts/build-overview.py`.
