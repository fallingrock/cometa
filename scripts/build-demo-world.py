"""Build the 3D demo scene data: terrain grid, tree list and a debug PNG.

Terrain comes from IGN's MDT05 (PNOA-LiDAR digital terrain model) through the
INSPIRE WCS at servicios.idee.es (coverage Elevacion4258_5: ETRS89 geographic,
5 m posts, integer metres; IGN / CNIG, CC BY 4.0 scne.es). Trees are detected
on the demo orthophoto crates/core/assets/demo-ortho-z19.jpg (PNOA WMTS, same
source and licence as build-demo-ortho.py).

Outputs, deterministic — the same cache and inputs always produce
byte-identical files:

  crates/core/assets/demo-terrain.bin   CMTR v1: a 241x241 grid of 5 m cells
      over ±600 m around HOME. int16 heights in decimetres relative to
      home_h, row-major from the south row to the north row, each row
      west to east. Header: magic CMTR, u32 version=1, u32 nx, u32 ny,
      f32 cell_m, f32 west_e, f32 south_n, f32 home_h.
  crates/core/assets/demo-trees.csv     e_m,n_m,height_m,crown_r_m,kind with
      kind in {encina, pino, matorral}, metres east/north of HOME.

Also writes target/demo-world-debug.png (not committed): terrain hillshade
with the detected crowns drawn over the orthophoto, for eyeballing the
alignment.

The MDT05 grid stores integer metres, so raw heights terrace in 1 m steps.
The resampled grid is smoothed with a small separable gaussian: sigma 1.5
cells, radius ceil(3*sigma) = 5, weights exp(-k^2 / 2 sigma^2) normalised,
applied horizontally then vertically with edge replication.

Positions use the app's equirectangular convention (demo_sim.rs):
e = (lon - lon0) * 111320 * cos(lat0), n = (lat - lat0) * 111320.

    python3 -I scripts/build-demo-world.py <tile-cache-dir>
"""

import array
import hashlib
import io
import math
import ssl
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections import deque
from pathlib import Path

from PIL import Image, ImageDraw

# Keep in step with HOME in crates/core/src/demo.rs.
HOME = (40.62365, -3.63916)
M_PER_DEG = 111320.0
GRID = 241  # samples per side: 241 * 5 m = 1200 m span
CELL_M = 5.0
HALF_SPAN_M = (GRID - 1) * CELL_M / 2  # 600.0 m around HOME
FETCH_MARGIN_M = 640.0  # download a bit extra so grid samples stay inside
WCS_URL = "https://servicios.idee.es/wcs-inspire/mdt"
COVERAGE = "Elevacion4258_5"  # MDT05 in ETRS89 geographic; see GetCapabilities
ORTHO_PATH = (
    Path(__file__).resolve().parent.parent / "crates/core/assets/demo-ortho-z19.jpg"
)
OUT_DIR = Path(__file__).resolve().parent.parent / "crates/core/assets"
DEBUG_PNG = Path(__file__).resolve().parent.parent / "target/demo-world-debug.png"
# z19 mosaic origin, keep in step with LEVELS in crates/core/src/demo_ortho.rs.
ORTHO_ZOOM, ORTHO_COL, ORTHO_ROW = 19, 256_840, 197_289

# Tree detection: dark-green crowns on dry grass, at half resolution (0.453 m/px).
MASK_LUM_MAX = 110  # dry grass is much brighter (mean ~140)
TREE_MIN_M, TREE_MAX_M = 6.0, 12.0  # isolated crown diameter of a tree
MATORRAL_MIN_M, MATORRAL_MAX_M = 1.5, 6.0
ISOLATION_MAX = 0.25  # mask fraction in the 6-14 m annulus below which
# a crown counts as isolated on open grass
ISOLATION_IN_M, ISOLATION_OUT_M = 6.0, 14.0
PINO_GREEN_MIN = 7.0  # mean G-R at or above this reads as pine
HOME_CLEARANCE_M = 8.0  # take-off clearing: nothing within this radius
TREE_CAP = 2500

BLUR_SIGMA = 1.5  # cells; the terraces are 1 m steps every ~5 m
BLUR_RADIUS = 5  # ceil(3 * BLUR_SIGMA)


