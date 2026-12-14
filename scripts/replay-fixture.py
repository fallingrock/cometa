#!/usr/bin/env python3
"""Generate an offline, synthetic mission. Requires the FFmpeg CLI with libx264."""
import argparse
import datetime
import json
from pathlib import Path
import subprocess

START = 1_791_794_520


def generate(folder: Path) -> None:
    folder.mkdir(parents=True, exist_ok=False)
    with (folder / "test flight.csv").open("w", encoding="utf-8") as csv:
        csv.write("ts,alt_m,batt_soc,speed_ms,link_age_ms,sats,yaw\n")
        for t in range(26):
            age = "" if t == 12 else 30 + t
            csv.write(f"{START+t},{t},{99-t},2,{age},0,{(359+t)%360}\n")
    for start, color in [(0, "red"), (15, "blue")]:
        stamp = datetime.datetime.fromtimestamp(START + start).strftime("%Y%m%d-%H%M%S")
        pair = folder / f"video-{stamp}-000"
        pair.mkdir()
        for track in ("clean", "hud"):
            boxes = [f"drawbox=x=0:y=0:w=iw:h=32:color={color}:t=fill"]
            if track == "hud":
                boxes.append("drawbox=x=0:y=ih-32:w=iw:h=32:color=white:t=fill")
            subprocess.run(
                ["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                 "testsrc=size=640x360:rate=30:duration=10:decimals=2",
                 "-vf", ",".join(boxes), "-pix_fmt", "yuv420p", "-an", "-c:v",
                 "libx264", "-bf", "3", "-g", "60", "-movflags", "+faststart",
                 str(pair / f"{track}.mp4")], check=True,
            )
        with (pair / "timeline.jsonl").open("w", encoding="utf-8") as out:
            for n in range(300):
                pts = round(1000 * n / 30)
                t = start + n / 30
                row = {
                    "pts_ms": pts, "received_unix_ms": (START + start) * 1000 + pts,
                    "altitude_m": t, "battery": 99 - int(t), "sats": 0, "speed_ms": 2,
                    "rx_age_s": (30 + t) / 1000, "heading_deg": (359 + t) % 360,
                }
                out.write(json.dumps(row) + "\n")
    print(folder / "test flight.csv")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="New folder to create")
    generate(parser.parse_args().folder)
