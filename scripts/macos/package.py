"""Build a local Apple Silicon .app from source, using the host's FFmpeg."""

import plistlib
import re
import shutil
import subprocess
import sys
from functools import lru_cache
from pathlib import Path
from subprocess import run as invoke

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from verify_release import ui_licenses  # noqa: E402


def run(*a):
    return subprocess.check_output(a, text=True)


@lru_cache(None)
def links(p):
    return [
        dependency.strip().split(" (compatibility")[0]
        for dependency in run("otool", "-L", str(p)).splitlines()[1:]
        if not dependency.strip().startswith(("/System/", "/usr/lib/"))
    ]


def find(*roots):
    todo = list(roots)
    libs = {}
    while todo:
        here = todo.pop()
        for dependency in links(here):
            src = Path(dependency)
            if not src.is_absolute():
                raise ValueError(f"Unsupported dependency {dependency} in {here}")
            if src.name in libs:
                if libs[src.name].resolve() != src.resolve():
                    raise RuntimeError(f"Two incompatible libraries named {src.name}")
                continue
            libs[src.name] = src
            todo.append(src)
    return libs


repo = Path(__file__).resolve().parents[2]
d = Path(sys.argv[1]).resolve()
dest = d
version = re.search(
    r'^version = "([^"]+)"', (repo / "Cargo.toml").read_text(), re.MULTILINE
)[1]
helper_src = Path(sys.argv[2]).resolve()
app = dest / "Cometa.app"
contents = app / "Contents"
res = contents / "Resources"
fw = contents / "Frameworks"
bin = contents / "MacOS" / "Cometa"
if app.exists():
    raise FileExistsError(app)
for folder in [res, fw, bin.parent]:
    folder.mkdir(parents=True, exist_ok=True)


def cmd(*args):
    r = invoke(list(map(str, args)), capture_output=True, text=True, check=False)
    if r.returncode:
        raise RuntimeError(args, r.stderr[-1200:])
    return r.stdout


original = repo / "target/macos/release/cometa"
libs = find(original, helper_src)
if not any(n.startswith("libavcodec.") for n in libs):
    raise RuntimeError("Missing FFmpeg dylibs")
lic = res / "Licenses"
lic.mkdir()
for name in ["LICENSE", "THIRD-PARTY.md", "CHANGELOG.md"]:
    shutil.copyfile(repo / name, lic / name)
for source in ui_licenses().values():
    shutil.copyfile(source, lic / source.name)
for name in ["LICENSE", "ThirdPartyNotices.txt"]:
    shutil.copyfile(d / "ort" / name, lic / ("onnxruntime-" + name))


def sign(path):
    cmd("codesign", "--force", "--sign", "-", "--timestamp=none", path)


def rewrite(src, dst, islib):
    shutil.copyfile(src, dst)
    dst.chmod(0o755)
    args = ["install_name_tool"]
    if islib:
        args += ["-id", "@rpath/" + dst.name]
    for dependency in links(src):
        if islib and Path(dependency).name == dst.name:
            continue
        if Path(dependency).name not in libs:
            raise ValueError(dependency)
        args += [
            "-change",
            dependency,
            ("@loader_path/" if islib else "@executable_path/../Frameworks/")
            + Path(dependency).name,
        ]
    cmd(*args, dst)
    if islib:
        sign(dst)


for k, p in libs.items():
    rewrite(p, fw / k, True)
    root = p.resolve().parent.parent
    for f in root.iterdir():
        if f.is_file() and f.name.lower().startswith(
            ("license", "copying", "notice", "copyright")
        ):
            shutil.copyfile(f, lic / (root.parent.name + "-" + f.name))
