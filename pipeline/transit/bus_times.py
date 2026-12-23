"""Running times between bus stops from what taipei-bus-pulse saw. Needs `pip install duckdb`.

    python3 pipeline/transit/bus_times.py ARCHIVE_DIR TRIP_RANGE.json

ARCHIVE_DIR is the unpacked `tbp-daily` artifact, TRIP_RANGE.json its published
`web-gamma/analysis/trip-range.json`. Only these documented exports are read.
Also needs data/cache/ from `fetch_samples.py --manifest bus.json` for the stop ids.
Writes data/city/bus/times.json.gz. Times are from leaving a stop to reaching the next;
standing at the stop is not in the exports (A22).
"""
import gzip
import hashlib
import json
import math
import statistics
import sys
from collections import Counter, defaultdict
from pathlib import Path

import bus_network

OUT = bus_network.OUT
CALIBRATION = ["2026-12-14", "2026-12-15", "2026-12-16", "2026-12-17", "2026-12-18"]
VALIDATION = ["2026-12-21", "2026-12-22"]  # never read by this file
WINDOWS = ["am", "noon", "pm"]
BINS = [0, 150, 250, 350, 500, 800, 1500, 3000, 6000, math.inf]
# Where a time comes from, best first.
OWN, SHARED, OTHER_WINDOW, DISTANCE = "o", "s", "w", "d"


def read_archive(archive: Path, days: list[str]) -> list[tuple]:
    """(route id, way, (place, place), window, trips, median seconds) for each day."""
    import duckdb

    place = {}
    for city, folder in bus_network.CITIES.items():
        for s in bus_network.read(folder, "GetStop")["BusInfo"]:
            place[city, s["Id"]] = str(s["stopLocationId"])
    out = []
    for day in days:
        found = duckdb.execute(
            "select city, route_id, go_back, from_stop_id, to_stop_id, period, n, travel_p50_s from read_parquet(?)",
            [str(archive / day / "segments.parquet")],
        ).fetchall()
        for city, route, way, a, b, window, n, seconds in found:
            if (city, a) in place and (city, b) in place:
                out.append((f"{city}-{route}", way, (place[city, a], place[city, b]), window, n, seconds))
    return out


def middle(values: list[tuple[int, int]]) -> int:
    """Median of (seconds, trips) weighted by trips."""
    half, seen = sum(n for _, n in values) / 2, 0
    for seconds, n in sorted(values):
        seen += n
        if seen >= half:
            return seconds
    raise ValueError("no values")


def metres(places: dict, a: str, b: str) -> float:
    (_, x1, y1), (_, x2, y2) = places[a], places[b]
    return math.hypot((x1 - x2) * 100_900, (y1 - y2) * 110_900)


class Times:
    def __init__(self, rows: list[tuple], places: dict):
        self.places = places
        own, shared = defaultdict(list), defaultdict(list)
        by_distance = {w: [([], []) for _ in BINS[1:]] for w in WINDOWS}
        for route, way, pair, window, n, seconds in rows:
            own[route, way, pair, window].append((seconds, n))
            shared[pair, window].append((seconds, n))
            if pair[0] in places and pair[1] in places:
                d = metres(places, *pair)
                k = next(i for i, top in enumerate(BINS[1:]) if d < top)
                by_distance[window][k][0].append(d)
                by_distance[window][k][1].append(seconds)
        self.own = {k: middle(v) for k, v in own.items()}
        self.shared = {k: middle(v) for k, v in shared.items()}
        self.curve = {
            w: [(statistics.median(d), statistics.median(s)) for d, s in bins if d] for w, bins in by_distance.items()
        }
        # Usual change from one window to another, over stop pairs seen in both.
        self.change = {}
        for a in WINDOWS:
            for b in WINDOWS:
                both = [t / self.own[(*k[:3], a)] for k, t in self.own.items() if k[3] == b and (*k[:3], a) in self.own]
                self.change[a, b] = statistics.median(both) if both else 1.0

    def by_distance(self, pair: tuple[str, str], window: str) -> int:
        d = metres(self.places, *pair)
        points = self.curve[window]
        if d <= points[0][0]:
            return round(points[0][1])
        for (d1, s1), (d2, s2) in zip(points, points[1:]):
            if d <= d2:
                return round(s1 + (s2 - s1) * (d - d1) / (d2 - d1))
        return round(points[-1][1] * d / points[-1][0])

    def leg(self, route: str, way: int, pair: tuple[str, str], window: str) -> tuple[int, str]:
        if t := self.own.get((route, way, pair, window)):
            return t, OWN
        if t := self.shared.get((pair, window)):
            return t, SHARED
        for other in ("noon", "am", "pm"):
            if t := self.own.get((route, way, pair, other)) or self.shared.get((pair, other)):
                return max(1, round(t * self.change[other, window])), OTHER_WINDOW
        return max(1, self.by_distance(pair, window)), DISTANCE


def build(net: dict, times: Times) -> tuple[dict, Counter]:
    """For each route and direction, one row per window: seconds per leg and their sources."""
    out, sources = {}, Counter()
    for r in net["routes"]:
        ways = []
        for way, stops in enumerate(r["stops"]):
            rows = {}
            for w in WINDOWS:
                legs = [times.leg(r["id"], way, pair, w) for pair in zip(stops, stops[1:])]
                rows[w] = [[t for t, _ in legs], "".join(s for _, s in legs)]
                sources.update((w, s) for _, s in legs)
            ways.append(rows)
        out[r["id"]] = ways
    return out, sources


def ride_factors(published: dict) -> dict:
    """A whole ride against the sum of the usual times of its legs: usual, and slowest tenth."""
    assert published["columns"]["ride_city"] == ["city", "period", "n", "p50", "slow"]
    if set(published["days"]) & set(VALIDATION):
        raise ValueError("the published ride factors include validation days")
    return {c: {w: [usual, slow] for cc, w, _, usual, slow in published["ride_city"] if cc == c and w in WINDOWS} for c in bus_network.CITIES}


def main(archive: Path, trip_range: Path) -> None:
    net = json.loads(gzip.decompress((OUT / "network.json.gz").read_bytes()))
    routes, sources = build(net, Times(read_archive(archive, CALIBRATION), net["places"]))
    published = trip_range.read_bytes()
    out = {
        "days": CALIBRATION,
        "ride_days": json.loads(published)["days"],
        "ride": ride_factors(json.loads(published)),
        "routes": routes,
    }
    text = json.dumps(out, ensure_ascii=False, separators=(",", ":"))
    (OUT / "times.json.gz").write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    legs = sum(sources.values()) // len(WINDOWS)
    report = {
        "inputs_sha256": {
            **{f"tbp-daily/{d}/segments.parquet": hashlib.sha256((archive / d / "segments.parquet").read_bytes()).hexdigest() for d in CALIBRATION},
            "trip-range.json": hashlib.sha256(published).hexdigest(),
        },
        "legs": legs,
        "share": {w: {name: round(sources[w, s] / legs, 3) for name, s in (("own", OWN), ("same_stops_other_route", SHARED), ("other_window", OTHER_WINDOW), ("distance", DISTANCE))} for w in WINDOWS},
    }
    (OUT / "times_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", "utf-8")
    print(json.dumps(report["share"]))


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
