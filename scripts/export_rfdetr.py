"""Exporta DroneMegaDetector RF-DETR Medium (MIT) a ONNX para Cometa con rfdetr 1.13.2.

Entrada  "images" [1,3,640,640] float32 0..1 — el frame ESTIRADO a 640x640 sin
         letterbox (preproceso oficial de RFDETR.predict()); la normalización
         ImageNet va dentro del grafo.
Salida   "output0" [1,300,6] float32 filas x1,y1,x2,y2,conf,cls en píxeles del
         canvas 640 (cls: 0 person, 1 animal, 2 vehicle). Decode sigmoid+top-k
         300 dentro del grafo, con tablas de consulta para no emitir divisiones
         enteras (un Mod int64 caía a CPU en DirectML y sincronizaba ~150 ms).
         Opset 17 con el exportador legacy: el export dynamo (opset 18) no
         compila en DirectML (E_INVALIDARG).

Requisito: pesos DroneMegaDetector_RFDETRMedium_2026.10.04.pth (release v1.1 de
https://github.com/ConservationDronesAI/DroneMegaDetector) en models_src/.
"""

import warnings

from export_verified import finish, verify

warnings.filterwarnings("ignore")

import torch
from rfdetr import RFDETRMedium
from rfdetr.models.backbone.dinov2 import DinoV2

PTH = "models_src/DroneMegaDetector_RFDETRMedium_2026.10.04.pth"
OUT = "cometa-rs/models/rfdetr-medium.onnx"
SIZE = 640


def main():
    verify(PTH, "a50d654c2c5b2739bf0874450a834bcc2a6190eb72eba31f926294e3d2f44c01")
    m = RFDETRMedium.from_checkpoint(PTH, trust_checkpoint=False)
    net = m.model.model.eval()
    n_params = sum(p.numel() for p in net.parameters())
    print(
        f"params: {n_params:,} | nativo: {m.model.resolution}px | clases: {m.class_names}"
    )
    # Congela la interpolación posicional de DINOv2 a 640 como prepare_export_graph().
    for module in net.modules():
        if isinstance(module, DinoV2):
            module.shape = (SIZE, SIZE)
            module.export()
        elif callable(getattr(type(module), "set_export_shape", None)):
            module.set_export_shape((SIZE, SIZE))

    mean = torch.tensor([0.485, 0.456, 0.406]).view(1, 3, 1, 1)
    std = torch.tensor([0.229, 0.224, 0.225]).view(1, 3, 1, 1)
    q_lut = torch.arange(300 * 4, dtype=torch.int64) // 4
    c_lut = torch.arange(300 * 4, dtype=torch.int64) % 4

    class Wrap(torch.nn.Module):
        def __init__(self, inner):
            super().__init__()
            self.inner = inner
            self.register_buffer("mean", mean, persistent=False)
            self.register_buffer("std", std, persistent=False)
            self.register_buffer("q_lut", q_lut, persistent=False)
            self.register_buffer("c_lut", c_lut, persistent=False)

        def forward(self, x):
            x = (x - self.mean) / self.std
            o = self.inner(x)
            prob = o["pred_logits"].sigmoid()  # [1,300,4] (último slot fondo)
            b, _, c = prob.shape
            s, idx = torch.topk(prob.reshape(b, -1), 300, dim=1)
            q = self.q_lut[idx]
            cls = self.c_lut[idx].float()
            box = o["pred_boxes"].gather(1, q.unsqueeze(-1).expand(-1, -1, 4))
            cx, cy, w, h = box.unbind(-1)
            return torch.stack(
                [
                    cx * SIZE - w * SIZE / 2,
                    cy * SIZE - h * SIZE / 2,
                    cx * SIZE + w * SIZE / 2,
                    cy * SIZE + h * SIZE / 2,
                    s,
                    cls,
                ],
                dim=-1,
            )

    wrap = Wrap(net).eval()
    dummy = torch.zeros(1, 3, SIZE, SIZE)
    with torch.no_grad():
        out = wrap(dummy)
        assert tuple(out.shape) == (1, 300, 6), out.shape
        torch.onnx.export(
            wrap,
            (dummy,),
            OUT,
            input_names=["images"],
            output_names=["output0"],
            opset_version=17,
            dynamo=False,
            do_constant_folding=True,
        )
    finish(OUT)


if __name__ == "__main__":
    main()
