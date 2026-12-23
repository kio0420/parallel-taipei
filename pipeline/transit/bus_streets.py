"""Everything besides the metro for `city-cli metro --streets`: buses of one weekday and walks.

    python3 pipeline/transit/bus_streets.py > STREETS.json

Options: --walk-speed M_PER_S --detour X --between-stops M --on-foot M --rest-s N.
None of these has data behind it, see A23 and A25 in docs/ASSUMPTIONS.md. Distances are straight lines.
"""
import argparse
import gzip
import json
import math
import sys
from collections import defaultdict
from pathlib import Path

CITY = Path(__file__).resolve().parents[2] / "data" / "city"
WINDOWS = {"am": (420, 570), "noon": (720, 780), "pm": (1020, 1170)}


def window(minute: float) -> str:
    """Seen times of day; every other hour uses noon (A21)."""
    return next((w for w, (a, b) in WINDOWS.items() if a <= minute < b), "noon")


def usable(name: str) -> bool:
    """Some places only mark the way of a bus, such as points on a motorway, and say so."""
    return "虛擬" not in name and "不停靠" not in name


def metres(a: tuple[float, float], b: tuple[float, float]) -> float:
    return math.hypot((a[0] - b[0]) * 100_900, (a[1] - b[1]) * 110_900)


def near(a: dict, b: dict, reach: float) -> list[tuple]:
    """Pairs (key of a, key of b, metres) at most `reach` apart."""
    cell = lambda p: (math.floor(p[0] * 100_900 / reach), math.floor(p[1] * 110_900 / reach))
    grid = defaultdict(list)
    for k, p in b.items():
        grid[cell(p)].append(k)
    out = []
    for k, p in a.items():
        x, y = cell(p)
        for q in (q for i in (-1, 0, 1) for j in (-1, 0, 1) for q in grid.get((x + i, y + j), ())):
            if (d := metres(p, b[q])) <= reach:
                out.append((k, q, d))
    return out


def buses(net: dict, times: dict, rest: int) -> tuple[list[dict], list[list[int]]]:
    """Routes, and buses as [route, start in seconds, number of the bus it was before or -1]."""
    number = {p: i for i, p in enumerate(net["places"])}
    routes, known, out = [], {}, []

    def route(r: dict, way: int, w: str) -> int:
        if (r["id"], way, w) not in known:
            run, _, stand, _ = times["routes"][r["id"]][way][w]
            usual = times["ride"][r["id"].split("-")[0]][w][0]
            known[r["id"], way, w] = len(routes)
            routes.append({
                "name": r["name"],
                "stops": [number[p] for p in r["stops"][way]],
                "run_s": [max(1, round(t * usual)) for t in run],
                # Standing at either end is mostly the driver's rest.
                "dwell_s": [0, *stand[1:-1], 0],
            })
        return known[r["id"], way, w]

    for r in net["routes"]:
        for kind, found in r["departures"].items():
            for minute in sorted(found["listed"] + found["from_headway"]):
                first = route(r, int(kind == "back"), window(minute))
                out.append([first, minute * 60, -1])
                if kind == "round":
                    back = minute * 60 + sum(routes[first]["run_s"]) + sum(routes[first]["dwell_s"]) + rest
                    out.append([route(r, 1, window(back / 60)), back, len(out) - 1])
    return routes, out


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("--walk-speed", type=float, default=1.2)
    p.add_argument("--detour", type=float, default=1.3)
    p.add_argument("--between-stops", type=float, default=200)
    p.add_argument("--on-foot", type=float, default=2500)
    p.add_argument("--rest-s", type=int, default=300)
    o = p.parse_args()
    read = lambda name: json.loads(gzip.decompress((CITY / "bus" / name).read_bytes()))
    net, times = read("network.json.gz"), read("times.json.gz")
    metro = json.loads((CITY / "metro" / "network.json").read_text("utf-8"))
    places = {i: (lon, lat) for i, (name, lon, lat) in enumerate(net["places"].values()) if usable(name)}
    stations = {name: (s["lon"], s["lat"]) for name, s in metro["stations"].items()}
    seconds = lambda d: max(1, round(d * o.detour / o.walk_speed))
    routes, runs = buses(net, times, o.rest_s)
    json.dump({
        "rest_s": o.rest_s,
        "places": [name for name, _, _ in net["places"].values()],
        "station_to_place": [[a, b, seconds(d)] for a, b, d in near(stations, places, o.on_foot)],
        "place_to_place": [[a, b, seconds(d)] for a, b, d in near(places, places, o.between_stops) if a < b],
        "station_to_station": [[a, b, seconds(d)] for a, b, d in near(stations, stations, o.on_foot) if a < b],
        "routes": routes,
        "buses": runs,
    }, sys.stdout, ensure_ascii=False, separators=(",", ":"))


if __name__ == "__main__":
    main()
