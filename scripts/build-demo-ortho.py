"""Build the aerial photo under the demo drone from IGN's PNOA orthophoto.

Downloads the Web Mercator tiles around the demo home from the PNOA WMTS
(IGN / CNIG, CC BY 4.0 scne.es), joins them into one JPEG per zoom level in
crates/core/assets and prints the tile origins for LEVELS in
crates/core/src/demo_ortho.rs. Needs Pillow.

    python3 scripts/build-demo-ortho.py <tile-cache-dir>
"""
import io
import math
import os
import sys
import time
import urllib.request
from pathlib import Path

from PIL import Image

# Keep in step with HOME in crates/core/src/demo.rs.
HOME = (40.62365, -3.63916)
# Zoom and tiles per side: about 520 m at 23 cm/px, 1.6 km at 91 cm/px and
# 6.5 km at 3.6 m/px.
LEVELS = [(19, 9), (17, 7), (15, 7)]
URL = ("https://www.ign.es/wmts/pnoa-ma?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0"
       "&LAYER=OI.OrthoimageCoverage&STYLE=default&TILEMATRIXSET=GoogleMapsCompatible"
       "&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}&FORMAT=image/jpeg")
OUT = Path(__file__).resolve().parent.parent / "crates/core/assets"


def tile_xy(lat, lon, z):
    n = 2 ** z
    x = (lon + 180) / 360 * n
    y = (1 - math.asinh(math.tan(math.radians(lat))) / math.pi) / 2 * n
    return x, y


def decode(data, name):
    image = Image.open(io.BytesIO(data))
    if image.format != "JPEG" or image.size != (256, 256):
        raise ValueError(f"{name} is not a 256 px JPEG tile")
    return image.convert("RGB")


def tile(cache, z, x, y):
    path = cache / f"{z}_{x}_{y}.jpg"
    if path.exists():
        return decode(path.read_bytes(), path)
    request = urllib.request.Request(URL.format(z=z, x=x, y=y),
                                     headers={"User-Agent": "Cometa build-demo-ortho"})
    with urllib.request.urlopen(request, timeout=30) as response:
        data = response.read()
    # Check before caching: an error page saved as a tile would fail every rerun.
    image = decode(data, path)
    path.write_bytes(data)
    time.sleep(0.05)
    return image


def main():
    cache = Path(sys.argv[1])
    cache.mkdir(parents=True, exist_ok=True)
    for z, side in LEVELS:
        x, y = tile_xy(*HOME, z)
        col, row = int(x) - side // 2, int(y) - side // 2
        mosaic = Image.new("RGB", (side * 256, side * 256))
        for j in range(side):
            for i in range(side):
                mosaic.paste(tile(cache, z, col + i, row + j), (i * 256, j * 256))
        out = OUT / f"demo-ortho-z{z}.jpg"
        mosaic.save(out, quality=90, optimize=True)
        print(f"    ({z}, {col}, {row}, {side}),  // {out.name}: {os.path.getsize(out)} bytes")


main()
