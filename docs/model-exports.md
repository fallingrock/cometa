# Optional wildlife models for Cometa 1.3

Open **Vision → Model store** and choose **Download** next to MegaDetector V6 MIT or RF-DETR Medium. These two conversions run locally. Neither app installer contains weights. The app pins both files by size and SHA-256. It never loads Python checkpoints. A later model pack needs a matching catalogue update.

En **Visión → Tienda de modelos**, pulsa **Descargar** junto al modelo elegido. Cometa ha convertido estos dos modelos a ONNX para que puedas usarlos sin instalar Python. Las descargas son individuales. El código de la aplicación comprueba el tamaño y SHA-256 de cada archivo. Conserva tus archivos anteriores si quieres volver a probar una exportación propia.

| [Model pack](https://github.com/josete734/cometa/releases/tag/models-2026.12.1) | Bytes | SHA-256 |
| --- | ---: | --- |
| `megadetector-mit.onnx` | 29,205,894 | `9ae7cbc6e9ee8f39cbb1b3427ffa375afd1e6b15fae49f7c327f04f02620aa7a` |
| `rfdetr-medium.onnx` | 131,947,886 | `4b6d42ad326636e00bfb85ac179258d93845c38e722580bdbf81771fdfffb27a` |

## Sources and changes

- [MegaDetector V6 MIT](https://github.com/microsoft/MegaDetector) by Microsoft, variant MDV6-mit-yolov9-c, MIT. Checkpoint from [Pytorch-wildlife-model-weights](https://doi.org/10.5281/zenodo.15398270) by Zhongqi Miao, Andrés Adolfo Hernández, Luisa Fernanda Vargas, Isai Daniel Chacón, Daniela Ruiz and Carl Chalmers, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Cometa adds per-class overlap suppression and a 300-row output. Pad to square with RGB 114. Class order is animal, person, vehicle.
- [DroneMegaDetector v1.1](https://github.com/ConservationDronesAI/DroneMegaDetector/releases/tag/v1.1) by ConservationDrones, MIT. Cometa exports RF-DETR Medium at 640 pixels for a lighter workload than the native 1280. Stretch to square. The graph includes ImageNet normalization and top 300 decoding. Class order is person, animal, vehicle.

These are third-party models adapted by Cometa. The authors have not endorsed the conversions. Review results on representative images before drawing conclusions. See [the full notices](model-notices.txt).

## Rebuilding the exports

The release used Python 3.12 on Apple Silicon. Work in a temporary directory, set `REPO` to the absolute path of this checkout and activate a fresh Python environment. The scripts check the input hashes before loading weights. They use the model builder in PyTorch-Wildlife directly to avoid unrelated downloads. No training or fine-tuning is performed.

```sh
export TORCH_HOME="$PWD/torch"
mkdir -p "$TORCH_HOME/hub/checkpoints" models_src cometa-rs/models
python -m pip install torch==2.15.0 torchvision==0.29.2 onnx==1.23.2 onnxscript==0.7.2 rfdetr==1.9.4 omegaconf hydra-core einops loguru lightning==2.6.6 pycocotools rich
python -m pip install --no-deps PytorchWildlife==1.3.1
curl -fL 'https://zenodo.org/records/15178680/files/config_v9s.yaml?download=1' -o "$TORCH_HOME/hub/checkpoints/config_v9s.yaml"
curl -fL 'https://zenodo.org/records/15398270/files/MDV6-mit-yolov9-c.ckpt?download=1' -o "$TORCH_HOME/hub/checkpoints/MDV6-mit-yolov9-c.ckpt"
curl -fL 'https://github.com/ConservationDronesAI/DroneMegaDetector/releases/download/v1.1/DroneMegaDetector_RFDETRMedium_2026.10.04.pth' -o models_src/DroneMegaDetector_RFDETRMedium_2026.10.04.pth
python "$REPO/scripts/export_mdv6_mit.py"
python "$REPO/scripts/export_rfdetr.py"
```

Each self-contained file takes RGB float32 in the range 0–1 with shape `[1,3,640,640]` and returns `[1,300,6]` (xyxy in pixels, confidence, class). Both exports use ONNX opset 18. Different exporter builds can change the serialized bytes. Check the printed hash before using a rebuild. Cometa accepts only the files specified by its catalogue.
