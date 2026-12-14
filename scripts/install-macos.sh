#!/bin/bash
# Local build only. A distribution build requires a Developer ID and notarization.
set -euo pipefail
if [[ $# -eq 1 && "${1-}" == --help ]]; then
    echo "Usage: bash scripts/install-macos.sh [--allow-downgrade]"
    exit 0
fi
cd "$(dirname "$0")/.."
if [[ "$(uname -sm)" != "Darwin arm64" ]]; then
    echo "This installer requires Apple Silicon and a native macOS terminal." >&2
    exit 1
fi
python3 -c 'import sys; sys.exit(sys.version_info < (3, 9))' || { echo "Python 3.9 or later is required." >&2; exit 1; }
version=$(awk -F '"' '/^version = /{print $2; exit}' Cargo.toml)
dest="${COMETA_INSTALL_DIR:-$HOME/Applications}"
python3 -B scripts/macos/check_install.py "$dest/Cometa.app" "$version" "$@"
for tool in cargo pkg-config ffmpeg iconutil codesign; do
    command -v "$tool" >/dev/null || { echo "Missing $tool. See docs/macos.md" >&2; exit 1; }
done
xcode-select -p >/dev/null
pkg-config --exists libavcodec libavdevice || { echo 'Missing FFmpeg development libraries.' >&2; exit 1; }
export CARGO_TARGET_DIR="$PWD/target/macos"
export RUSTFLAGS="--remap-path-prefix=$HOME=/local -C link-arg=-Wl,-headerpad_max_install_names"
cargo build --release --locked -p cometa
mkdir -p "$dest"
dest=$(cd "$dest" && pwd)
work=$(mktemp -d "$dest/.cometa-build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/ort"
(
cd "$work"
curl --retry 3 --connect-timeout 20 --fail --silent --show-error --location --proto '=https' --proto-redir '=https' 'https://files.pythonhosted.org/packages/6f/a4/480cd367bc135dd9951c89d461cc6af6be9302cd2ce91e231f6cb0e7ee1b/onnxruntime-1.32.0-cp312-cp312-macosx_14_0_arm64.whl' -o ort.whl
printf '%s  ort.whl\n' 'd52510bbbcc880c13b826f7d75cdf33ac5cf0bb864d960000fc29ce73f0cb83e' | shasum -a 256 -c -
unzip -p ort.whl 'onnxruntime/capi/libonnxruntime.1.32.0.dylib' > ort/libonnxruntime.dylib
unzip -p ort.whl 'onnxruntime/LICENSE' > ort/LICENSE
unzip -p ort.whl 'onnxruntime/ThirdPartyNotices.txt' > ort/ThirdPartyNotices.txt
)
python3 scripts/macos/package.py "$work" "$(command -v ffmpeg)"
app="$work/Cometa.app"
unset ORT_DYLIB_PATH FFMPEG_BIN
check_version() {
    local reported
    reported=$("$1/Contents/MacOS/Cometa" --version) || return 1
    [[ -n "$version" && "$reported" == "Cometa $version "* ]]
}
export COMETA_HOME="$work/test" COMETA_MODELS_DIR="$work/test/models" COMETA_FLIGHTS="$work/test/flights"
check_version "$app"
"$app/Contents/MacOS/Cometa" --selftest > "$work/selftest.txt"
cat "$work/selftest.txt"
grep -q 'ONNX Runtime: OK' "$work/selftest.txt"
grep -q 'OK LOCAL' "$work/selftest.txt"
"$app/Contents/MacOS/ffmpeg" -version >/dev/null
codesign --verify --deep --strict "$app"
backup=
target="$dest/Cometa.app"
# The destination could have changed while building. Never run the old app.
python3 -B scripts/macos/check_install.py "$target" "$version" "$@"
if [[ -e "$target" || -L "$target" ]]; then
    backup=$(mktemp -d "$dest/Cometa-backup.XXXXXXXX")
    mv "$target" "$backup/"
    echo "Previous app saved in $backup"
fi
if ! mv "$app" "$target"; then
    if [[ -n "${backup:-}" ]]; then mv "$backup/Cometa.app" "$target"; fi
    exit 1
fi
if ! check_version "$target" || ! codesign --verify --deep --strict "$target"; then
    echo "Bundle verification failed after installation. Rolling back." >&2
    mv "$target" "$work/rejected.app"
    if [[ -n "$backup" ]]; then mv "$backup/Cometa.app" "$target"; fi
    exit 1
fi
echo "Cometa $version installed locally in $target"
