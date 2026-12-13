"""Build the bundled offline overview from public-domain Natural Earth GeoJSON.

Pass a folder containing 50m_admin_0_countries.json and
10m_populated_places_simple.json from
https://github.com/nvkelso/natural-earth-vector/tree/master/geojson
(remove the ne_ prefix and change .geojson to .json).
"""
import gzip
import hashlib
import json
import math
from pathlib import Path
import sys


def features(name, checksum):
    raw = (Path(sys.argv[1]) / (name + ".json")).read_bytes()
    if hashlib.sha256(raw).hexdigest() != checksum:
        raise ValueError(f"{name} has changed. Check the source before updating.")
    return json.loads(raw)["features"]


def project(lon, lat):
    lat = min(85.05112878, max(-85.05112878, lat))
    return [round(6378137 * math.radians(lon)),
            round(6378137 * math.asinh(math.tan(math.radians(lat))))]


shapes = []
places = []
for f in features("50m_admin_0_countries", "3e458fc036ad0a66411f2c1e6cac49c5d7bfb81cb1123bc513b22511a2b7fdeb"):
    g, p = f["geometry"], f["properties"]
    polygons = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
    for poly in polygons:
        ring = [project(x, y) for x, y in poly[0]]
        shapes.append([p["ADM0_A3"] == "ESP", ring])
    places.append([p["NAME_ES"], p["NAME_EN"], "", project(p["LABEL_X"], p["LABEL_Y"]),
                   -max(1, int(p["LABELRANK"]))])
for f in features("10m_populated_places_simple", "fd3fa867a320cbd5c5b6bb5bc550afeec2939fb2cef688e508007282a55ac42f"):
    p = f["properties"]
    places.append([p["name"], p["nameascii"] or "", p["iso_a2"] or "",
                   project(p["longitude"], p["latitude"]), max(1, p["pop_max"])])
places.sort(key=lambda p: -p[4])
target = Path(__file__).resolve().parents[1] / "crates/core/assets/overview.json.gz"
target.parent.mkdir(exist_ok=True, parents=True)
payload = json.dumps([shapes, places], ensure_ascii=False, separators=(",", ":")).encode()
target.write_bytes(gzip.compress(payload, mtime=0))
