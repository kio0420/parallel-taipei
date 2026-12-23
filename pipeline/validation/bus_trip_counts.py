"""Imported departures against buses seen by taipei-bus-pulse. Needs `pip install duckdb`.

    python3 pipeline/validation/bus_trip_counts.py ARCHIVE_DIR 2026-12-21 2026-12-22

ARCHIVE_DIR is the unpacked `tbp-daily` artifact of that project, its documented export.
A trip seen is the median over a route's stop pairs of the buses timed on them. The
tracker misses some buses, so the share seen is below 1 even for a perfect timetable. If a
departure were one way instead of out and back, routes with two directions would show half
the share of routes with one-way departures.
"""
import gzip
import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

import duckdb

PACKAGE = Path(__file__).resolve().parents[2] / "data" / "city" / "bus" / "network.json.gz"
WINDOWS = {"am": (420, 570), "noon": (720, 780), "pm": (1020, 1170)}
FEWEST = 5  # departures in the window


def seen(archive: Path, days: list[str]) -> dict[tuple, float]:
    pairs = defaultdict(lambda: defaultdict(float))
    for day in days:
        rows = duckdb.execute(
            "select city, route_id, go_back, period, from_seq_no, max(n) from read_parquet(?) group by all",
            [str(archive / day / "segments.parquet")],
        ).fetchall()
        for city, route, way, period, stop, n in rows:
            pairs[f"{city}-{route}", way, period][stop] += n / len(days)
    return {k: statistics.median(v.values()) for k, v in pairs.items()}


def main(archive: Path, days: list[str]) -> None:
    trips = seen(archive, days)
    shares, unseen, compared = defaultdict(list), 0, 0
    for r in json.loads(gzip.decompress(PACKAGE.read_bytes()))["routes"]:
        for period, (a, b) in WINDOWS.items():
            for way in range(len(r["stops"])):
                listed = filled = 0
                kinds = [k for k in r["departures"] if k in ("round", ("go", "back")[way])]
                for k in kinds:
                    listed += sum(a <= t < b for t in r["departures"][k]["listed"])
                    filled += sum(a <= t < b for t in r["departures"][k]["from_headway"])
                if listed + filled < FEWEST:
                    continue
                compared += 1
                n = trips.get((r["id"], way, period), 0)
                unseen += n == 0
                source = "headway" if filled > listed else "timetable"
                shape = "round" if "round" in kinds else "one way"
                shares[r["id"].split("-")[0], source, shape].append(n / (listed + filled))
    print(f"days {days}; {compared} route-direction-windows with {FEWEST}+ departures, {unseen} without any bus seen")
    print("city  source     departures   n     p25   median  p75")
    for key, v in sorted(shares.items()):
        q = statistics.quantiles(v, n=4) if len(v) > 1 else v * 3
        print("{:<5} {:<10} {:<9}".format(*key), f"{len(v):>4}   " + "   ".join(f"{x:.2f}" for x in q))


if __name__ == "__main__":
    main(Path(sys.argv[1]), sys.argv[2:])
