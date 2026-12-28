"""The answer to the opening question of the page: the Bannan line is closed tomorrow morning, how long does it take
to get to work? From the train-by-train runs of the closure (T10), put together by district and time of entering.
Standard library only.

    python3 pipeline/scenarios/commute.py build EVERYBODY.csv ...   one file of `city-cli metro --everybody` per seed
    python3 pipeline/scenarios/commute.py check                     are the committed answers sound?

Writes data/results/commute.json. Its districts come from OpenStreetMap, so it is under the ODbL as well.
"""
import csv
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "data" / "results" / "commute.json"
CLOSED = {"line": "板南線", "from": "07:30", "to": "09:30"}
# People enter their first station in one of these half hours.
SLOT = 1800
SLOTS = [int(h * 3600) for h in (6.5, 7, 7.5, 8, 8.5, 9)]
# Fewer riders a day than this in half an hour say nothing about anybody.
ENOUGH = 50
KEYS = ["riders", "met_percent", "usual_min", "low_min", "middle_min", "high_min", "gave_up_percent"]


def inside(x: float, y: float, rings: list) -> bool:
    odd = False
    for ring in rings:
        for (x1, y1), (x2, y2) in zip(ring, ring[1:] + ring[:1]):
            if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
                odd = not odd
    return odd


def homes(stations: dict, districts: dict) -> dict[str, str]:
    """District of every station."""
    out = {}
    for name, s in stations.items():
        found = [d for d, v in districts.items() if inside(s["lon"], s["lat"], v["rings"])]
        if len(found) != 1:
            raise SystemExit(f"{name} is in {found or 'no district'}")
        out[name] = found[0]
    return out


def share(sorted_values: list[int], percent: int) -> int:
    return round(sorted_values[(len(sorted_values) - 1) * percent // 100] / 60)


def answer(trips: list[tuple[int, int | None, bool]], days: int) -> list | None:
    """Times are of those who met the closure, or of everybody when hardly anybody did."""
    if len(trips) < ENOUGH * days:
        return None
    met = [t for t in trips if t[2]]
    percent = round(100 * len(met) / len(trips))
    about = met if percent >= 1 and len(met) >= ENOUGH else trips
    usual, takes = sorted(t[0] for t in about), sorted(t[1] for t in about if t[1] is not None)
    lost = round(100 * (len(about) - len(takes)) / len(about))
    # Too few arrive to say how long it takes.
    times = [share(takes, p) for p in (10, 50, 90)] if len(takes) >= ENOUGH else [None] * 3
    return [round(len(trips) / days), percent if about is met else 0, share(usual, 50), *times, lost]


def together(files: list, district: dict[str, str]) -> dict:
    found: dict = {}
    for f in files:
        for r in csv.DictReader(f):
            slot = (int(r["set_out_s"]) - SLOTS[0]) // SLOT
            a, b = district[r["from"]], district[r["to"]]
            # A few miss the last train even on a usual day; nobody does in the morning.
            if 0 <= slot < len(SLOTS) and r["usual_s"]:
                trip = (int(r["usual_s"]), int(r["takes_s"]) if r["takes_s"] else None, r["spoiled"] == "1")
                found.setdefault((a, b), [[] for _ in SLOTS])[slot].append(trip)
    out: dict = {}
    for (a, b), slots in sorted(found.items()):
        told = [answer(s, len(files)) for s in slots]
        if any(told):
            out.setdefault(a, {})[b] = told
    return out


def build(paths: list[Path]) -> None:
    stations = json.loads((ROOT / "data/city/metro/network.json").read_text("utf-8"))["stations"]
    districts = json.loads((ROOT / "data/city/basemap/districts.json").read_text("utf-8"))["districts"]
    files = [open(p, encoding="utf-8") for p in paths]
    pairs = together(files, homes(stations, districts))
    about = {"closed": CLOSED, "seeds": len(paths), "slots": SLOTS, "keys": KEYS, "attribution": "© OpenStreetMap contributors, ODbL 1.0"}
    lines = ",\n".join(f"{json.dumps(a, ensure_ascii=False)}: {json.dumps(v, ensure_ascii=False, separators=(',', ':'))}" for a, v in pairs.items())
    OUT.write_text(f'{{"about": {json.dumps(about, ensure_ascii=False)},\n"pairs": {{\n{lines}\n}}}}\n', "utf-8")


def problems(data: dict, districts: set[str]) -> list[str]:
    out = [] if data["about"]["seeds"] >= 5 else ["fewer than five seeds"]
    for a, to in data["pairs"].items():
        for b, slots in to.items():
            if not {a, b} <= districts:
                out.append(f"{a}, {b}: not a district of the map")
            if len(slots) != len(data["about"]["slots"]):
                out.append(f"{a}, {b}: times missing")
            for s in filter(None, slots):
                r = dict(zip(KEYS, s, strict=True))
                if not (r["riders"] >= ENOUGH and 0 <= r["met_percent"] <= 100 and 0 <= r["gave_up_percent"] <= 100
                        and (r["gave_up_percent"] > 0 if r["low_min"] is None else 0 < r["low_min"] <= r["middle_min"] <= r["high_min"])):
                    out.append(f"{a}, {b}: {r}")
    return out


def check() -> int:
    data = json.loads(OUT.read_text("utf-8"))
    found = problems(data, set(json.loads((ROOT / "data/city/basemap/districts.json").read_text("utf-8"))["districts"]))
    print("\n".join(found) or f"answers for {sum(map(len, data['pairs'].values()))} pairs of districts")
    return 1 if found else 0


if __name__ == "__main__":
    if sys.argv[1:2] == ["build"] and len(sys.argv) > 2:
        build([Path(p) for p in sys.argv[2:]])
    elif sys.argv[1:] == ["check"]:
        sys.exit(check())
    else:
        raise SystemExit(__doc__)
