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

- **Noto Sans SC**. Subconjunto tipográfico para la interfaz de Cometa,
  generado a partir de [Google Fonts](https://github.com/google/fonts/tree/main/ofl/notosanssc),
  peso 450. SIL Open Font License 1.1 en crates/cometa/assets/fonts/OFL-SC.txt.
- **Geist y Geist Mono** (fuentes de la interfaz). SIL Open Font License 1.1.
  © The Geist Project Authors, https://github.com/vercel/geist-font. El texto
  completo está en `crates/cometa/assets/fonts/OFL.txt` y se ve en AJUSTES ›
  Acerca de.
- **Crates de Rust** (egui/eframe, tokio, reqwest, rustls, serde, sha2, ort,
  btleplug, windows y el resto de `Cargo.lock`). Casi todos son MIT o
  Apache-2.0. Para listarlos con su licencia: `cargo tree` o `cargo about`.

## Al lado del ejecutable (no van dentro del exe)

- **FFmpeg 9.1**, build «win64-gpl-shared» de BtbN
  (https://github.com/BtbN/FFmpeg-Builds). Es una build **GPL**; su código
  fuente está en https://github.com/FFmpeg/FFmpeg y la build exacta que usa la
  CI está fijada en `.github/workflows/release.yml`.
- **ONNX Runtime** (`onnxruntime.dll`). MIT, © Microsoft Corporation.
- **DirectML** (`DirectML.dll`). Se redistribuye bajo la licencia de Microsoft
  que acompaña al paquete NuGet `Microsoft.AI.DirectML`.

## Modelos de detección (VISIÓN)

La opción **Descargar RGB** obtiene
[YOLO26n ONNX de flotek](https://huggingface.co/flotek/yolo26n-onnx/tree/7f58af7369f612d0ce97faacf70cea4ba44d4404)
desde Hugging Face bajo la licencia indicada en la ficha del modelo (AGPL-3.0).
Cometa comprueba el SHA-256 de la revisión incluida en el catálogo.

Cada modelo declara su licencia en `models/manifest.json` y se muestra en
VISIÓN. Los pesos YOLO de Ultralytics son AGPL-3.0; MegaDetector, MIT;
[DroneMegaDetector RF-DETR](https://github.com/ConservationDronesAI/DroneMegaDetector), MIT. Los modelos no van en el exe ni en las releases de Cometa.
