"""Rehearse a local install over the archived Mac 1.3.0 and restore the old app.

Requires Apple Silicon, the development build prerequisites and a graphical
session. Builds HEAD by default, or local files with --working-tree. This does
not sign for distribution, submit for notarization or install into Applications.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
ARCHIVE_SHA256 = "8498ee4c6154b1573a6af092e997db33f754074fc4364dcb74591bee2181d405"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.sha256(stream.read()).hexdigest()


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def rehearse(archive, model, base, *, working_tree=False):
    check(digest(archive) == ARCHIVE_SHA256, "Expected the published 1.3.0 arm64 ZIP")
    catalog = json.loads((ROOT / "models/manifest.json").read_text())
    spec = next(row for row in catalog["models"] if row["id"] == "yolo26n-coco")
    check(digest(model) == spec["sha256"], "Unexpected YOLO26n RGB model")
    dest = base / "Local install"
    home = base / "Profile"
    (home / "models").mkdir(parents=True)
    (home / "settings.json").write_bytes(b'{"check_updates":false,"fast_render":true}\n')
    (home / "language").write_bytes(b"ca")
    shutil.copyfile(model, home / "models" / spec["file"])
    original = {p: digest(p) for p in home.rglob("*") if p.is_file()}
    env = {k: v for k, v in os.environ.items()
           if not k.startswith("COMETA_") and k not in ("ORT_DYLIB_PATH", "FFMPEG_BIN")}
    # Let the bundle resolve models under COMETA_HOME on its own.
    env.update(COMETA_INSTALL_DIR=str(dest), COMETA_HOME=str(home),
               COMETA_FLIGHTS=str(base / "Flights"), COMETA_NO_AUDIO="1",
               COMETA_DEMO_CLOSE="8", COMETA_SIZE="960x600")
    app = dest / "Cometa.app"
    binary = app / "Contents/MacOS/Cometa"

    def run(*cmd, timeout=90, **extra):
        return subprocess.run(cmd, check=True, timeout=timeout, cwd=ROOT, env={**env, **extra},
                              stdout=subprocess.PIPE, text=True).stdout

    def profile_intact():
        for path, expected in original.items():
            check(not path.is_symlink() and digest(path) == expected, f"Changed {path.name}")

    def exercise(stage):
        run("codesign", "--verify", "--deep", "--strict", app)
        with (app / "Contents/Info.plist").open("rb") as stream:
            info = plistlib.load(stream)
        version = info["CFBundleShortVersionString"]
        check(info["LSMinimumSystemVersion"] == "14.0", "Minimum macOS changed")
        check(stage == "candidate" or version == "1.3.0", "Unexpected old app version")
        check(run(binary, "--version").startswith(f"Cometa {version} "), "Version mismatch")
        check("OK UPGRADE PROFILE" in run(binary, "--check-upgrade-profile", home),
              "Could not read the previous profile")
        result = run(binary, "--selftest")
        detector = re.search(r"DET: det [^\n]+? [0-9]+ ms", result)
        check("OK LOCAL" in result and detector, f"Model inference failed at {stage}")
        if stage == "candidate":
            run(binary, "--demo")
            check("[ui] page_ready" in (home / "cometa.log").read_text(), "The interface never loaded")
        else:
            # 1.3.0 draws by itself and can save what it drew.
            image = base / f"{stage}.png"
            run(binary, "--demo", COMETA_SCREENSHOT=str(image))
            check(image.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n", f"No demo frame at {stage}")
        profile_intact()
        print(stage, version, "min macOS", info.get("LSMinimumSystemVersion"),
              "binary", digest(binary)[:12], detector.group(), flush=True)

    run("/usr/bin/ditto", "-x", "-k", archive, dest)
    old = digest(binary)
    exercise("baseline")
    # Rebuild FFmpeg from the verified ZIP. System/Homebrew libraries can
    # silently raise the deployment target above the release minimum.
    source = app / "Contents/Resources/Licenses/ffmpeg-9.1.tar.xz"
    build = base / "video"
    build.mkdir()
    run("bash", "scripts/macos/build-video.sh", build, source, timeout=3600)
    prefix = build / "ffmpeg"
    checkout = base / "source"
    checkout.mkdir()
    if working_tree:
        # Include new source files while keeping build output and local profiles out.
        paths = run("git", "ls-files", "--cached", "--others", "--exclude-standard",
                    "-z", "--", "crates", "scripts", "models", "Cargo.toml", "Cargo.lock",
                    "LICENSE", "THIRD-PARTY.md", "CHANGELOG.md")
        for name in paths.split("\0"):
            if not name or not (ROOT / name).is_file():
                continue
            target = checkout / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / name, target, follow_symlinks=False)
    else:
        run("git", "archive", "--format=tar", "-o", base / "source.tar", "HEAD")
        run("/usr/bin/tar", "-xf", base / "source.tar", "-C", checkout)
    run("bash", checkout / "scripts/install-macos.sh", timeout=3600,
        MACOSX_DEPLOYMENT_TARGET="14.0", FFMPEG_DIR=str(prefix),
        PATH=str(prefix / "bin") + ":" + env["PATH"],
        PKG_CONFIG_PATH=str(prefix / "lib/pkgconfig"))
    backups = list(dest.glob("Cometa-backup.*/Cometa.app"))
    check(len(backups) == 1, "Missing or ambiguous backup")
    profile_intact()
    try:
        check(digest(binary) != old, "The candidate is identical to the previous executable")
        exercise("candidate")
    finally:
        app.rename(base / "candidate.app")
        backups[0].rename(app)
        check(digest(binary) == old, "Restored executable differs")
        exercise("restored")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("--working-tree", action="store_true", help="Build current local sources instead of HEAD")
    args = parser.parse_args()
    check(platform.system() == "Darwin" and platform.machine() == "arm64", "Apple Silicon required")
    with TemporaryDirectory(prefix="cometa-upgrade-", dir="/private/tmp") as tmp:
        rehearse(args.archive, args.model, Path(tmp).resolve(), working_tree=args.working_tree)
    print("Local replacement and rollback OK. Profile, language and model unchanged.")