ort = fw / "libonnxruntime.dylib"
shutil.copyfile(d / "ort" / ort.name, ort)
ort.chmod(0o755)
cmd("install_name_tool", "-id", "@rpath/" + ort.name, ort)
sign(ort)
(bin.parent / ort.name).symlink_to("../Frameworks/" + ort.name)
rewrite(original, bin, False)
helper = bin.parent / "ffmpeg"
rewrite(helper_src, helper, False)
sign(helper)
minimum = max(
    tuple(map(int, m.split(".")))
    for lib in [bin, helper, ort, *[fw / k for k in libs]]
    for m in re.findall(r"minos (\S+)", run("otool", "-l", str(lib)))
)
plist = {
    "CFBundleExecutable": "Cometa",
    "CFBundlePackageType": "APPL",
    "CFBundleName": "Cometa",
    "CFBundleDisplayName": "Cometa",
    "CFBundleIdentifier": "io.github.josete734.cometa",
    "CFBundleIconFile": "Cometa.icns",
    "CFBundleVersion": version,
    "CFBundleShortVersionString": version,
    "CFBundleDevelopmentRegion": "en",
    "NSHighResolutionCapable": True,
    # The interface is a page that the app serves to itself on 127.0.0.1.
    "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
    # A covered window is still flying: the system must not slow its timers down.
    "LSAppNapIsDisabled": True,
    "LSMinimumSystemVersion": ".".join(map(str, minimum)),
    "LSApplicationCategoryType": "public.app-category.utilities",
    "NSBluetoothAlwaysUsageDescription": "Cometa uses Bluetooth to find and pair with a nearby drone when you connect.",
    "NSBluetoothPeripheralUsageDescription": "Cometa uses Bluetooth to pair with a nearby drone.",
    "NSCameraUsageDescription": "Cometa displays the camera or USB capture device that you select.",
    "NSMicrophoneUsageDescription": "Cometa uses the microphone only while you hold F12 in the assistant, to transcribe a question on this Mac. Audio is not saved.",
    "NSLocationUsageDescription": "Cometa uses your location to read the drone’s Wi-Fi network name and to show nearby maps and airspace.",
    "NSLocationWhenInUseUsageDescription": "Cometa uses your location to read the drone’s Wi-Fi network name and to show nearby maps and airspace.",
    "NSLocalNetworkUsageDescription": "Cometa uses your local network to receive drone telemetry and video and communicate with the connected vehicle.",
}
(contents / "Info.plist").write_bytes(plistlib.dumps(plist))
(res / "es.lproj").mkdir()
(
    res / "es.lproj/InfoPlist.strings"
).write_text(""""NSBluetoothAlwaysUsageDescription" = "Cometa usa Bluetooth para buscar y emparejar el dron cuando eliges conectar.";
"NSBluetoothPeripheralUsageDescription" = "Cometa usa Bluetooth para emparejar el dron.";
"NSCameraUsageDescription" = "Cometa muestra el vídeo de la cámara o capturadora USB que elijas.";
"NSMicrophoneUsageDescription" = "Cometa usa el micrófono solo mientras mantienes F12 en el asistente, para transcribir una pregunta en este Mac. El audio no se guarda.";
"NSLocationUsageDescription" = "Cometa usa tu ubicación para leer el nombre de la Wi-Fi del dron y mostrar mapas y espacio aéreo cercanos.";
"NSLocationWhenInUseUsageDescription" = "Cometa usa tu ubicación para leer el nombre de la Wi-Fi del dron y mostrar mapas y espacio aéreo cercanos.";
"NSLocalNetworkUsageDescription" = "Cometa usa la red local para comunicarse con el dron y recibir vídeo y telemetría.";
""")
(res / "en.lproj").mkdir()
(res / "en.lproj/InfoPlist.strings").write_text(
    "".join(
        f'"{k}" = "{v}";\n' for k, v in plist.items() if k.endswith("UsageDescription")
    )
)
icons = d / "Cometa.iconset"
icons.mkdir(exist_ok=True)
for n in [16, 32, 128, 256, 512]:
    for factor in [1, 2]:
        target = icons / (f"icon_{n}x{n}" + ("@2x" if factor == 2 else "") + ".png")
        cmd(
            "sips",
            "-z",
            n * factor,
            n * factor,
            repo / "crates/cometa/assets/icon.png",
            "--out",
            target,
        )
cmd("iconutil", "-c", "icns", icons, "-o", res / "Cometa.icns")
for f in [contents / "Info.plist", *res.glob("*.lproj/InfoPlist.strings")]:
    cmd("plutil", "-lint", f)
# Hardened runtime (distribute.sh) and this ad-hoc bundle both name audio
# input. The app is not sandboxed; the usage string is what asks for the mic.
cmd(
    "codesign",
    "--force",
    "--sign",
    "-",
    "--timestamp=none",
    "--entitlements",
    repo / "scripts/macos/Entitlements.plist",
    app,
)
cmd("codesign", "--verify", "--deep", "--strict", app)
for f in [bin, helper, *fw.iterdir()]:
    for path in links(f):
        if path == "@rpath/" + f.name:
            continue
        path = path.replace("@executable_path", str(bin.parent)).replace(
            "@loader_path", str(f.parent)
        )
        if (
            not Path(path).resolve().is_relative_to(contents)
            or not Path(path).is_file()
        ):
            raise RuntimeError(f"Unresolved dependency in {f.name}: {path}")
print(len(libs), "dylibs + ONNX; min OS", minimum, "ad hoc signature OK")
