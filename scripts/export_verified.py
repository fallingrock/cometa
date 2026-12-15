"""Reproducible, single-file ONNX exports. Run only on the release build host."""
from hashlib import file_digest
from pathlib import Path

import onnx


def verify(path, expected):
    with open(path, "rb") as f:
        digest = file_digest(f, "sha256").hexdigest()
    if digest != expected:
        raise ValueError(f"Unexpected SHA-256 for {Path(path).name}")


def finish(path):
    model = onnx.load(path, load_external_data=True)

    def scrub(message):
        # The dynamo exporter embeds the builder's absolute paths in node traces.
        for field, value in message.ListFields():
            if field.name in ("doc_string", "metadata_props"):
                message.ClearField(field.name)
            elif field.message_type:
                for child in value if field.is_repeated else (value,):
                    scrub(child)

    scrub(model)
    onnx.checker.check_model(model)
    onnx.save_model(model, path, save_as_external_data=False)
    onnx.checker.check_model(onnx.load(path, load_external_data=False))
    with open(path, "rb") as f:
        print(Path(path).name, Path(path).stat().st_size, file_digest(f, "sha256").hexdigest())
