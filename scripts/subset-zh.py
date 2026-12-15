#!/usr/bin/env python3
"""Regenerate the Simplified Chinese UI font with fonttools and a verified local TTF."""
import argparse
import hashlib
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

SOURCE = "https://raw.githubusercontent.com/google/fonts/2894aab31764f10f29c421bdfd2340d3b382d384/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf"
DIGEST = "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da"
ASSETS = Path(__file__).resolve().parents[1] / "crates/cometa/assets"
DEST = ASSETS / "fonts/NotoSansSC-UI.ttf"


def build(source: Path) -> None:
    if hashlib.sha256(source.read_bytes()).hexdigest() != DIGEST:
        raise SystemExit(f"Unexpected font. Download {SOURCE}")
    text = [
        line
        for path in sorted((ASSETS / "i18n").glob("*.tsv"))
        for line in path.read_text(encoding="utf-8").splitlines()
        if line and not line.startswith("es\ten\tfr\t")
    ]
    needed = {ord(c) for line in text for c in line.split("\t")[-1]}
    # Keep characters used outside ui.tsv (including legacy reports).
    with TTFont(DEST) as old:
        needed.update(old.getBestCmap())
    with TTFont(source, recalcTimestamp=False) as font:
        sub = subset.Subsetter()
        sub.populate(unicodes=needed)
        sub.subset(font)
        instantiateVariableFont(font, {"wght": 450}, inplace=True)
        missing = {n for n in needed - font.getBestCmap().keys() if 0x4E00 <= n <= 0x9FFF}
        if missing:
            raise SystemExit(f"Missing characters: {missing}")
        font.save(DEST)
        print(f"{len(font.getBestCmap())} code points in {DEST.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("font", type=Path, help=SOURCE)
    build(parser.parse_args().font)
