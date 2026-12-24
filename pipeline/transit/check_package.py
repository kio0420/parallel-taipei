"""Consistency of the committed metro, bus, road, population and mode packages. Run after rebuilding it; CI runs it too.

    python3 pipeline/transit/check_package.py
"""
import csv
import gzip
import hashlib
import json
import sys
from collections import defaultdict
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[2] / "data" / "city" / "metro"
BUS = PACKAGE.parent / "bus" / "network.json.gz"
BUS_TIMES = BUS.parent / "times.json.gz"
ROADS = PACKAGE.parent / "roads" / "network.json.gz"
POPULATION = PACKAGE.parent / "population" / "zones.json.gz"
MODES = PACKAGE.parent / "modes" / "modes.json.gz"


def network_problems(net: dict) -> list[str]:
    out = []
    ways = defaultdict(set)
    for p in net["services"]:
        n = len(p["stops"])
        if len(p["run_s"]) != n - 1 or len(p["dwell_s"]) != n or min(p["run_s"]) <= 0:
            out.append(f"{p['id']}: times do not fit its stops")
        if p.get("capacity", 1) <= 0:
            out.append(f"{p['id']}: no capacity")
        for a, b in zip(p["stops"], p["stops"][1:]):
            ways[a].add(b)
            ways[b].add(a)
        for s in p["weekday"]:
            if not (0 < s["low_min"] <= s["high_min"] and s["from_min"] < s["to_min"]):
                out.append(f"{p['id']}: bad headway {s}")
        out += [f"{p['id']}: unknown station {s}" for s in p["stops"] if s not in net["stations"]]
    for t in net["transfers"]:
        ways[t["from"]].add(t["to"])
        ways[t["to"]].add(t["from"])
    seen, todo = set(), [next(iter(net["stations"]))]
    while todo:
        s = todo.pop()
        if s not in seen:
            seen.add(s)
            todo += ways[s]
    out += [f"cannot reach {s}" for s in sorted(set(net["stations"]) - seen)]
    return out


def demand_problems(rows: list[dict[str, str]], stations: set[str], filled: bool) -> list[str]:
    out = []
    keys = [(r["exit_hour"], r["origin"], r["destination"]) for r in rows]
    if len(set(keys)) != len(keys):
        out.append("a pair is listed twice in one hour")
    out += [f"unknown station {s}" for s in sorted({s for _, a, b in keys for s in (a, b)} - stations)]
    if any(not 5 <= int(h) <= 25 for h, _, _ in keys) or any(float(r["riders"]) < 0 for r in rows):
        out.append("hour or riders out of range")
    if not filled and any(r["estimated"] != "0" for r in rows):
        out.append("the validation file holds estimates")
    return out


def bus_problems(net: dict) -> list[str]:
    out = []
    ids = [r["id"] for r in net["routes"]]
    if len(set(ids)) != len(ids):
        out.append("a route is listed twice")
    for name, lon, lat in net["places"].values():
        if not (name and 120.9 < lon < 122.1 and 24.6 < lat < 25.4):
            out.append(f"{name}: outside greater Taipei")
    for r in net["routes"]:
        if not 1 <= len(r["stops"]) <= 2 or min(map(len, r["stops"])) < 2:
            out.append(f"{r['id']}: no usable stop list")
        out += [f"{r['id']}: unknown place {p}" for way in r["stops"] for p in way if p not in net["places"]]
        if not r["departures"] or not set(r["departures"]) <= {"round", "go", "back"}:
            out.append(f"{r['id']}: bad departures")
        if len(r["stops"]) == 1 and set(r["departures"]) != {"go"}:
            out.append(f"{r['id']}: comes back on a direction it does not have")
        for d in r["departures"].values():
            times = d["listed"] + d["from_headway"]
            if not times or not all(240 <= t < 240 + 1440 for t in times):
                out.append(f"{r['id']}: departure outside the service day")
    return out


def bus_time_problems(net: dict, times: dict) -> list[str]:
    out = []
    if set(times["routes"]) != {r["id"] for r in net["routes"]}:
        out.append("running times and network list different routes")
    for r in net["routes"]:
        ways = times["routes"].get(r["id"], [])
        for stops, rows in zip(r["stops"], ways):
            for window in ("am", "noon", "pm"):
                seconds, sources, stands, stand_sources = rows[window]
                if not len(stands) == len(stand_sources) == len(stops) or min(stands) < 0 or not set(stand_sources) <= set("oswc"):
                    out.append(f"{r['id']} {window}: standing times do not fit its stops")
                if not len(seconds) == len(sources) == len(stops) - 1:
                    out.append(f"{r['id']} {window}: times do not fit its stops")
                if min(seconds, default=1) <= 0 or not set(sources) <= set("oswd"):
                    out.append(f"{r['id']} {window}: bad time or source")
        if len(ways) != len(r["stops"]):
            out.append(f"{r['id']}: a direction has no times")
    return out


