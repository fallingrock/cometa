# Modelos, licencias y decodificadores

**Visión › Modelos** tiene 12 fichas: 11 familias con 21 variantes para descargar y BAMBI, que solo se importa. Los archivos, tamaños, hashes y licencias de cada una están en el [registro de modelos](MODELO-REGISTRO.md). Cómo se usan, en [Visión](vision.md). [English](#english).

## Qué exige el catálogo

Una ficha necesita una licencia reconocida (identificador SPDX, con la anotación que trae el catálogo) y un SHA-256. Sin licencia o sin hash no se descarga ni se carga.

Se retiraron `leaf-photo` (PlantVillage, sin licencia de pesos) y las fichas `m1`–`m4` (sin SHA-256 verificable). French Trees es CC BY-NC 4.0: no sirve para uso comercial.

Los pesos no van en el instalador. **Comprobar el archivo** verifica un modelo y, si no coincide, **Descargar de nuevo** lo repone.

## Decodificadores

Hay decodificadores para segmentación, pose y OCR, pero ninguna ficha del catálogo los usa: no hay pesos de segmentación, pose, OCR, caras ni matrículas. Una tarea o un formato desconocidos no se dibujan como cajas. El texto de un OCR no se escribe en el registro ni en el diagnóstico. No hay identificación biométrica.

## Qué está medido

No hay cifras de acierto medidas en Legion Go ni en Mac. La única latencia medida en la Legion Go (Ryzen Z1 Extreme, Radeon 780M, ONNX Runtime 1.24.4) con DirectML es la de RF-DETR Medium en 30 pasadas: unos 145 ms por imagen de 640 × 640 (p95 146 ms). No es una cifra de precisión ni vale para otros modelos. Para citar otra hacen falta al menos 30 pasadas por tarea y modelo en ese equipo.

La detección está apagada hasta que la enciendes. Revisa cada predicción: una imagen sin cajas no descarta un peligro.

## English

**Vision › Models** has 12 cards: 11 families with 21 downloadable variants, and BAMBI, a local thermal ONNX import. Files, sizes, hashes and licences are in the [registry](MODELO-REGISTRO.md).

A card needs a recognised SPDX licence and a SHA-256. Without either it is not downloaded or loaded. `leaf-photo` and `m1`–`m4` were removed: no usable licence or no verifiable hash. French Trees is CC BY-NC 4.0, so no commercial use.

Weights stay out of the installer. **Check the file** verifies a model, and **Download again** replaces a file that fails.

Segmentation, pose and OCR decoders exist, but no card uses them: there are no segmentation, pose, OCR, face or plate weights, and no biometric identification. An unknown task is not drawn as boxes. Recognised text is kept out of the log and the diagnostic.

Accuracy on a Legion Go or a Mac is not measured. The only latency measured on the Legion Go (Ryzen Z1 Extreme, Radeon 780M, ONNX Runtime 1.24.4) with DirectML is RF-DETR Medium over 30 runs: about 145 ms per 640×640 image (p95 146 ms). It is not an accuracy figure or a result for other models. Detection stays off until you turn it on, and every prediction needs a person to check it.
