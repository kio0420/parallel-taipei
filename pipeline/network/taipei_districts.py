"""Outlines of Taipei's 12 districts for the background map. Standard library only.

    python3 pipeline/network/taipei_districts.py    # data/cache/taipei_districts.zip -> data/city/basemap/

New Taipei is missing: its boundary file could not be downloaded (docs/DATA_INVENTORY.md).
"""
import json
import math
import struct
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Points snap to this grid, so neighbours still share a border after thinning. About 20 m.
GRID = 0.0002


def to_degrees(x: float, y: float) -> tuple[float, float]:
    """TWD97 TM2 (central meridian 121 E) to longitude and latitude; good to well under a metre."""
    a, f, k0 = 6378137.0, 1 / 298.257222101, 0.9999
    e2 = f * (2 - f)
    ep2 = e2 / (1 - e2)
    m = y / k0
    mu = m / (a * (1 - e2 / 4 - 3 * e2**2 / 64 - 5 * e2**3 / 256))
    e1 = (1 - math.sqrt(1 - e2)) / (1 + math.sqrt(1 - e2))
    p = mu + (3 * e1 / 2 - 27 * e1**3 / 32) * math.sin(2 * mu) + (21 * e1**2 / 16) * math.sin(4 * mu) + 151 * e1**3 / 96 * math.sin(6 * mu)
    c, t = ep2 * math.cos(p) ** 2, math.tan(p) ** 2
    n = a / math.sqrt(1 - e2 * math.sin(p) ** 2)
    r = a * (1 - e2) / (1 - e2 * math.sin(p) ** 2) ** 1.5
    d = (x - 250000) / (n * k0)
    lat = p - n * math.tan(p) / r * (d**2 / 2 - (5 + 3 * t + 10 * c - 4 * c**2 - 9 * ep2) * d**4 / 24)
    lon = (d - (1 + 2 * t + c) * d**3 / 6) / math.cos(p)
    return 121 + math.degrees(lon), math.degrees(lat)


def polygons(shp: bytes) -> list[list[list[tuple[float, float]]]]:
    """Rings of every polygon record in a shapefile."""
    out, at = [], 100
    while at < len(shp):
        size = struct.unpack(">i", shp[at + 4 : at + 8])[0] * 2
        body = shp[at + 8 : at + 8 + size]
        at += 8 + size
        kind, parts, points = struct.unpack("<i", body[:4])[0], *struct.unpack("<2i", body[36:44])
        if kind != 5:
            raise ValueError(f"shape type {kind}, expected polygons")
        starts = [*struct.unpack(f"<{parts}i", body[44 : 44 + 4 * parts]), points]
        flat = struct.unpack(f"<{2 * points}d", body[44 + 4 * parts : 44 + 4 * parts + 16 * points])
        xy = list(zip(flat[::2], flat[1::2]))
        out.append([xy[a:b] for a, b in zip(starts, starts[1:])])
    return out


def thin(ring: list[tuple[float, float]]) -> list[tuple[float, float]]:
    out = []
    for x, y in ring:
        p = (round(round(x / GRID) * GRID, 4), round(round(y / GRID) * GRID, 4))
        if not out or out[-1] != p:
            out.append(p)
    return out


if __name__ == "__main__":
    with zipfile.ZipFile(ROOT / "data/cache/taipei_districts.zip") as z:
        shp = z.read(next(n for n in z.namelist() if n.endswith(".shp")))
    rings = [thin([to_degrees(*p) for p in ring]) for shape in polygons(shp) for ring in shape]
    rings = [r for r in rings if len(r) > 3]
    out = ROOT / "data/city/basemap/taipei_districts.json"
    out.write_text(json.dumps({"rings": rings}, separators=(",", ":")) + "\n", "utf-8")
    print(len(rings), "rings,", sum(map(len, rings)), "points")
