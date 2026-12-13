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
  crates/core/assets/demo-ortho-z19-clean.jpg   copy of demo-ortho-z19.jpg with
      the crowns and cast shadows under 3D trees (encina, pino and the 2 hero
      oaks) replaced by surrounding soil so the GPU L0 ring shows no painted
      crown or double shadow.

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
    python3 -I scripts/build-demo-world.py --clean-ortho
"""

import array
import csv
import hashlib
import io
import math
import random
import ssl
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections import deque
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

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
ORTHO_CLEAN_PATH = (
    Path(__file__).resolve().parent.parent
    / "crates/core/assets/demo-ortho-z19-clean.jpg"
)
OUT_DIR = Path(__file__).resolve().parent.parent / "crates/core/assets"
DEBUG_PNG = Path(__file__).resolve().parent.parent / "target/demo-world-debug.png"
# z19 mosaic origin, keep in step with LEVELS in crates/core/src/demo_ortho.rs.
ORTHO_ZOOM, ORTHO_COL, ORTHO_ROW = 19, 256_840, 197_289
# Keep in step with HEROES and SUN in crates/core/src/demo_world.rs.
HEROES = [
    (-10.0, 11.0, 8.2, 4.8, "encina"),
    (-35.5, 4.5, 7.4, 5.8, "encina"),
]
SUN = (0.220, -0.604, 0.766)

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


def ortho_geo():
    """Return (home_px_x, home_px_y, px_per_m) for the full-resolution z19 mosaic."""
    lat0, lon0 = HOME
    n_px = 256.0 * (1 << ORTHO_ZOOM)
    hx = (lon0 + 180.0) / 360.0 * n_px - 256.0 * ORTHO_COL
    hy = (1.0 - math.asinh(math.tan(math.radians(lat0))) / math.pi) / 2.0 * n_px - 256.0 * ORTHO_ROW
    k = n_px / (360.0 * M_PER_DEG * math.cos(math.radians(lat0)))
    return hx, hy, k


def clean_ortho(trees, out_path=ORTHO_CLEAN_PATH):
    """Remove crowns and cast shadows under 3D trees (encina/pino + HEROES) from z19.

    Fills each masked footprint using the mean colour of its unmasked surrounding soil
    annulus combined with deterministic ground texture patches and an 8 px soft edge
    blend, leaving the dirt track and matorral intact. Uses only stdlib + Pillow.
    """
    src = Image.open(ORTHO_PATH).convert("RGB")
    w, h = src.size
    if (w, h) != (2304, 2304):
        raise ValueError("demo-ortho-z19.jpg is not the 2304 px mosaic")
    hx, hy, k = ortho_geo()
    # Cast shadow direction on the ground per metre of height (opposite to SUN).
    sh_e = -SUN[0] / SUN[2]
    sh_n = -SUN[1] / SUN[2]

    # Collect all 3D trees that cast a shadow and replace the ortho crown:
    # HEROES plus detected encinas and pinos (dense matorral stays as photo albedo).
    targets = list(HEROES) + [t for t in trees if t[4] in ("encina", "pino")]

    # Build a full-image dark-pixel/vegetation map once to keep bright track pixels
    # crisp and prevent sampling dark shadows or neighbouring crowns as soil.
    src_bytes = src.tobytes()
    lum_map = bytearray(w * h)
    for p in range(w * h):
        r = src_bytes[3 * p]
        g = src_bytes[3 * p + 1]
        b = src_bytes[3 * p + 2]
        lum_map[p] = (r * 299 + g * 587 + b * 114) // 1000

    # Global binary mask of all cleaned tree footprints (crown + cast shadow).
    global_mask = Image.new("L", (w, h), 0)
    mdraw = ImageDraw.Draw(global_mask)
    tree_boxes = []
    for e, n, th, cr, _kind in targets:
        cx = hx + e * k
        cy = hy - n * k
        r_px = cr * 1.18 * k
        # Draw crown + shadow capsule along NNW up to 0.78 * height.
        steps = 6
        max_len = th * 0.78
        xs, ys, rs = [], [], []
        for s in range(steps + 1):
            frac = s / steps
            px = cx + sh_e * max_len * frac * k
            py = cy - sh_n * max_len * frac * k
            pr = r_px * (1.0 - 0.16 * frac)
            mdraw.ellipse((px - pr, py - pr, px + pr, py + pr), fill=255)
            xs.append(px)
            ys.append(py)
            rs.append(pr)
        pad = int(math.ceil(4.0 * k)) + 16
        x0 = max(0, int(math.floor(min(x - r for x, r in zip(xs, rs)))) - pad)
        y0 = max(0, int(math.floor(min(y - r for y, r in zip(ys, rs)))) - pad)
        x1 = min(w, int(math.ceil(max(x + r for x, r in zip(xs, rs)))) + pad)
        y1 = min(h, int(math.ceil(max(y + r for y, r in zip(ys, rs)))) + pad)
        if x1 > x0 and y1 > y0:
            tree_boxes.append((e, n, th, cr, x0, y0, x1, y1, xs, ys, rs))

    gmask_bytes = global_mask.tobytes()

    # Harvest deterministic clean soil texture patches (32x32 px) from unmasked dry
    # grass (luminance in 115..185, not road and not dark vegetation/shadow).
    patch_sz = 32
    patches = []  # list of (Image, (mean_r, mean_g, mean_b))
    for py in range(16, h - patch_sz - 16, 48):
        for px in range(16, w - patch_sz - 16, 48):
            ok = True
            sr = sg = sb = 0
            count = 0
            for dy in range(0, patch_sz, 4):
                row_off = (py + dy) * w + px
                for dx in range(0, patch_sz, 4):
                    idx = row_off + dx
                    if gmask_bytes[idx] != 0:
                        ok = False
                        break
                    lm = lum_map[idx]
                    if lm < 115 or lm > 182:
                        ok = False
                        break
                    sr += src_bytes[3 * idx]
                    sg += src_bytes[3 * idx + 1]
                    sb += src_bytes[3 * idx + 2]
                    count += 1
                if not ok:
                    break
            if ok and count > 0:
                crop = src.crop((px, py, px + patch_sz, py + patch_sz))
                patches.append((crop, (sr / count, sg / count, sb / count)))
    if not patches:
        raise RuntimeError("no clean soil patches found in demo-ortho-z19.jpg")

    out = src.copy()
    rng = random.Random(20261213)
    annulus_in = 1.0 * k
    annulus_out = 3.5 * k

    for idx_t, (e, n, th, cr, x0, y0, x1, y1, xs, ys, rs) in enumerate(tree_boxes):
        bw, bh = x1 - x0, y1 - y0
        # Build local mask refined to protect bright track pixels (>188 lum) outside
        # the inner core so the dirt track edge next to the hero oak stays sharp.
        local_mask = Image.new("L", (bw, bh), 0)
        ldraw = ImageDraw.Draw(local_mask)
        for px, py, pr in zip(xs, ys, rs):
            ldraw.ellipse(
                (px - x0 - pr, py - y0 - pr, px - x0 + pr, py - y0 + pr), fill=255
            )
        # Also sweep any dark shadow fringes slightly beyond the capsule (within +1.4 m)
        # while excluding bright dirt track pixels (lum > 186).
        halo_mask = Image.new("L", (bw, bh), 0)
        hdraw = ImageDraw.Draw(halo_mask)
        extra = 1.4 * k
        for px, py, pr in zip(xs, ys, rs):
            rr = pr + extra
            hdraw.ellipse(
                (px - x0 - rr, py - y0 - rr, px - x0 + rr, py - y0 + rr), fill=255
            )

        lm_bytes = bytearray(local_mask.tobytes())
        hm_bytes = halo_mask.tobytes()
        # Core circle around the trunk center (0.75 * crown_r) is always masked.
        core_x = xs[0] - x0
        core_y = ys[0] - y0
        core_r2 = (cr * 0.78 * k) ** 2

        ring_r = ring_g = ring_b = 0
        ring_n = 0
        for ly in range(bh):
            gy = y0 + ly
            g_row = gy * w + x0
            l_row = ly * bw
            for lx in range(bw):
                gidx = g_row + lx
                lidx = l_row + lx
                lum = lum_map[gidx]
                if lm_bytes[lidx]:
                    # Keep very bright dirt track on outer edge intact.
                    dx = lx - core_x
                    dy = ly - core_y
                    if lum > 188 and (dx * dx + dy * dy) > core_r2:
                        lm_bytes[lidx] = 0
                elif hm_bytes[lidx] and lum < 112:
                    # Catch irregular dark leaves / shadow tips right next to the tree.
                    lm_bytes[lidx] = 255

                # Sample clean soil in the annulus outside the global mask.
                if gmask_bytes[gidx] == 0 and lm_bytes[lidx] == 0 and 112 <= lum <= 184:
                    # Distance to crown/shadow centerline approximated by bounding ring.
                    d_min2 = (lx - core_x) ** 2 + (ly - core_y) ** 2
                    r0 = rs[0]
                    if (r0 + annulus_in) ** 2 <= d_min2 <= (r0 + annulus_out + th * 0.8 * k) ** 2:
                        ring_r += src_bytes[3 * gidx]
                        ring_g += src_bytes[3 * gidx + 1]
                        ring_b += src_bytes[3 * gidx + 2]
                        ring_n += 1

        if ring_n < 16:
            # Fallback: any unmasked soil pixel inside the bbox.
            for ly in range(bh):
                g_row = (y0 + ly) * w + x0
                l_row = ly * bw
                for lx in range(bw):
                    gidx = g_row + lx
                    if gmask_bytes[gidx] == 0 and lm_bytes[l_row + lx] == 0:
                        lum = lum_map[gidx]
                        if 105 <= lum <= 190:
                            ring_r += src_bytes[3 * gidx]
                            ring_g += src_bytes[3 * gidx + 1]
                            ring_b += src_bytes[3 * gidx + 2]
                            ring_n += 1

        if ring_n > 0:
            mean_rgb = (ring_r / ring_n, ring_g / ring_n, ring_b / ring_n)
        else:
            mean_rgb = (158.0, 148.0, 126.0)

        # Dilate slightly (3x3 max) so dark borders are fully covered, then blur for
        # an ~8 px soft feather blend into the surrounding terrain.
        refined = Image.frombytes("L", (bw, bh), bytes(lm_bytes))
        refined = refined.filter(ImageFilter.MaxFilter(5))
        feathered = refined.filter(ImageFilter.GaussianBlur(radius=3.5))

        # Tile deterministic soil patches colour-matched to the local annulus mean.
        fill_tile = Image.new("RGB", (bw, bh))
        for ty in range(0, bh, patch_sz):
            for tx in range(0, bw, patch_sz):
                p_img, p_mean = patches[rng.randrange(len(patches))]
                # Deterministic flip/rotate to avoid any tiling regularity.
                mode_op = rng.randrange(4)
                if mode_op == 1:
                    p_img = p_img.transpose(Image.FLIP_LEFT_RIGHT)
                elif mode_op == 2:
                    p_img = p_img.transpose(Image.FLIP_TOP_BOTTOM)
                elif mode_op == 3:
                    p_img = p_img.transpose(Image.ROTATE_180)
                # Shift patch RGB towards the local annulus mean (keep natural grain).
                dr = int(round(mean_rgb[0] - p_mean[0]))
                dg = int(round(mean_rgb[1] - p_mean[1]))
                db = int(round(mean_rgb[2] - p_mean[2]))
                if dr or dg or db:
                    r_b, g_b, b_b = p_img.split()
                    r_b = r_b.point(lambda v, d=dr: max(0, min(255, v + d)))
                    g_b = g_b.point(lambda v, d=dg: max(0, min(255, v + d)))
                    b_b = b_b.point(lambda v, d=db: max(0, min(255, v + d)))
                    p_img = Image.merge("RGB", (r_b, g_b, b_b))
                fill_tile.paste(p_img, (tx, ty))
        # Subtle blur across 32 px patch seams without killing grass grain.
        fill_tile = ImageChops.blend(
            fill_tile, fill_tile.filter(ImageFilter.GaussianBlur(radius=1.0)), 0.35
        )
        base_crop = out.crop((x0, y0, x1, y1))
        blended = Image.composite(fill_tile, base_crop, feathered)
        out.paste(blended, (x0, y0))

    out.save(out_path, format="JPEG", quality=85, subsampling=2, optimize=True)
    return out_path, len(tree_boxes)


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


def load_trees_csv(path):
    """Read existing demo-trees.csv into the same tuple list as detect_trees()."""
    trees = []
    with path.open() as f:
        for r in csv.DictReader(f):
            trees.append(
                (
                    float(r["e_m"]),
                    float(r["n_m"]),
                    float(r["height_m"]),
                    float(r["crown_r_m"]),
                    r["kind"],
                )
            )
    return trees


def main():
    if len(sys.argv) >= 2 and sys.argv[1] == "--clean-ortho":
        csv_path = OUT_DIR / "demo-trees.csv"
        trees = load_trees_csv(csv_path) if csv_path.exists() else detect_trees()
        clean_path, cleaned = clean_ortho(trees, ORTHO_CLEAN_PATH)
        digest = hashlib.sha256(clean_path.read_bytes()).hexdigest()
        print(
            f"cleaned {cleaned} trees -> {clean_path}: "
            f"{clean_path.stat().st_size} bytes  sha256 {digest}"
        )
        return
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
    csv_path = OUT_DIR / "demo-trees.csv"
    lines = ["e_m,n_m,height_m,crown_r_m,kind"]
    lines += [f"{e},{n},{h},{r},{kind}" for e, n, h, r, kind in trees]
    csv_path.write_text("\n".join(lines) + "\n")
    clean_path, cleaned = clean_ortho(trees, ORTHO_CLEAN_PATH)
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
        f"{counts.get('matorral', 0)} matorral ({cleaned} cleaned on z19)"
    )
    for path in (terrain, csv_path, clean_path, DEBUG_PNG):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        print(f"    {path}: {path.stat().st_size} bytes  sha256 {digest}")


main()
