#!/bin/bash
# Developer ID distribution on an Apple Silicon Mac with a signed-in Xcode.
# Build only from a reviewed local tag. No GitHub writes or credential exports.
set -euo pipefail
cd "$(dirname "$0")/../.."
die() { echo "$*" >&2; exit 1; }
usage="Usage: bash scripts/macos/distribute.sh {archive|submit|package} vX.Y.Z"
[[ $# == 2 && $2 =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "$usage"
[[ $(uname -sm) == 'Darwin arm64' ]] || die "Requires Apple Silicon."
tag=$2
version=${tag#v}
dest="$PWD/target/distribution/$tag"
archive="$dest/Cometa.xcarchive"
zip=Cometa-macOS-arm64.zip
bundle=io.github.josete734.cometa
unset ORT_DYLIB_PATH FFMPEG_BIN
work=$(mktemp -d /private/tmp/cometa-release.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
export COMETA_NO_AUDIO=1 COMETA_HOME="$work/test" COMETA_MODELS_DIR="$work/test/models" COMETA_FLIGHTS="$work/test/flights"

build_video() (
    cd "$work"
    local src=ffmpeg-9.1.tar.xz
    curl --fail --silent --show-error --location --retry 3 --proto '=https' --proto-redir '=https' \
        "https://ffmpeg.org/releases/$src" -o "$src"
    echo "1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433  $src" | shasum -c -a 256
    tar -xf "$src"
    cd ffmpeg-9.1
    ./configure --prefix="$FFMPEG_DIR" --enable-shared --disable-static --disable-doc \
        --disable-debug --disable-ffplay --disable-ffprobe --disable-autodetect \
        --enable-pthreads --enable-avfoundation --enable-videotoolbox --enable-audiotoolbox \
        --enable-zlib --enable-bzlib --enable-iconv --enable-securetransport \
        --extra-cflags=-mmacosx-version-min=14.0 \
        --extra-ldflags='-mmacosx-version-min=14.0 -Wl,-headerpad_max_install_names'
    make -j5 EXTRALIBS=-liconv
    make install EXTRALIBS=-liconv
)

check_app() {
    local app=$1 info="$1/Contents/Info.plist"
    [[ $(plutil -extract CFBundleIdentifier raw "$info") == "$bundle" &&
       $(plutil -extract CFBundleShortVersionString raw "$info") == "$version" &&
       $(plutil -extract LSMinimumSystemVersion raw "$info") == 14.0 ]] || die "Unexpected bundle metadata"
    codesign --verify --deep --strict "$app"
    local -x PATH=/usr/bin:/bin:/usr/sbin:/sbin
    "$app/Contents/MacOS/Cometa" --selftest >"$work/selftest.log"
    grep -F 'ONNX Runtime: OK' "$work/selftest.log"
    grep -F 'OK LOCAL' "$work/selftest.log"
    "$app/Contents/MacOS/ffmpeg" -hide_banner -devices 2>&1 | grep avfoundation
}

case "$1" in
archive)
    [[ ! -e "$archive" ]] || die "Archive already exists"
    identity=${COMETA_SIGN_IDENTITY:-}
    [[ "$identity" =~ ^[A-Fa-f0-9]{40}$ ]] || die "Set COMETA_SIGN_IDENTITY to a Developer ID Application certificate fingerprint"
    security find-identity -v -p codesigning | grep -iF "$identity" | grep -F 'Developer ID Application:' >/dev/null || die "Missing signing identity"
    mkdir "$work/source"
    git archive "refs/tags/$tag" | tar -xf - -C "$work/source"
    (
        cd "$work/source"
        python3 -B scripts/verify_release.py --check-historical-tag "$tag"
    )
    export MACOSX_DEPLOYMENT_TARGET=14.0 FFMPEG_DIR="$work/ffmpeg"
    PATH=/usr/bin:/bin:/usr/sbin:/sbin build_video
    PATH="$FFMPEG_DIR/bin:$PATH" PKG_CONFIG_PATH="$FFMPEG_DIR/lib/pkgconfig" \
        COMETA_INSTALL_DIR="$work/build" bash "$work/source/scripts/install-macos.sh"
    app="$work/build/Cometa.app"
    lic="$app/Contents/Resources/Licenses"
    cp "$work/ffmpeg-9.1.tar.xz" "$work/ffmpeg-9.1/COPYING.LGPLv2.1" "$work/ffmpeg-9.1/LICENSE.md" "$lic/"
    cp scripts/macos/distribute.sh "$lic/FFmpeg-build.txt"
    cat > "$lic/FFmpeg-macOS.txt" <<'NOTICE'
Cometa includes FFmpeg 9.1, dynamically linked under LGPL 2.1 or later.
This software is based in part on the work of the Independent JPEG Group.
The adjacent archive contains the full, unmodified FFmpeg source, including IJG.
See build_video in FFmpeg-build.txt for build flags and the source checksum.
Cometa's scripts/macos/package.py adjusts install names before signing.
NOTICE
    for item in "$app"/Contents/Frameworks/*.dylib "$app/Contents/MacOS/ffmpeg" "$app"; do
        codesign --force --options runtime --timestamp --sign "$identity" "$item"
    done
    check_app "$app"
    mkdir -p "$dest" "$work/Cometa.xcarchive/Products/Applications"
    mv "$app" "$work/Cometa.xcarchive/Products/Applications/"
    python3 scripts/macos/archive.py "$work/Cometa.xcarchive" "$identity" "$work/upload.plist"
    mv "$work/Cometa.xcarchive" "$archive"
    mv "$work/upload.plist" "$dest/"
    echo "Ready for review in $archive"
    ;;
submit)
    [[ -d "$archive" && ! -e "$archive/Submissions" ]] || die "Missing or previously submitted archive"
    check_app "$archive/Products/Applications/Cometa.app"
    xcodebuild -exportArchive -archivePath "$archive" -exportPath "$work/upload" \
        -exportOptionsPlist "$dest/upload.plist"
    ;;
package)
    [[ -d "$archive/Submissions" ]] || die "Submit the archive first"
    [[ ! -e "$dest/$zip" && ! -e "$dest/$zip.sha256" ]] || die "Package already exists"
    xcodebuild -exportNotarizedApp -archivePath "$archive" -exportPath "$work/approved"
    cd "$work"
    ditto -c -k --sequesterRsrc --keepParent approved/Cometa.app "$zip"
    ditto -x -k "$zip" extracted
    app="$work/extracted/Cometa.app"
    xcrun stapler validate "$app"
    spctl --assess --type exec -vv "$app"
    syspolicy_check distribution "$app"
    check_app "$app"
    shasum -a 256 "$zip" > "$zip.sha256"
    mv "$zip" "$zip.sha256" "$dest/"
    echo "Verified $dest/$zip"
    ;;
*) die "$usage" ;;
esac
