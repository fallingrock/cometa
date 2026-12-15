"""Package the verified FFmpeg build, Cometa and the CPU runtime. No weights."""

import argparse
import os
import subprocess
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen
from zipfile import ZIP_DEFLATED, ZipFile

from verify_release import BASE_VERSION, EXE, ROOT, check_upgrade_version, checksum, verify_package, version

# SHA-256 from the signed ZIP checksum in the previous stable release.
# Check the archive before extracting or executing any of its contents.
BASE_SHA256 = "e7c3e594fbfb92526975c5ae984f426e8c26e4c693e63e2b81d58682ea5f8307"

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
    exercise(fresh, root, version())


def exercise(fresh, root, expected_version, *, check_profile=False):
    # Remove the runner's FFmpeg and development tools from the loader search.
    env = dict(
        os.environ,
        PATH=os.path.join(os.environ["SystemRoot"], "System32"),
        COMETA_HOME=str(root / "home"),
        COMETA_FLIGHTS=str(root / "flights"),
    )
    for key in ("ORT_DYLIB_PATH", "COMETA_MODELS_DIR", "FFMPEG_BIN", "COMETA_LANG"):
        env.pop(key, None)
    output = subprocess.check_output(
        [fresh / "cometa.exe", "--version"], env=env, cwd=fresh, timeout=30
    )
    if not output.startswith(f"Cometa {expected_version} ".encode("ascii")):
        raise RuntimeError(f"Unexpected application version: {output!r}")
    if check_profile:
        # --selftest returns before normal settings and language handling.
        probe = subprocess.run(
            [fresh / EXE, "--check-upgrade-profile", root / "home"],
            env=env, cwd=fresh, capture_output=True, timeout=30,
        )
        if probe.returncode or probe.stdout.strip() != b"OK UPGRADE PROFILE":
            raise RuntimeError("Candidate could not load the upgrade test profile")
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
    print(f"Cometa {expected_version} passed isolated version, video, UDP and ONNX Runtime checks.")


def check_upgrade(baseline, dist, root):
    """Run the actual candidate EXE with the old ZIP's DLLs, then restore it."""
    candidate = version()
    check_upgrade_version(candidate, BASE_VERSION, rehearsal=True)
    verify_package(dist)
    if sha256(baseline.read_bytes()).hexdigest() != BASE_SHA256:
        raise ValueError(f"Expected the official Cometa {BASE_VERSION} ZIP")
    installed = root / "Previous install"
    installed.mkdir()
    with ZipFile(baseline) as z:
        z.extractall(installed)
    exe = installed / EXE

    def snapshot():
        return {p.relative_to(installed): sha256(p.read_bytes()).digest()
                for p in installed.rglob("*") if p.is_file()}

    original = snapshot()
    home = root / "home"
    home.mkdir()
    profile = {
        home / "settings.json": b'{"check_updates":false,"fast_render":true}\n',
        home / "language": b"ca",
    }
    for path, data in profile.items():
        path.write_bytes(data)

    def profile_intact():
        return all(path.read_bytes() == data for path, data in profile.items())

    exercise(installed, root, BASE_VERSION)
    # Keep the rollback copy outside the app folder. Startup can remove .old.
    backup = root / "original.exe"
    exe.rename(backup)
    try:
        # Keep every other file from the baseline, including its runtime DLLs.
        exe.write_bytes((dist / EXE).read_bytes())
        exercise(installed, root, candidate, check_profile=True)
        if not profile_intact():
            raise RuntimeError("The upgrade modified the test profile")
    finally:
        backup.replace(exe)
    exercise(installed, root, BASE_VERSION)
    if snapshot() != original or not profile_intact():
        raise RuntimeError("Rollback failed to restore the previous package and profile")
    print(f"EXE-only rehearsal {BASE_VERSION} -> {candidate} passed with {len(original)} restored files.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-upgrade-from", type=Path, metavar="PREVIOUS_ZIP",
                        help="Test the existing dist against the previous signed ZIP")
    args = parser.parse_args()
    if args.check_upgrade_from:
        with TemporaryDirectory() as work:
            check_upgrade(args.check_upgrade_from, Path("dist"), Path(work))
        return
    print(f"Building unsigned Windows package for Cometa {version()}")
    with TemporaryDirectory() as work:
        root = Path(work)
        wheel = root / "ort.whl"
        with urlopen(WHEEL_URL, timeout=90) as response:
            wheel.write_bytes(response.read())
        check(package(Path("dist"), Path(os.environ["FFMPEG_DIR"]), wheel), root)


if __name__ == "__main__":
    main()
