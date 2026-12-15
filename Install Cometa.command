#!/bin/bash
# Finder entry point for the checked-out source package on Apple Silicon.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
if [[ "$(uname -sm)" != 'Darwin arm64' ]]; then
    echo 'Cometa requires an Apple Silicon Mac and a native terminal.'
    exit 1
fi
echo "Cometa · local installation / instalación local"
echo "The first build takes several minutes. La primera compilación tardará unos minutos."
if ! xcode-select -p >/dev/null 2>&1; then
    echo 'Install the Xcode command line tools first: xcode-select --install'
    exit 1
fi
missing=()
for tool in cargo pkg-config ffmpeg python3; do
    command -v "$tool" >/dev/null || missing+=("$tool")
done
if [[ ${#missing[@]} -gt 0 ]]; then
    echo "Missing / faltan: ${missing[*]}"
    echo 'See docs/macos.md for setup instructions. Consulta docs/macos.md para instalar los requisitos.'
    exit 1
fi
bash scripts/install-macos.sh
target="${COMETA_INSTALL_DIR:-$HOME/Applications}/Cometa.app"
echo "Ready / listo · $target"
if [[ -t 0 ]]; then
    open -R "$target"
fi
