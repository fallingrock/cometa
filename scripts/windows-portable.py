"""Package the verified FFmpeg build, Cometa and the CPU runtime. No weights."""

import os
import subprocess
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen
from zipfile import ZIP_DEFLATED, ZipFile

from verify_release import ROOT, checksum, verify_package, version

WHEEL_URL = (
    "https://files.pythonhosted.org/packages/a9/3e/"
    "27039badc39a1b01628b6b40b1ff1bf4a886e6dfb2f311c483606b7c86f7/"
    "onnxruntime-1.32.0-cp312-cp312-win_amd64.whl"
)
WHEEL_SHA = "efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40"
ORT = {
    "onnxruntime/capi/onnxruntime.dll": "onnxruntime.dll",
    "onnxruntime/capi/onnxruntime_providers_shared.dll": "onnxruntime_providers_shared.dll",
    "onnxruntime/LICENSE": "licenses/onnxruntime.txt",
    "onnxruntime/ThirdPartyNotices.txt": "licenses/onnxruntime-notices.txt",
}


def package(dist, ffmpeg, wheel):
    if sha256(wheel.read_bytes()).hexdigest() != WHEEL_SHA:
        raise ValueError("Unexpected ONNX Runtime archive")
    archive = dist / "Cometa-Windows-x64.zip"
    dlls = sorted((ffmpeg / "bin").glob("*.dll"))
    for prefix in ("avcodec-", "avformat-", "avutil-", "swscale-", "avdevice-"):
        if not any(dll.name.startswith(prefix) for dll in dlls):
            raise FileNotFoundError(prefix)
    with ZipFile(archive, "w", ZIP_DEFLATED) as out, ZipFile(wheel) as ort:
        out.write(dist / "cometa.exe", "cometa.exe")
        for dll in dlls:
            out.write(dll, dll.name)
        for src, dst in ORT.items():
            out.writestr(dst, ort.read(src))
        for name in ("LICENSE", "THIRD-PARTY.md", "CHANGELOG.md"):
            out.write(ROOT / name, "licenses/" + name)
        for file in ffmpeg.iterdir():
            if file.is_file() and file.name.lower().startswith(("license", "copying")):
                out.write(file, "licenses/ffmpeg-" + file.name)
    for path in (dist / "cometa.exe", archive):
        path.with_name(path.name + ".sha256").write_bytes(checksum(path))
    verify_package(dist)
    return archive


def check(archive, root):
    fresh = root / "Fresh install"
    with ZipFile(archive) as zipped:
        zipped.extractall(fresh)
    # Remove the runner's FFmpeg and development tools from the loader search.
    env = dict(
        os.environ,
        PATH=os.path.join(os.environ["SystemRoot"], "System32"),
        COMETA_HOME=str(root / "home"),
        COMETA_FLIGHTS=str(root / "flights"),
    )
    for key in ("ORT_DYLIB_PATH", "COMETA_MODELS_DIR", "FFMPEG_BIN"):
        env.pop(key, None)
    output = subprocess.check_output(
        [fresh / "cometa.exe", "--version"], env=env, cwd=fresh, timeout=30
    )
    if not output.startswith(f"Cometa {version()} ".encode("ascii")):
        raise RuntimeError(f"Unexpected application version: {output!r}")
    result = subprocess.run(
        [fresh / "cometa.exe", "--selftest"],
        cwd=fresh,
        env=env,
        capture_output=True,
        timeout=90,
        check=True,
    )
    for expected in [b"ONNX Runtime: OK", b"OK LOCAL"]:
        if expected not in result.stdout:
            raise RuntimeError(
                f"Portable test failed: {result.stdout!r} {result.stderr!r}"
            )
    if any(root.rglob("*.onnx")):
        raise RuntimeError("Fresh profile should have no preinstalled weights")
    print("Portable package passed isolated version, video, UDP and ONNX Runtime checks.")


if __name__ == "__main__":
    print(f"Building unsigned Windows package for Cometa {version()}")
    with TemporaryDirectory() as work:
        root = Path(work)
        wheel = root / "ort.whl"
        with urlopen(WHEEL_URL, timeout=90) as response:
            wheel.write_bytes(response.read())
        check(package(Path("dist"), Path(os.environ["FFMPEG_DIR"]), wheel), root)
