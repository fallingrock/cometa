"""Optional scene-level QA using the existing RF-DETR benchmark environment.

This measures animal presence, not localisation AP. Never installs the model.
"""
import argparse
import hashlib
from pathlib import Path
import subprocess
import time

import numpy as np
import onnxruntime as ort

SHA256 = "9cbac6b11ce34a03034e4d5a24cfac5f18632fd6761d1311dd640232088d7fee"
CLIP = Path(__file__).resolve().parents[1] / "crates/cometa/assets/demo/field.mp4"
RATE = 2


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("weights", type=Path)
    args = parser.parse_args()
    with args.weights.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != SHA256:
            raise SystemExit("Unexpected RF-DETR Nano FP32 weights")
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 2
    session = ort.InferenceSession(str(args.weights), opts, providers=["CPUExecutionProvider"])
    raw = subprocess.check_output([
        "ffmpeg", "-nostdin", "-loglevel", "error", "-i", str(CLIP),
        "-vf", f"fps={RATE},scale=384:384:flags=bilinear", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"
    ])
    frames = np.frombuffer(raw, np.uint8).reshape(30 * RATE, 384, 384, 3)
    expected = (np.arange(len(frames)) // RATE // 10) == 1
    # Evaluate both candidate input conventions separately. COCO category IDs
    # 16..25 are animals in the sparse 91-column output, not COCO80 indices.
    for normalized in (False, True):
        scores, times = [], []
        for i in [0] * 3 + list(range(len(frames))):
            start = time.perf_counter()
            pixels = frames[i].astype(np.float32) / 255
            if normalized:
                pixels = (pixels - [0.485, 0.456, 0.406]) / [0.229, 0.224, 0.225]
            tensor = np.ascontiguousarray(pixels.transpose(2, 0, 1)[None], np.float32)
            boxes, logits = session.run(["pred_boxes", "logits"], {"pixel_values": tensor})
            assert logits.shape == (1, 300, 91) and boxes.shape == (1, 300, 4)
            assert np.isfinite(logits).all() and np.isfinite(boxes).all()
            animals = (logits.argmax(-1) >= 16) & (logits.argmax(-1) <= 25)
            scores.append(1 / (1 + np.exp(-logits.max(-1)[animals].max(initial=-60))))
            times.append((time.perf_counter() - start) * 1000)
        hits = np.array(scores[3:]) >= 0.25
        print("normalized", normalized, "frames", len(hits), "TP", sum(hits & expected),
              "FP", sum(hits & ~expected), "FN", sum(~hits & expected),
              "TN", sum(~hits & ~expected), "p50/p95 ms", np.percentile(times[3:], [50, 95]).round(1))


if __name__ == "__main__":
    main()