def open_url(request):
    """GET with urllib, falling back to the macOS keychain roots.

    services.idee.es chains to HARICA TLS RSA Root CA 2021, which the Python
    system CA bundle (/private/etc/ssl/cert.pem) does not carry while the
    macOS keychain does, so verification fails under mise's python3.
    """
    try:
        with urllib.request.urlopen(
            request, timeout=60, context=ssl.create_default_context()
        ) as response:
            return response.read()
    except urllib.error.URLError as err:
        if (
            not isinstance(err.reason, ssl.SSLCertVerificationError)
            or sys.platform != "darwin"
        ):
            raise
        roots = subprocess.run(
            [
                "security",
                "find-certificate",
                "-a",
                "-p",
                "/System/Library/Keychains/SystemRootCertificates.keychain",
            ],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        with urllib.request.urlopen(
            request, timeout=60, context=ssl.create_default_context(cadata=roots)
        ) as response:
            return response.read()


def fetch(cache, name, url, ok):
    """Download once, validate before caching, then reuse (build-demo-ortho.py pattern)."""
    path = cache / name
    if path.exists():
        data = path.read_bytes()
        ok(data)
        return data
    data = open_url(
        urllib.request.Request(url, headers={"User-Agent": "Cometa build-demo-world"})
    )
    ok(data)  # an error page cached as data would fail every rerun
    path.write_bytes(data)
    time.sleep(0.05)
    return data


def read_pixels(img):
    """Single-band raster samples as an array; only the modes MDT TIFFs arrive as."""
    code = {"I": "i", "I;16": "h", "I;16S": "h", "F": "f"}.get(img.mode)
    if code is None:
        raise ValueError(f"unsupported MDT raster mode {img.mode}")
    out = array.array(code)
    out.frombytes(img.tobytes())
    return out


def validate_mdt(data, bbox):
    """The WCS must return the requested box of MDT05, not an error page."""
    west, south, east, north = bbox
    img = Image.open(io.BytesIO(data))
    if img.format != "TIFF":
        raise ValueError("MDT response is not a TIFF")
    tags = img.tag_v2
    if 33550 not in tags or 33922 not in tags:
        raise ValueError("MDT TIFF has no ModelPixelScale/ModelTiepoint tags")
    sx, sy, _ = tags[33550]
    tie = tags[33922]
    if abs(tie[0]) > 0.5 or abs(tie[1]) > 0.5:
        raise ValueError("MDT tiepoint is not at raster pixel (0, 0)")
    # GDAL corner convention: tiepoint is the north-west corner of pixel (0, 0).
    if abs(tie[3] - west) > sx or abs(tie[4] - north) > sy:
        raise ValueError(
            f"MDT extent {tie[3]:.6f},{tie[4]:.6f} is not the requested box"
        )
    width, height = img.size
    px = read_pixels(img)
    if len(px) != width * height:
        raise ValueError("MDT pixel count does not match the image size")
    if min(px) < -50 or max(px) > 3500:
        raise ValueError(
            f"MDT elevations {min(px)}..{max(px)} m are implausible for Spain"
        )


def sample_raster(px, width, height, west, north, sx, sy, lon, lat):
    """Bilinear sample of the MDT raster (row 0 = north), clamped at the edges."""
    fx = (lon - west) / sx - 0.5
    fy = (north - lat) / sy - 0.5
    x0, y0 = math.floor(fx), math.floor(fy)
    tx, ty = fx - x0, fy - y0

    def at(i, j):
        i = min(max(i, 0), width - 1)
        j = min(max(j, 0), height - 1)
        return px[j * width + i]

    top = at(x0, y0) * (1 - tx) + at(x0 + 1, y0) * tx
    bottom = at(x0, y0 + 1) * (1 - tx) + at(x0 + 1, y0 + 1) * tx
    return top * (1 - ty) + bottom * ty


def blur(grid):
    """Separable gaussian, sigma BLUR_SIGMA cells, edge replication (see docstring)."""
    weights = [
        math.exp(-(k * k) / (2 * BLUR_SIGMA**2))
        for k in range(-BLUR_RADIUS, BLUR_RADIUS + 1)
    ]
    total = sum(weights)
    weights = [w / total for w in weights]
    n = GRID

    def clamp(v):
        return min(max(v, 0), n - 1)

    horizontal = [[0.0] * n for _ in range(n)]
    for j in range(n):
        row = grid[j]
        for i in range(n):
            acc = 0.0
            for k, wk in enumerate(weights):
                acc += wk * row[clamp(i + k - BLUR_RADIUS)]
            horizontal[j][i] = acc
    out = [[0.0] * n for _ in range(n)]
    for j in range(n):
        for i in range(n):
            acc = 0.0
            for k, wk in enumerate(weights):
                acc += wk * horizontal[clamp(j + k - BLUR_RADIUS)][i]
            out[j][i] = acc
    return out


def build_terrain(cache):
    """MDT05 resampled onto the demo grid, blurred; returns (grid, home_h)."""
    lat0, lon0 = HOME
    coslat = math.cos(math.radians(lat0))
    west = lon0 - FETCH_MARGIN_M / (M_PER_DEG * coslat)
    east = lon0 + FETCH_MARGIN_M / (M_PER_DEG * coslat)
    south = lat0 - FETCH_MARGIN_M / M_PER_DEG
    north = lat0 + FETCH_MARGIN_M / M_PER_DEG
    # DescribeCoverage first: fail early if the coverage id ever changes.
    fetch(
        cache,
        f"describe_{COVERAGE}.xml",
        f"{WCS_URL}?SERVICE=WCS&VERSION=2.0.1&REQUEST=DescribeCoverage&CoverageId={COVERAGE}",
        lambda data: COVERAGE.encode() in data,
    )
    # This MapServer-based WCS ignores the KVP BBOX; subsetting is subset=x()/y().
    url = (
        f"{WCS_URL}?SERVICE=WCS&VERSION=2.0.1&REQUEST=GetCoverage&CoverageId={COVERAGE}"
        f"&subset=x({west},{east})&subset=y({south},{north})&FORMAT=image/tiff"
    )
    bbox = (west, south, east, north)
    data = fetch(cache, "mdt05_demo.tif", url, lambda d: validate_mdt(d, bbox))
    img = Image.open(io.BytesIO(data))
    sx, sy, _ = img.tag_v2[33550]
    tie = img.tag_v2[33922]
    raster_west, raster_north = tie[3], tie[4]
    width, height = img.size
    px = read_pixels(img)
    grid = [[0.0] * GRID for _ in range(GRID)]
    for j in range(GRID):  # row 0 = south, as the format wants
        lat = lat0 + (-HALF_SPAN_M + j * CELL_M) / M_PER_DEG
        for i in range(GRID):
            lon = lon0 + (-HALF_SPAN_M + i * CELL_M) / (M_PER_DEG * coslat)
            grid[j][i] = sample_raster(
                px, width, height, raster_west, raster_north, sx, sy, lon, lat
            )
    grid = blur(grid)
    home_h = grid[GRID // 2][GRID // 2]  # HOME is exactly the centre sample
    return grid, home_h


def pixel_to_en(hx, hy):
    """Half-resolution ortho pixel coordinates to metres east/north of HOME."""
    n_px = 256 * 2**ORTHO_ZOOM
    lon = ((ORTHO_COL * 256 + 2 * hx + 1) / n_px) * 360.0 - 180.0
    y = (ORTHO_ROW * 256 + 2 * hy + 1) / n_px
    lat = math.degrees(math.atan(math.sinh(math.pi * (1.0 - 2.0 * y))))
    lat0, lon0 = HOME
    return (
        (lon - lon0) * M_PER_DEG * math.cos(math.radians(lat0)),
        (lat - lat0) * M_PER_DEG,
    )


def components(mask, width, height):
    """8-connected components, row-major scan; deterministic order."""
    seen = bytearray(width * height)
    out = []
    for start in range(width * height):
        if not mask[start] or seen[start]:
            continue
        queue = deque([start])
        seen[start] = 1
        pix = []
        while queue:
            p = queue.popleft()
            pix.append(p)
            x, y = p % width, p // width
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    nx, ny = x + dx, y + dy
                    if 0 <= nx < width and 0 <= ny < height:
                        neighbour = ny * width + nx
                        if mask[neighbour] and not seen[neighbour]:
                            seen[neighbour] = 1
                            queue.append(neighbour)
        out.append(pix)
    return out


def isolation(pix, cx, cy, mask, width, height, mpp):
    """Mask fraction in the annulus ISOLATION_IN_M..ISOLATION_OUT_M around a crown."""
    ri, ro = ISOLATION_IN_M / mpp, ISOLATION_OUT_M / mpp
    ri2, ro2 = ri * ri, ro * ro
    total = dark = 0
    for y in range(max(0, int(cy - ro)), min(height - 1, int(cy + ro)) + 1):
        base = y * width
        for x in range(max(0, int(cx - ro)), min(width - 1, int(cx + ro)) + 1):
            d2 = (x - cx) ** 2 + (y - cy) ** 2
            if ri2 <= d2 <= ro2:
                total += 1
                if mask[base + x]:
                    dark += 1
    return dark / total if total else 1.0


def detect_trees():
    """Crowns on the z19 orthophoto as (e, n, height, crown_r, kind), sorted by (n, e)."""
    img = Image.open(ORTHO_PATH).convert("RGB")
    if img.size != (2304, 2304):
        raise ValueError("demo-ortho-z19.jpg is not the 2304 px mosaic")
    side = img.width // 2
    half = img.resize((side, side), Image.BILINEAR)
    data = half.tobytes()
    # metres per half-resolution pixel at HOME's latitude
    mpp = 156543.03392 * math.cos(math.radians(HOME[0])) / 2**ORTHO_ZOOM * 2
    # dark-vegetation mask: low luminance and green not below red (dry grass and
    # shadows are brighter or brown; see the module docstring of the plan annex A)
    mask = bytearray(side * side)
    for p in range(side * side):
        r, g = data[3 * p], data[3 * p + 1]
        lum = (r * 299 + g * 587 + data[3 * p + 2] * 114) // 1000
        if lum < MASK_LUM_MAX and g >= r:
            mask[p] = 1
    trees = []
    for pix in components(mask, side, side):
        area = len(pix)
        diam = 2 * math.sqrt(area / math.pi) * mpp
        if not (MATORRAL_MIN_M <= diam < MATORRAL_MAX_M) and not (
            TREE_MIN_M <= diam <= TREE_MAX_M
        ):
            continue  # sub-pixel noise patches and merged dense scrub are skipped
        cx = sum(p % side for p in pix) / area
        cy = sum(p // side for p in pix) / area
        e, n = pixel_to_en(cx, cy)
        if math.hypot(e, n) < HOME_CLEARANCE_M:
            continue  # take-off clearing
        if diam >= TREE_MIN_M:
            if isolation(pix, cx, cy, mask, side, side, mpp) >= ISOLATION_MAX:
                continue  # dense scrub mass: it stays as photo albedo, no 3D shrub here
            gr = sum(data[3 * p + 1] - data[3 * p] for p in pix) / area
            if gr >= PINO_GREEN_MIN:
                kind, height = (
                    "pino",
                    10.0 + (diam - TREE_MIN_M) / (TREE_MAX_M - TREE_MIN_M) * 4.0,
                )
            else:
                kind, height = (
                    "encina",
                    6.0 + (diam - TREE_MIN_M) / (TREE_MAX_M - TREE_MIN_M) * 3.0,
                )
        else:
            kind, height = (
                "matorral",
                1.0 + (diam - MATORRAL_MIN_M) / (MATORRAL_MAX_M - MATORRAL_MIN_M),
            )
        crown_r = math.sqrt(area / math.pi) * mpp
        trees.append(
            (round(e, 1), round(n, 1), round(height, 1), round(crown_r, 1), kind)
        )
    trees.sort(key=lambda t: (t[1], t[0]))
    if len(trees) > TREE_CAP:
        trees = trees[:TREE_CAP]
    return trees


def write_debug_png(grid, home_h, trees, path):
    """Hillshade of the terrain with the crowns over the orthophoto: alignment check."""
    size = int(HALF_SPAN_M * 2) + 1  # 1201 px at 1 px per metre
    mid = size // 2
    # hillshade, light from the north-west at 45 degrees
    az, alt = math.radians(315.0), math.radians(45.0)
    lx = math.cos(alt) * math.sin(az)  # east component of the sun direction
    ly = math.cos(alt) * math.cos(az)  # north component
    lz = math.sin(alt)
    shade = Image.new("L", (GRID, GRID))
    shade_px = shade.load()
    for j in range(GRID):
        for i in range(GRID):
            dzde = (grid[j][min(i + 1, GRID - 1)] - grid[j][max(i - 1, 0)]) / (
                2 * CELL_M
            )
            dzdn = (grid[min(j + 1, GRID - 1)][i] - grid[max(j - 1, 0)][i]) / (
                2 * CELL_M
            )
            length = math.sqrt(dzde * dzde + dzdn * dzdn + 1.0)
            dot = max(0.0, (-dzde * lx - dzdn * ly + lz) / length)
            shade_px[i, GRID - 1 - j] = int(
                30 + 225 * dot
            )  # row 0 of the image is north
    canvas = shade.resize((size, size), Image.BILINEAR).convert("RGB")
    # the orthophoto at its true geographic place
    ortho = Image.open(ORTHO_PATH).convert("RGB")
    n_px = 256 * 2**ORTHO_ZOOM
    lon_w = ((ORTHO_COL * 256) / n_px) * 360.0 - 180.0
    lon_e = (((ORTHO_COL + 9) * 256) / n_px) * 360.0 - 180.0
    y_n = (ORTHO_ROW * 256) / n_px
    y_s = ((ORTHO_ROW + 9) * 256) / n_px
    lat_n = math.degrees(math.atan(math.sinh(math.pi * (1.0 - 2.0 * y_n))))
    lat_s = math.degrees(math.atan(math.sinh(math.pi * (1.0 - 2.0 * y_s))))
    lat0, lon0 = HOME
    e_w = (lon_w - lon0) * M_PER_DEG * math.cos(math.radians(lat0))
    e_e = (lon_e - lon0) * M_PER_DEG * math.cos(math.radians(lat0))
    n_n = (lat_n - lat0) * M_PER_DEG
    n_s = (lat_s - lat0) * M_PER_DEG
    placed = ortho.resize(
        (int(round(e_e - e_w)), int(round(n_n - n_s))), Image.BILINEAR
    )
    canvas.paste(placed, (int(round(mid + e_w)), int(round(mid - n_n))))
    draw = ImageDraw.Draw(canvas)
    colors = {"encina": (0, 220, 0), "pino": (255, 120, 0), "matorral": (255, 230, 0)}
    for e, n, _h, r, kind in trees:
        x, y = mid + e, mid - n
        rr = max(r, 1.0)
        draw.ellipse((x - rr, y - rr, x + rr, y + rr), outline=colors[kind], width=2)
    draw.ellipse(
        (
            mid - HOME_CLEARANCE_M,
            mid - HOME_CLEARANCE_M,
            mid + HOME_CLEARANCE_M,
            mid + HOME_CLEARANCE_M,
        ),
        outline=(255, 255, 255),
        width=2,
    )
    draw.line((mid - 8, mid, mid + 8, mid), fill=(255, 255, 255), width=2)
    draw.line((mid, mid - 8, mid, mid + 8), fill=(255, 255, 255), width=2)
    path.parent.mkdir(parents=True, exist_ok=True)
    canvas.save(path)


def main():
    cache = Path(sys.argv[1])
    cache.mkdir(parents=True, exist_ok=True)
    grid, home_h = build_terrain(cache)
    heights = []
    lo = hi = None
    for j in range(GRID):
        for i in range(GRID):
            dm = round((grid[j][i] - home_h) * 10.0)
            if not -32768 <= dm <= 32767:
                raise ValueError("terrain relief exceeds int16 decimetres")
            heights.append(dm)
            lo = dm if lo is None or dm < lo else lo
            hi = dm if hi is None or dm > hi else hi
    terrain = OUT_DIR / "demo-terrain.bin"
    terrain.write_bytes(
        struct.pack(
            "<4sIIIffff",
            b"CMTR",
            1,
            GRID,
            GRID,
            CELL_M,
            -HALF_SPAN_M,
            -HALF_SPAN_M,
            home_h,
        )
        + struct.pack(f"<{GRID * GRID}h", *heights)
    )
    trees = detect_trees()
    csv = OUT_DIR / "demo-trees.csv"
    lines = ["e_m,n_m,height_m,crown_r_m,kind"]
    lines += [f"{e},{n},{h},{r},{kind}" for e, n, h, r, kind in trees]
    csv.write_text("\n".join(lines) + "\n")
    write_debug_png(grid, home_h, trees, DEBUG_PNG)
    counts = {}
    for _e, _n, _h, _r, kind in trees:
        counts[kind] = counts.get(kind, 0) + 1
    print(
        f"terrain: {GRID}x{GRID} @ {CELL_M} m, {lo / 10:.1f}..{hi / 10:+.1f} m rel. HOME "
        f"(home_h = {home_h:.1f} m)"
    )
    print(
        f"trees: {counts.get('encina', 0)} encina, {counts.get('pino', 0)} pino, "
        f"{counts.get('matorral', 0)} matorral"
    )
    for path in (terrain, csv, DEBUG_PNG):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        print(f"    {path}: {path.stat().st_size} bytes  sha256 {digest}")


main()
