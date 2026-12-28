"""Everything `city-cli day` needs to let people choose how to travel: vehicles owned per district,
YouBike stations and rides, and the metro and buses by time of day. See data/city/modes/README.md.

    pip install duckdb
    python3 pipeline/modes/mode_data.py
"""
import csv
import gzip
import hashlib
import json
import sys
import tempfile
import zipfile
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / "data" / "cache"
CITY = ROOT / "data" / "city"
OUT = CITY / "modes"
sys.path.insert(0, str(ROOT / "pipeline" / "transit"))
from bus_streets import metres, usable, window  # noqa: E402

# Times of day with their own timetable, in minutes.
PERIODS = [(300, 420), (420, 570), (570, 1020), (1020, 1170), (1170, 1560)]
# Tuesday to Friday, both without a holiday or a typhoon. The second set is only for checking.
CALIBRATE = ("2026-10-13", "2026-10-14", "2026-10-15", "2026-10-16")
VALIDATE = ("2026-10-27", "2026-10-28", "2026-10-29", "2026-10-30")
# Guess: passenger cars in New Taipei that are neither taxis nor rented out (A47).
PRIVATE = 0.95


def package(path: str):
    raw = (CITY / path).read_bytes()
    return json.loads(gzip.decompress(raw) if path.endswith("gz") else raw)


def shared(total: float, weights: list[int]) -> list[int]:
    return [round(total * w / sum(weights)) for w in weights]


def vehicles(zones: list[str], people: list[int], taipei: list[dict], counties: list[dict]) -> tuple[list, list]:
    """Private cars and motorcycles per zone. New Taipei only publishes the whole city (A47)."""
    cars, bikes = [0] * len(zones), [0] * len(zones)
    here = {r["行政區別"]: r for r in taipei if r["統計期"] == taipei[-1]["統計期"]}
    for i, z in enumerate(zones):
        if z.startswith("臺北市"):
            row = here[z[3:]]
            cars[i], bikes[i] = int(row["機動車輛登記數/汽車/小型車自用"]), int(row["機動車輛登記數/機車"])
    rest = [i for i, z in enumerate(zones) if z.startswith("新北市")]
    row = max((r for r in counties if r["地區"] == "新北市"), key=lambda r: int(r["年"]))
    for out, total in ((cars, int(row["小客車數"]) * PRIVATE), (bikes, int(row["機車數"]))):
        for i, n in zip(rest, shared(total, [people[i] for i in rest])):
            out[i] = n
    return cars, bikes


def short(name: str) -> str:
    return name.split("_", 1)[-1]


def stations(taipei: list[dict], new_taipei: list[dict]) -> list[list]:
    """Name, longitude, latitude, docks, bikes there at the time of the download."""
    out = [[short(s["sna"]), float(s["longitude"]), float(s["latitude"]), int(s["Quantity"]), int(s["available_rent_bikes"]), "TPE"]
           for s in taipei if s["act"] == "1"]
    out += [[short(s["sna"]), float(s["lng"]), float(s["lat"]), int(s["tot_quantity"]), int(s["sbi_quantity"]), "NTPC"]
            for s in new_taipei if s["act"] == "1"]
    return [[*s[:3], max(s[3], 1), min(s[4], max(s[3], 1)), s[5]] for s in out]


def rides_of(days: int, rows: list[tuple], place: dict) -> dict:
    """Average weekday: `rows` are (from, to, hour, seconds, rides). Only rides from Taipei stations are published."""
    hours, km, total, speed = Counter(), Counter(), 0, []
    for a, b, hour, seconds, n in rows:
        total += n
        hours[hour] += n
        if a in place and b in place and a != b:
            d = metres(place[a], place[b])
            km[min(int(d / 500), 12)] += n
            if d >= 500 and seconds > 0:
                speed.append((d / seconds, n))
    speed.sort()
    half, middle = sum(n for _, n in speed) / 2, 0.0
    for v, n in speed:
        half -= n
        if half <= 0:
            middle = v
            break
    return {
        "rides": round(total / days),
        "by_hour": [round(hours[h] / days) for h in range(24)],
        "by_half_km": [round(km[k] / days) for k in range(13)],
        "median_straight_m_per_s": round(middle, 2),
    }


def rides(place: dict) -> dict:
    import duckdb

    with tempfile.TemporaryDirectory(dir=CACHE) as folder:
        with zipfile.ZipFile(CACHE / "bike_rides_202610.zip") as z:
            path = z.extract("202610.csv", folder)
        con = duckdb.connect(config={"threads": 3})
        rows = con.execute(
            """select infodate, rent_station, return_station, hour(rent_time::timestamp), epoch(rent::interval)::int, count(*)
               from read_csv(?, header=true, all_varchar=true) where infodate in (select unnest(?)) group by all""",
            [path, [*CALIBRATE, *VALIDATE]],
        ).fetchall()
    of = lambda days: rides_of(len(days), [r[1:] for r in rows if r[0] in days], place)
    return {"calibrate": of(CALIBRATE), "validate": of(VALIDATE), "days": {"calibrate": CALIBRATE, "validate": VALIDATE}}


def headway(starts: list[int], period: tuple[int, int]) -> int:
    """Average seconds between buses, or 0 when none starts then."""
    n = sum(period[0] <= m < period[1] for m in starts)
    return (period[1] - period[0]) * 60 // n if n else 0


