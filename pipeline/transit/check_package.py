"""Consistency of the committed metro and bus packages. Run after rebuilding it; CI runs it too.

    python3 pipeline/transit/check_package.py
"""
import csv
import gzip
import json
import sys
from collections import defaultdict
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[2] / "data" / "city" / "metro"
BUS = PACKAGE.parent / "bus" / "network.json.gz"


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


def main() -> int:
    net = json.loads((PACKAGE / "network.json").read_text("utf-8"))
    problems = network_problems(net)
    for name, filled in (("od_calibration", True), ("od_validation", False)):
        with gzip.open(PACKAGE / f"{name}.csv.gz", "rt", encoding="utf-8") as f:
            problems += [f"{name}: {p}" for p in demand_problems(list(csv.DictReader(f)), set(net["stations"]), filled)]
    report = json.loads((PACKAGE / "fill_report.json").read_text("utf-8"))
    if set(report["calibration_days"]) & set(report["validation_days"]):
        problems.append("a day is used for both calibration and validation")
    problems += [f"bus: {p}" for p in bus_problems(json.loads(gzip.decompress(BUS.read_bytes())))]
    print("\n".join(problems) or "metro and bus packages are consistent")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
