"""Running times between bus stops, and time standing at them, from what taipei-bus-pulse saw. Needs `pip install duckdb`.

    python3 pipeline/transit/bus_times.py ARCHIVE_DIR TRIP_RANGE.json

ARCHIVE_DIR is the unpacked `tbp-daily` artifact, TRIP_RANGE.json its published
`web-gamma/analysis/trip-range.json`. Only these documented exports are read.
Also needs data/cache/ from `fetch_samples.py --manifest bus.json` for the stop ids.
Writes data/city/bus/times.json.gz. Running is from leaving a stop to reaching the next,
standing from reaching a stop to leaving it.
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
OWN, SHARED, OTHER_WINDOW, DISTANCE, CITY = "o", "s", "w", "d", "c"


def read_archive(archive: Path, days: list[str]) -> tuple[list[tuple], list[tuple]]:
    """Per day: (route id, way, (place, place), window, trips, median seconds) of running
    and (route id, way, place, window, stays, mean seconds) of standing."""
    import duckdb

    place = {}
    for city, folder in bus_network.CITIES.items():
        for s in bus_network.read(folder, "GetStop")["BusInfo"]:
            place[city, s["Id"]] = str(s["stopLocationId"])

    def rows(day: str, table: str, columns: str) -> list[tuple]:
        return duckdb.execute(f"select {columns} from read_parquet(?)", [str(archive / day / f"{table}.parquet")]).fetchall()

    running, standing = [], []
    for day in days:
        for city, route, way, a, b, window, n, seconds in rows(day, "segments", "city, route_id, go_back, from_stop_id, to_stop_id, period, n, travel_p50_s"):
            if (city, a) in place and (city, b) in place:
                running.append((f"{city}-{route}", way, (place[city, a], place[city, b]), window, n, seconds))
        for city, route, way, a, window, n, seconds in rows(day, "dwell", "city, route_id, go_back, stop_id, period, n, dwell_mean_s"):
            if (city, a) in place:
                standing.append((f"{city}-{route}", way, place[city, a], window, n, seconds))
    return running, standing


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


class Stays:
    """Mean time standing at a stop. Means, because a rider meets the sum of many of them."""

    def __init__(self, rows: list[tuple]):
        self.total: dict[tuple, list[float]] = defaultdict(lambda: [0, 0])
        for route, way, place, window, n, seconds in rows:
            city = route.split("-")[0]
            for key in ((route, way, place, window), (place, window), (city, window)):
                self.total[key][0] += n * seconds
                self.total[key][1] += n

    def mean(self, *key) -> float | None:
        seconds, n = self.total.get(key, (0, 0))
        return seconds / n if n else None

    def stay(self, route: str, way: int, place: str, window: str) -> tuple[int, str]:
        for windows, own, shared in (([window], OWN, SHARED), (("noon", "am", "pm"), OTHER_WINDOW, OTHER_WINDOW)):
            for w in windows:
                if (t := self.mean(route, way, place, w)) is not None:
                    return round(t), own
                if (t := self.mean(place, w)) is not None:
                    return round(t), shared
        return round(self.mean(route.split("-")[0], window) or 0), CITY


def build(net: dict, times: Times, stays: Stays) -> tuple[dict, Counter]:
    """For each route and direction, one row per window: seconds running each leg and their
    sources, then seconds standing at each stop and theirs."""
    out, sources = {}, Counter()
    for r in net["routes"]:
        ways = []
        for way, stops in enumerate(r["stops"]):
            rows = {}
            for w in WINDOWS:
                legs = [times.leg(r["id"], way, pair, w) for pair in zip(stops, stops[1:])]
                stands = [stays.stay(r["id"], way, place, w) for place in stops]
                rows[w] = [part for found in (legs, stands) for part in ([t for t, _ in found], "".join(s for _, s in found))]
                sources.update((w, "run", s) for _, s in legs)
                sources.update((w, "stand", s) for _, s in stands)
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
    running, standing = read_archive(archive, CALIBRATION)
    routes, sources = build(net, Times(running, net["places"]), Stays(standing))
    published = trip_range.read_bytes()
    out = {
        "days": CALIBRATION,
        "ride_days": json.loads(published)["days"],
        "ride": ride_factors(json.loads(published)),
        "routes": routes,
    }
    text = json.dumps(out, ensure_ascii=False, separators=(",", ":"))
    (OUT / "times.json.gz").write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    names = {OWN: "own", SHARED: "other_routes", OTHER_WINDOW: "other_window", DISTANCE: "distance", CITY: "city_mean"}
    share: dict = {"run": {}, "stand": {}}
    for part, by_window in share.items():
        for w in WINDOWS:
            found = {names[s]: n for (ww, pp, s), n in sorted(sources.items()) if (ww, pp) == (w, part)}
            by_window[w] = {name: round(n / sum(found.values()), 3) for name, n in found.items()}
    report = {
        "inputs_sha256": {
            **{f"tbp-daily/{d}/{t}.parquet": hashlib.sha256((archive / d / f"{t}.parquet").read_bytes()).hexdigest() for d in CALIBRATION for t in ("segments", "dwell")},
            "trip-range.json": hashlib.sha256(published).hexdigest(),
        },
        "share": share,
    }
    (OUT / "times_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", "utf-8")
    print(json.dumps(report["share"]))


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