def metro_headway(rows: list[dict], period: tuple[int, int]) -> int:
    """Trains of a service over the period, from the middle of the published range."""
    trains = 0.0
    for r in rows:
        both = min(period[1], r["to_min"]) - max(period[0], r["from_min"])
        if both > 0:
            trains += both * 2 / (r["low_min"] + r["high_min"])
    return round((period[1] - period[0]) * 60 / trains) if trains else 0


def transit(metro: dict, bus: dict, times: dict) -> dict:
    """Stops and one pattern per route and direction: seconds to each next stop and headway by period."""
    names = list(metro["stations"])
    index = {n: i for i, n in enumerate(names)}
    stops = [[metro["stations"][n]["lon"], metro["stations"][n]["lat"]] for n in names]
    patterns = []
    for s in metro["services"]:
        legs = [run + stand for run, stand in zip(s["run_s"], [0, *s["dwell_s"][1:-1]])]
        back = [run + stand for run, stand in zip(s["run_s"][::-1], [0, *s["dwell_s"][1:-1][::-1]])]
        waits = [metro_headway(s["weekday"], p) for p in PERIODS]
        for line, seconds in ((s["stops"], legs), (s["stops"][::-1], back)):
            patterns.append({"line": s["platform"], "stops": [index[x] for x in line], "seconds": [seconds] * len(PERIODS), "headway": waits})
    place = {}
    for p, (name, lon, lat) in bus["places"].items():
        if usable(name):
            place[p] = len(stops)
            stops.append([lon, lat])
    for r in bus["routes"]:
        for way, line in enumerate(r["stops"]):
            starts = [m for kind, found in r["departures"].items() if kind in (("round", "go"), ("round", "back"))[way]
                      for m in found["listed"] + found["from_headway"]]
            seconds = []
            for period in PERIODS:
                w = window((period[0] + period[1]) / 2)
                run, _, stand, _ = times["routes"][r["id"]][way][w]
                usual = times["ride"][r["id"].split("-")[0]][w][0]
                legs, extra = [], 0
                for i, t in enumerate(run):
                    extra += max(1, round(t * usual)) + (stand[i] if i else 0)
                    if line[i + 1] in place:
                        legs.append(extra)
                        extra = 0
                seconds.append(legs if line[0] in place else legs[1:])
            kept = [place[p] for p in line if p in place]
            waits = [headway(starts, p) for p in PERIODS]
            if len(kept) > 1 and any(waits):
                patterns.append({"line": "", "route": r["name"], "stops": kept, "seconds": seconds, "headway": waits})
    changes = [[index[t["from"]], index[t["to"]], t["minutes"]] for t in metro["transfers"]]
    return {"stops": stops, "metro_stations": names, "patterns": patterns, "transfers": changes}


def main() -> None:
    read = lambda name: list(csv.DictReader((CACHE / name).read_text("utf-8-sig").splitlines()))
    town = package("population/zones.json.gz")
    zones, people = [z["name"] for z in town["zones"]], [sum(z["people"]) for z in town["zones"]]
    taipei = read("vehicles_taipei.csv")
    cars, motorcycles = vehicles(zones, people, taipei, read("vehicles_counties.csv"))
    found = stations(json.loads((CACHE / "bikes_taipei.json").read_text("utf-8")), read("bikes_new_taipei.csv"))
    ridden = rides({s[0]: (s[1], s[2]) for s in reversed(found)})
    roads = CITY / "roads" / "network.json.gz"
    out = {
        "attribution": "臺北市政府、新北市政府、臺北大眾捷運、國家發展委員會",
        "roads_sha256": hashlib.sha256(roads.read_bytes()).hexdigest(),
        "periods": PERIODS,
        "zones": zones,
        "cars": cars,
        "motorcycles": motorcycles,
        "bikes": found,
        "rides": ridden,
        # Share of trips by main way of travel, per mille. Different years and different ways of counting (A48).
        "surveys": {
            "臺北市": {"year": 2024, "metro": 160, "bus": 137, "walk": 208, "bike": 38, "motorcycle": 201, "car": 163},
            "新北市": {"year": 2022, "metro": 111, "bus": 105, "walk": 123, "bike": 18, "motorcycle": 389, "car": 177,
                    "commute_minutes": [6.8, 24.4, 18.5, 20.1, 13.4, 4.1, 12.7]},
        },
        "transit": transit(package("metro/network.json"), package("bus/network.json.gz"), package("bus/times.json.gz")),
    }
    OUT.mkdir(parents=True, exist_ok=True)
    text = json.dumps(out, ensure_ascii=False, separators=(",", ":"))
    (OUT / "modes.json.gz").write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    report = {
        "vehicles_registered": taipei[-1]["統計期"],
        "cars": sum(cars), "motorcycles": sum(motorcycles),
        "bike_stations": Counter(s[5] for s in found), "docks": sum(s[3] for s in found), "bikes_at_stations": sum(s[4] for s in found),
        "rides": ridden,
        "patterns": len(out["transit"]["patterns"]), "stops": len(out["transit"]["stops"]),
    }
    (OUT / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False))


if __name__ == "__main__":
    main()
