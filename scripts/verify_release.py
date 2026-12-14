"""Verify the exact Cometa assets before promoting a draft. Requires OpenSSL 3 or later."""

import os
import re
import subprocess
import sys
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
PUBLIC_KEY = bytes.fromhex("8fb57eec8bdb595ce136402c2b8de49e3bee1017499537502343783159235854")
EXE = "cometa.exe"
ZIP = "Cometa-Windows-x64.zip"
# Deliberately strict. Review all runtime changes for compatibility with the
# older ZIP before allowing them to ship via the EXE-only updater.
MEMBERS = {
    EXE, "avcodec-63.dll", "avdevice-63.dll", "avfilter-12.dll",
    "avformat-63.dll", "avutil-61.dll", "swresample-7.dll", "swscale-10.dll",
    "onnxruntime.dll", "onnxruntime_providers_shared.dll",
    "licenses/onnxruntime.txt", "licenses/onnxruntime-notices.txt",
    "licenses/LICENSE", "licenses/THIRD-PARTY.md", "licenses/CHANGELOG.md",
    "licenses/ffmpeg-LICENSE.txt",
}


def version():
    match = re.search(r'^version = "(\d+\.\d+\.\d+)"$', (ROOT / "Cargo.toml").read_text(), re.M)
    if not match:
        raise ValueError("Missing workspace version")
    return match[1]


def checksum(path):
    digest = sha256(path.read_bytes()).hexdigest()
    return f"{digest}  {path.name}\n# cometa v{version()}\n".encode("ascii")


def verify_package(dist):
    for name in (EXE, ZIP):
        if (dist / (name + ".sha256")).read_bytes() != checksum(dist / name):
            raise ValueError(f"{name} checksum, file name or version mismatch")
    with ZipFile(dist / ZIP) as z:
        if set(z.namelist()) != MEMBERS or len(z.namelist()) != len(MEMBERS):
            raise ValueError(f"Unexpected ZIP contents: {z.namelist()}")
        if (any(i.file_size <= 0 for i in z.infolist())
                or sum(i.file_size for i in z.infolist()) > 512 * 1024 * 1024
                or z.testzip() is not None):
            raise ValueError("Invalid archive")
        if not z.read(EXE).startswith(b"MZ") or z.read(EXE) != (dist / EXE).read_bytes():
            raise ValueError("Portable executable must be the same binary as the update")
        if f"## [{version()}]" not in z.read("licenses/CHANGELOG.md").decode("utf-8"):
            raise ValueError("Missing release notes in ZIP")


def verify_signed(dist):
    expected = {n + s for n in (EXE, ZIP) for s in ("", ".sha256", ".sha256.sig")}
    if {p.name for p in dist.iterdir()} != expected or any(
        p.is_symlink() or not p.is_file() for p in dist.iterdir()
    ):
        raise ValueError("Expected exactly two assets with checksums and signatures")
    with TemporaryDirectory() as work:
        key = Path(work) / "release.der"
        # DER SubjectPublicKeyInfo header for Ed25519.
        key.write_bytes(bytes.fromhex("302a300506032b6570032100") + PUBLIC_KEY)
        for name in (EXE, ZIP):
            sha = dist / (name + ".sha256")
            sig = dist / (name + ".sha256.sig")
            if sig.stat().st_size != 64 or sha.stat().st_size > 1024:
                raise ValueError("Invalid signature or checksum size")
            subprocess.run(
                [os.environ.get("OPENSSL", "openssl"), "pkeyutl", "-verify", "-rawin",
                 "-keyform", "DER", "-pubin", "-inkey", key, "-in", sha, "-sigfile", sig],
                check=True,
            )
    verify_package(dist)
    print(f"Verified both signatures, digests and ZIP contents for Cometa {version()}")


if __name__ == "__main__":
    verify_signed(Path(sys.argv[1] if len(sys.argv) > 1 else "dist"))