def road_problems(net: dict) -> list[str]:
    out = []
    n = len(net["points"])
    ways = {(name, bit): defaultdict(list) for name in ("cars", "motorcycles") for bit in (False, True)}
    used: dict[str, set] = {"cars": set(), "motorcycles": set()}
    for i, (a, b, length, kind, name, _, *sides, shape) in enumerate(net["roads"]):
        if not (0 <= a < n and 0 <= b < n and length > 0 and 0 <= kind < len(net["classes"]) and -1 <= name < len(net["names"]) and len(shape) % 2 == 0):
            out.append(f"road {i}: does not fit the lists")
            continue
        if not any(sides):
            out.append(f"road {i}: open in no direction")
        for (s, t), side in zip(((a, b), (b, a)), sides):
            if not side:
                continue
            if not (1 <= side[0] <= 10 and 5 <= side[1] <= 110 and 1 <= side[2] <= 3):
                out.append(f"road {i}: bad lanes, speed or mode")
            for mode, bit in (("cars", 1), ("motorcycles", 2)):
                if side[2] & bit:
                    ways[mode, False][s].append(t)
                    ways[mode, True][t].append(s)
                    used[mode] |= {s, t}
    for mode, points in used.items():
        reached = []
        for back in (False, True):
            seen = set(list(points)[:1])
            todo = list(seen)
            while todo:
                for q in ways[mode, back].get(todo.pop(), ()):
                    if q not in seen:
                        seen.add(q)
                        todo.append(q)
            reached.append(seen)
        if cut := points - (reached[0] & reached[1]):
            out.append(f"{mode} cannot get everywhere: {min(len(cut), len(points) - len(cut))} of {len(points)} points are cut off")
    return out


def population_problems(town: dict, points: int, roads_sha256: str) -> list[str]:
    out = []
    if town["roads_sha256"] != roads_sha256:
        out.append("made with another road network: run pipeline/population/population.py again")
    zones, everywhere = town["zones"], len(town["zones"]) + len(town["outside"])
    if len(town["distance_m"]) != everywhere or any(len(r) != everywhere for r in town["distance_m"]):
        out.append("distances do not fit the zones")
    for i, z in enumerate(zones):
        bad = lambda what: out.append(f"{z['name']}: {what}")
        if any(s + w > p for p, s, w in zip(z["people"], z["students"], z["workers"])):
            bad("more students and workers than people")
        if abs(sum(z["people"]) - town["night"][i]) > 2:
            bad("people differ from the night-time total")
        if len(z["work_to"]) != everywhere or any(len(t) != len(zones) for t in z["school_to"]):
            bad("destinations do not fit the zones")
        used = [p for v in z["villages"] for p in v[1]] + [p for k in ("work", "shop", "leisure", "errand") for p, _ in z[k]] + [p for s in z["schools"] for p, _ in s]
        if any(not 0 <= p < points for p in used):
            bad("no such road point")
        if any(sum(o["school_to"][level][i] for o in zones if len(o["school_to"][level]) > i) and not z["schools"][level] for level in range(4)):
            bad("pupils but no school")
        if any(not v[1] for v in z["villages"]) or not all(z[k] for k in ("work", "shop", "leisure", "errand")):
            bad("nowhere to live or to go")
    return out



def mode_problems(m: dict, zones: list[str], roads_sha256: str) -> list[str]:
    out = []
    if m["roads_sha256"] != roads_sha256:
        out.append("made with another road network: run pipeline/modes/mode_data.py again")
    if m["zones"] != zones or not len(m["cars"]) == len(m["motorcycles"]) == len(zones):
        out.append("zones differ from the population package")
    if any(not 0 <= bikes <= docks for *_, docks, bikes, _ in m["bikes"]):
        out.append("a bike station with more bikes than docks")
    stops, metro, periods = len(m["transit"]["stops"]), len(m["transit"]["metro_stations"]), len(m["periods"])
    if any(a[1] != b[0] for a, b in zip(m["periods"], m["periods"][1:])):
        out.append("a gap between the times of day")
    for i, p in enumerate(m["transit"]["patterns"]):
        if any(not 0 <= s < (metro if p["line"] else stops) for s in p["stops"]):
            out.append(f"line {i}: no such stop")
        if len(p["headway"]) != periods or len(p["seconds"]) != periods or any(len(s) + 1 != len(p["stops"]) for s in p["seconds"]):
            out.append(f"line {i}: times do not fit the stops")
        if any(t <= 0 for s in p["seconds"] for t in s):
            out.append(f"line {i}: takes no time")
    return out


def main() -> int:
    net = json.loads((PACKAGE / "network.json").read_text("utf-8"))
    problems = network_problems(net)
    for name, filled in (("od_calibration", True), ("od_validation", False)):
        with gzip.open(PACKAGE / f"{name}.csv.gz", "rt", encoding="utf-8") as f:
            problems += [f"{name}: {p}" for p in demand_problems(list(csv.DictReader(f)), set(net["stations"]), filled)]
    report = json.loads((PACKAGE / "fill_report.json").read_text("utf-8"))
    if set(report["calibration_days"]) & set(report["validation_days"]):
        problems.append("a day is used for both calibration and validation")
    bus, times = (json.loads(gzip.decompress(f.read_bytes())) for f in (BUS, BUS_TIMES))
    problems += [f"bus: {p}" for p in bus_problems(bus) + bus_time_problems(bus, times)]
    roads = json.loads(gzip.decompress(ROADS.read_bytes()))
    problems += [f"roads: {p}" for p in road_problems(roads)]
    town = json.loads(gzip.decompress(POPULATION.read_bytes()))
    problems += [f"population: {p}" for p in population_problems(town, len(roads["points"]), hashlib.sha256(ROADS.read_bytes()).hexdigest())]
    modes = json.loads(gzip.decompress(MODES.read_bytes()))
    problems += [f"modes: {p}" for p in mode_problems(modes, [z["name"] for z in town["zones"]], hashlib.sha256(ROADS.read_bytes()).hexdigest())]
    print("\n".join(problems) or "metro, bus, road, population and mode packages are consistent")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
