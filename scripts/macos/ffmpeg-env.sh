# Sourced by the local installer (bash) and verification suite (zsh).
# Match ffmpeg-sys-next: an explicit prefix takes precedence over pkg-config.
if [[ -z "${FFMPEG_DIR:-}" ]]; then
    if command -v pkg-config >/dev/null && pkg-config --exists libavcodec libavdevice; then
        return 0
    fi
    if command -v brew >/dev/null; then
        FFMPEG_DIR=$(brew --prefix ffmpeg 2>/dev/null || true)
    fi
fi
if [[ -z "${FFMPEG_DIR:-}" || ! -f "$FFMPEG_DIR/include/libavcodec/avcodec.h" ||
      ! -f "$FFMPEG_DIR/include/libavdevice/avdevice.h" ||
      ! -f "$FFMPEG_DIR/lib/libavcodec.dylib" || ! -f "$FFMPEG_DIR/lib/libavdevice.dylib" ]]; then
    echo 'Missing FFmpeg development libraries. Set FFMPEG_DIR or see docs/macos.md.' >&2
    return 1
fi
export FFMPEG_DIR
