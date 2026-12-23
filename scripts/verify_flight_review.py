#!/usr/bin/env python3
"""Exercise offline flight review and HEVC recovery with synthetic media only."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TESTS = (
    "controller::tests::recording_remux_writes_real_mp4_once",
    "player::share::tests::export_fixture",
    "player::tests::external_b_frame_fixture",
    "player::tests::reverse_seek_matches_continuous_playback",
    "player::tests::review_soak",
    "recovery::tests::recover_closed_hevc_via_the_offline_worker",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def probe(path, entries):
    result = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "0", "-show_entries",
         entries, "-of", "json", str(path)],
        capture_output=True, check=True, timeout=30,
    )
    require(not result.stderr, f"Decode errors in {path.name}")
    return json.loads(result.stdout)


def sources(folder):
    return {f.relative_to(folder): hashlib.sha256(f.read_bytes()).digest()
            for f in folder.rglob("*") if f.is_file()}


def check_movies(folder):
    movies = sorted(folder.glob("*/*.mp4"))
    require(len(movies) == 4, "Expected two clean/HUD pairs")
    for movie in movies:
        info = probe(movie, "stream=codec_name,avg_frame_rate,width,height:frame=pict_type")
        stream = info["streams"][0]
        frames = info["frames"]
        require(stream["codec_name"] == "h264" and stream["avg_frame_rate"] == "30/1"
                and (stream["width"], stream["height"]) == (640, 360) and len(frames) == 300
                and any(f["pict_type"] == "B" for f in frames),
                f"{movie.name} must exercise 640x360 H.264 with B frames at 30 fps")


def seek_movies(folder):
    """Two tiny clips where keyframe decode order differs from display order."""
    folder.mkdir()
    source = ["-f", "lavfi", "-i", "testsrc2=s=160x96:r=30:d=10"]

    def encode(*args):
        subprocess.run(["ffmpeg", "-v", "error", *args], check=True, timeout=90)

    encode(*source, "-c:v", "libx265", "-g", "60", "-bf", "3",
           "-x265-params", "log-level=error:pools=2:open-gop=1", str(folder / "hevc.mp4"))
    encode(*source, "-c:v", "libx264", "-g", "60", "-bf", "3", "-vf",
           "select='not(mod(n,2))+between(t,3,5)+between(t,6,9)'", "-fps_mode", "vfr",
           str(folder / "variable.mp4"))
    encode("-i", str(folder / "variable.mp4"), "-c", "copy", "-movflags",
           "+empty_moov+frag_keyframe", str(folder / "fragmented.mp4"))
    for name in ("hevc", "fragmented"):
        info = probe(folder / f"{name}.mp4",
                     "stream=start_pts,time_base:frame=best_effort_timestamp,pict_type,key_frame")
        stream, frames = info["streams"][0], info["frames"]
        num, den = map(int, stream["time_base"].split("/"))
        pts = [(f["best_effort_timestamp"] - stream["start_pts"]) * num / den for f in frames]
        require(200 <= len(pts) <= 300 and pts[0] == 0 and all(a < b for a, b in zip(pts, pts[1:]))
                and sum(f["key_frame"] for f in frames) >= 3
                and any(f["pict_type"] == "B" for f in frames),
                f"{name} must exercise multiple groups of reordered pictures")
        if name == "fragmented":
            require(any(b - a > 0.06 for a, b in zip(pts, pts[1:])) and stream["start_pts"] > 0,
                    "Expected variable cadence and a nonzero presentation origin")
        (folder / f"{name}.json").write_text(json.dumps(pts), encoding="utf-8")


def check_subtitles(path, offset):
    # The second clip restarts its clock at 0, but its readings start at 15 s.
    expected = []
    for second in range(10):
        t = second + offset
        expected.append(
            f"{second + 1}\r\n"
            f"00:00:{second:02},000 --> 00:00:{second + 1:02},000\r\n"
            f"Altitud {t}.0 m · Velocidad 2.0 m/s\r\n"
            f"Batería {99 - t} % · Edad telemetría {30 + t} ms\r\n\r\n"
        )
    require(path.read_bytes() == "".join(expected).encode("utf-8"),
            f"Unexpected text, encoding or timing in {path.name}")
    packets = probe(path, "packet=pts_time,duration_time")["packets"]
    actual = [(float(p["pts_time"]), float(p["duration_time"])) for p in packets]
    require(actual == [(i, 1) for i in range(10)], f"Invalid cues in {path.name}")


def check_exports(folder):
    require({p.name for p in folder.iterdir()} ==
            {"review.json", "readings.json", "clean-01.srt", "hud-02.srt"},
            "Missing or unexpected exported files")
    # Compare complete objects so extra keys (GPS, identity, paths or absolute
    # timestamps) fail even if all the measurements are otherwise correct.
    summary = {
        "format": "cometa.review.v1",
        "review": {
            "duration_s": 25.0, "readable_clips": 2, "unreadable_clips": 0,
            "partial_clips": 0, "estimated_clocks": 0, "age_samples": 605,
            "peak_age_ms": 55.0, "dropped_pairs": None, "events_truncated": False,
            "events": [{"kind": "no_video", "start_s": 10.0, "end_s": 15.0}],
        },
    }
    readings = [
        {"elapsed_s": float(t), "altitude_m": float(t),
         "speed_m_s": 2.0, "battery_pct": float(99 - t)}
        for t in range(26)
    ]
    for name, expected in (("review.json", summary),
                           ("readings.json", {**summary, "readings": readings})):
        data = json.loads((folder / name).read_bytes())
        require(json.dumps(data, sort_keys=True) == json.dumps(expected, sort_keys=True),
                f"Unexpected fields, measurements or video gap in {name}")
    check_subtitles(folder / "clean-01.srt", 0)
    check_subtitles(folder / "hud-02.srt", 15)


def run_tests(env, seconds):
    result = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "-p", "cometa", "--bin", "cometa",
         "--", "--ignored", "--exact", "--test-threads=1", "--show-output",
         "--format", "pretty", "--color", "never", *TESTS],
        cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        encoding="utf-8", errors="replace", timeout=seconds + 600,
    )
    print(result.stdout, flush=True)
    result.check_returncode()
    # Rust returns success for zero tests if a test was renamed or disabled.
    # Its last line holds it: on Windows DirectShow writes in the middle of the others.
    require(re.search(rf"^test result: ok\. {len(TESTS)} passed;", result.stdout, re.MULTILINE),
            f"Expected all {len(TESTS)} offline tests")


def verify(work, seconds):
    for tool in ("ffmpeg", "ffprobe"):
        exe = shutil.which(tool)
        require(exe, f"Missing {tool} on PATH")
        if os.name == "nt" and "FFMPEG_DIR" in os.environ:
            bindir = Path(os.environ["FFMPEG_DIR"]) / "bin"
            require(Path(exe).resolve().parent == bindir.resolve(),
                    f"{tool} must come from FFMPEG_DIR/bin")
    folder, out = work / "test flight", work / "exports"
    env = {k: v for k, v in os.environ.items() if not k.startswith("COMETA_")}
    # Rust's isolated_home also builds its test profile under env::temp_dir().
    env.update(TMPDIR=str(work), TEMP=str(work), TMP=str(work),
               COMETA_HOME=str(work / "home"), COMETA_FLIGHTS=str(work / "flights"),
               COMETA_MODELS_DIR=str(work / "models"), COMETA_LANG="es",
               COMETA_REPLAY=str(folder / "test flight.csv"), COMETA_REVIEW_OUT=str(out),
               COMETA_SOAK_SECONDS=str(seconds))
    subprocess.run([sys.executable, "-X", "utf8", "scripts/replay-fixture.py", str(folder)],
                   check=True, cwd=ROOT, env=env, timeout=120, stdout=subprocess.DEVNULL)
    seek_movies(work / "seek")
    original = sources(folder)
    check_movies(folder)
    run_tests(env, seconds)
    require(sources(folder) == original, "Review modified the original mission")
    check_exports(out)
    print("Verified 4 MP4s, 1 video gap, 26 readings, 20 subtitle cues, reverse seeks on two clips and HEVC recovery.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=int, default=45, help="Total soak duration (30–7200)")
    args = parser.parse_args()
    if not 30 <= args.seconds <= 7200:
        parser.error("--seconds must be between 30 and 7200")
    with tempfile.TemporaryDirectory(prefix="cometa-review-") as tmp:
        verify(Path(tmp).resolve(), args.seconds)
