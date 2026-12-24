"""Download OpenStreetMap layers around Taipei. Needs `pip install duckdb`.

    python3 pipeline/roads/fetch_osm.py

Reads only the needed parts of Layercake, a public extract by OpenStreetMap US, and writes
data/cache/osm_{highways,boundaries,pois}.parquet: roads and signals, districts and villages, and
places such as shops and offices. Data (c) OpenStreetMap contributors, ODbL 1.0.
The source is rebuilt every week or so, so a later download will differ from the manifests.
"""
import hashlib
from pathlib import Path

CACHE = Path(__file__).resolve().parents[2] / "data" / "cache"
URL = "https://data.openstreetmap.us/layercake/{}.parquet"
# Taipei and New Taipei with a margin: Keelung and part of Taoyuan are inside too.
WEST, SOUTH, EAST, NORTH = 121.25, 24.66, 122.02, 25.31
LAYERS = {
    "highways": "(type = 'way' or (type = 'node' and highway = 'traffic_signals'))",
    "boundaries": "admin_level in ('4', '7', '9')",
    "pois": "true",
}


def main() -> None:
    import duckdb

    CACHE.mkdir(parents=True, exist_ok=True)
    db = duckdb.connect()
    db.execute("install httpfs")
    db.execute("load httpfs")
    for layer, wanted in LAYERS.items():
        file = CACHE / f"osm_{layer}.parquet"
        db.execute(f"""copy (
            select * from read_parquet('{URL.format(layer)}')
            where {wanted}
              and bbox.xmax > {WEST} and bbox.xmin < {EAST} and bbox.ymax > {SOUTH} and bbox.ymin < {NORTH}
            order by type, id) to '{file}' (format parquet, compression zstd)""")
        newest = db.execute("select max(timestamp) from read_parquet(?)", [str(file)]).fetchone()[0]
        print(f"{file.name}: {file.stat().st_size} bytes, sha256 {hashlib.sha256(file.read_bytes()).hexdigest()}, newest edit {newest}")


if __name__ == "__main__":
    main()
