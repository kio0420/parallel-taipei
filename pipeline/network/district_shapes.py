"""Outlines of the 41 districts of Taipei and New Taipei for comparing two cities on a map.

    pip install duckdb
    python3 pipeline/network/district_shapes.py    # data/cache/osm_boundaries.parquet -> data/city/basemap/districts.json

© OpenStreetMap contributors, ODbL 1.0.
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "pipeline" / "population"))

CITIES = ("臺北市", "新北市")
# Points snap to this grid, so neighbours still share a border after thinning. About 120 m.
GRID = 0.0012


def thin(ring: list) -> list:
    out = []
    for x, y in ring:
        p = [round(round(x / GRID) * GRID, 4), round(round(y / GRID) * GRID, 4)]
        if not out or out[-1] != p:
            out.append(p)
    return out


def size(ring: list) -> float:
    """Square degrees; the sign tells which way round."""
    return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:] + ring[:1])) / 2


def middle(ring: list) -> tuple[float, float]:
    """Centre of gravity."""
    pairs = [(a, b, a[0] * b[1] - b[0] * a[1]) for a, b in zip(ring, ring[1:] + ring[:1])]
    whole = sum(c for *_, c in pairs) * 3
    return sum((a[0] + b[0]) * c for a, b, c in pairs) / whole, sum((a[1] + b[1]) * c for a, b, c in pairs) / whole


def main() -> None:
    import duckdb
    from population import CACHE, CITY, Area

    read = lambda level: [Area(n, bytes(g)) for n, g in duckdb.connect().execute(
        "select name[1], geometry from read_parquet(?) where admin_level = ? order by id", [str(CACHE / "osm_boundaries.parquet"), level]).fetchall() if n]
    counties = [c for c in read("4") if c.name in CITIES]
    found = {}
    for d in read("7"):
        x, y = middle(max(d.rings, key=lambda r: abs(size(r)))) if d.rings else (0, 0)
        # Taipei lies inside New Taipei, so it comes first.
        city = next((c.name for name in CITIES for c in counties if c.name == name and c.has(x, y)), None)
        if city:
            # Rocks in the sea do not matter here.
            rings = [r for r in map(thin, d.rings) if len(r) > 3 and abs(size(r)) > 1e-5]
            found[city + d.name] = {"at": [round(x, 4), round(y, 4)], "rings": rings}
    out = CITY / "basemap" / "districts.json"
    out.write_text(json.dumps({"attribution": "© OpenStreetMap contributors, ODbL 1.0", "districts": found}, ensure_ascii=False, separators=(",", ":")) + "\n", "utf-8")
    print(len(found), "districts,", sum(len(r) for d in found.values() for r in d["rings"]), "points,", out.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
