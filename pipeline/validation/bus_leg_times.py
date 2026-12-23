"""Running and standing times fitted on the calibration days against two later days. Needs duckdb.

    python3 pipeline/validation/bus_leg_times.py ARCHIVE_DIR
"""
import gzip
import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "transit"))
import bus_times as bt


def line(name: str, pairs: list[tuple[float, float]]) -> str:
    errors = sorted(abs(p - t) / t for p, t in pairs)
    bias = statistics.median(p / t for p, t in pairs) - 1
    return f"{name:<34}{len(errors):>8}{statistics.median(errors):>9.1%}{errors[int(0.9 * len(errors))]:>9.1%}{bias:>+9.1%}"


def main(archive: Path) -> None:
    net = json.loads(gzip.decompress((bt.OUT / "network.json.gz").read_bytes()))
    seen, stood = bt.read_archive(archive, bt.CALIBRATION)
    later, later_stood = bt.read_archive(archive, bt.VALIDATION)
    times = bt.Times(seen, net["places"])
    others = defaultdict(list)
    for route, way, pair, window, n, seconds in seen:
        others[pair, window].append((route, way, seconds, n))
    known = {(r["id"], way, pair) for r in net["routes"] for way, s in enumerate(r["stops"]) for pair in zip(s, s[1:])}
    groups, rides = defaultdict(list), defaultdict(lambda: [0, 0])
    outside = 0
    for route, way, pair, window, n, seconds in later:
        if (route, way, pair) not in known:
            outside += 1
            continue
        t, source = times.leg(route, way, pair, window)
        groups["all legs, as shipped"].append((t, seconds))
        if n >= 5:
            groups["all legs, seen 5+ times that day"].append((t, seconds))
        groups[f"  {route.split('-')[0]} {window}"].append((t, seconds))
        ride = rides[route, way, window]
        ride[0] += t
        ride[1] += seconds
        # Each fallback on legs whose answer is known: as if this route had never been seen.
        rest = [(s, k) for r, w, s, k in others[pair, window] if (r, w) != (route, way)]
        if rest:
            groups["fallback: other routes only"].append((bt.middle(rest), seconds))
        groups["fallback: distance only"].append((times.by_distance(pair, window), seconds))
    print(f"fitted on {bt.CALIBRATION}\nchecked on {bt.VALIDATION}; {outside} rows on legs not in the package")
    print(f"{'':<34}{'n':>8}{'median':>9}{'p90':>9}{'bias':>9}")
    for name in sorted(groups, key=lambda s: (s.startswith("fallback"), s.startswith("  "), s)):
        print(line(name, groups[name]))
    print(line("sum of a route's seen legs", [tuple(v) for v in rides.values()]))
    # Standing, away from the ends of the route, where it is mostly layover.
    stays = bt.Stays(stood)
    between = {(r["id"], way, p) for r in net["routes"] for way, s in enumerate(r["stops"]) for p in s[1:-1]}
    stands, sums = [], defaultdict(lambda: [0, 0, 0])
    for route, way, place, window, n, seconds in later_stood:
        if (route, way, place) in between and seconds > 0:
            t, _ = stays.stay(route, way, place, window)
            stands.append((t, seconds))
            for k, x in enumerate((t, seconds, 1)):
                sums[route, way, window][k] += x
    print(line("standing at a stop", stands))
    print(line("  a route's stops added up", [(a, b) for a, b, _ in sums.values()]))
    print(line("  the same with 20 s a stop", [(20 * k, b) for _, b, k in sums.values()]))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
