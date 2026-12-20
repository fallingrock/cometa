# Modelos, licencias y decodificadores

**Cometa 1.13.1.** La tienda tiene **12 fichas** y **21 variantes** descargables en 11 familias. BAMBI sigue siendo una importación local. El detalle de cada peso está en el [registro](MODELO-REGISTRO.md). [English](#english).

## Qué exige el catálogo

Una ficha disponible necesita una licencia reconocida (identificador SPDX, con la anotación que ya trae el catálogo) y un SHA-256. Un texto libre, una licencia vacía o «sin licencia» no se carga. Sin hash no hay descarga ni uso.

Se retiraron `leaf-photo` (PlantVillage, sin licencia de pesos) y las fichas `m1`–`m4` (sin SHA-256 verificable). No se inventaron hashes para conservarlas. French Trees sigue siendo CC BY-NC 4.0 y no es un modelo comercial por defecto.

Los pesos no van en el instalador. **Verificar archivos** incluye variantes inactivas. **Reparar** vuelve a descargar el archivo que no coincide.

## Decodificadores

Segmentación, pose y OCR tienen decodificadores propios y un esquema cerrado de tarea y formato. Una tarea o un formato desconocidos no se dibujan como cajas.

Esos decodificadores no añaden fichas a la tienda. No hay pesos de segmentación, pose, OCR, caras ni matrículas en el catálogo de la 1.13.1. El texto que un decodificador OCR devolviera no se escribe en el registro ni en el diagnóstico. No hay identificación biométrica.

No hay cifras de acierto medidas en Legion Go o en Mac. La única latencia medida en la Legion Go con DirectML es la de RF-DETR Medium en una prueba de 30 pasadas (≈145 ms por imagen de 640 × 640, p95 146 ms); no es una cifra de precisión ni de otros modelos. No copies números de otros bancos de pruebas; para hablar de precisión hacen falta al menos 30 pasadas por tarea y modelo en ese hardware.

## Privacidad

La detección sigue apagada hasta que la enciendes. Los resultados son experimentales. Revisa cada predicción. Una imagen en blanco no descarta un peligro.

## English

**F2 → Model store** lists 12 cards. Eleven families offer 21 downloadable variants. BAMBI is a local thermal ONNX import. See the [registry](MODELO-REGISTRO.md) for files, sizes and hashes.

An available card needs a recognized SPDX license and a SHA-256. Empty text, “no license”, or a free-form string such as “todo” is rejected. A file without a hash is not downloaded or loaded.

`leaf-photo` and `m1`–`m4` were removed. Their weights had no usable license or no verifiable hash. Hashes were not invented to keep them. French Trees remains CC BY-NC 4.0.

Weights stay out of the installer. **Verify files** checks inactive variants. **Repair** downloads the file that failed the check.

Segment, pose and OCR have pure decoders and a closed task schema. An unknown task is not drawn as boxes. Those decoders do not add store cards. The 1.13.1 catalogue has no segmentation, pose, OCR, face or plate weights, and no biometric identification. Recognized text is kept out of the log and the diagnostic.

Accuracy on a Legion Go or a Mac is not measured. The only latency measured on the Legion Go with DirectML is RF-DETR Medium in a 30-run test (≈145 ms per 640×640 image, p95 146 ms); it is not an accuracy figure or a result for other models. Do not copy outside benchmarks; at least 30 passes per task and model on that hardware are still required before quoting a figure. Detection stays off until you enable it, and every prediction needs a person to review it.
