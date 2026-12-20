#!/bin/zsh
# Ejecutar en macOS desde un clon con FFmpeg. Conservar los errores de cargo.
set -euo pipefail
cd "$(dirname "$0")/.."

source scripts/macos/ffmpeg-env.sh

echo "== Formato y clippy =="
cargo fmt --all --check
cargo clippy --locked -p cometa-core --no-default-features --all-targets -- -D warnings
cargo clippy --locked --workspace --all-targets -- -D warnings

# Keep the tests away from the pilot's settings, credentials and removable media.
scratch=$(mktemp -d "${TMPDIR:-/tmp}/cometa-verify.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export COMETA_HOME="$scratch/tests/home" COMETA_MODELS_DIR="$scratch/tests/models" COMETA_FLIGHTS="$scratch/tests/flights"
echo "== Pruebas =="
cargo test --locked -p cometa-core --no-default-features
cargo test --locked --workspace
python3 -X utf8 -B scripts/verify_flight_review.py

echo "== Compilación y diagnóstico local =="
cargo build --locked --release -p cometa
bin="${CARGO_TARGET_DIR:-target}/release/cometa"
export COMETA_HOME="$scratch/home" COMETA_MODELS_DIR="$scratch/models" COMETA_FLIGHTS="$scratch/flights"
"$bin" --version
"$bin" --selftest | tee "$scratch/selftest"
grep -q 'OK LOCAL' "$scratch/selftest"

echo "== Demo en un perfil vacío =="
export COMETA_SCREENSHOT="$scratch/demo.png"
COMETA_DEMO_CLOSE=6 "$bin" --demo
test -s "$COMETA_SCREENSHOT"
echo "Verificación completa"
