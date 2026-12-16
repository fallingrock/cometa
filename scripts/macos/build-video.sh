#!/bin/bash
# Build the release video runtime in a fresh temporary directory. Both the
# distribution and the local upgrade rehearsal use the same source hash.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
export MACOSX_DEPLOYMENT_TARGET=14.0
script_dir=$(cd "$(dirname "$0")" && pwd)
repo_root=$(cd "$script_dir/../.." && pwd)
patch_file="$repo_root/scripts/macos/avfoundation-9.1.patch"
if [[ ! -f "$patch_file" ]]; then
    echo "missing FFmpeg avfoundation patch: $patch_file" >&2
    exit 1
fi
cd "$1"
src=ffmpeg-9.1.tar.xz
if [[ $# == 2 ]]; then
    cp "$2" "$src"
else
    curl --fail --silent --show-error --location --retry 3 --proto '=https' --proto-redir '=https' \
        "https://ffmpeg.org/releases/$src" -o "$src"
fi
echo "1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433  $src" | shasum -c -a 256
tar -xf "$src"
prefix="$PWD/ffmpeg"
cd ffmpeg-9.1
# a0058c20: interrupted reads, first-frame wait and USB disconnect handling.
patch -p1 < "$patch_file"
./configure --prefix="$prefix" --enable-shared --disable-static --disable-doc \
    --disable-debug --disable-ffplay --disable-ffprobe --disable-autodetect \
    --enable-pthreads --enable-avfoundation --enable-videotoolbox --enable-audiotoolbox \
    --enable-zlib --enable-bzlib --enable-iconv --enable-securetransport \
    --extra-cflags=-mmacosx-version-min=14.0 \
    --extra-ldflags='-mmacosx-version-min=14.0 -Wl,-headerpad_max_install_names'
make -j5 EXTRALIBS=-liconv
make install EXTRALIBS=-liconv
