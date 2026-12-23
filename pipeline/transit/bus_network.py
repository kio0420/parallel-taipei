"""Taipei and New Taipei bus network from the cities' open files. Standard library only.

    python3 pipeline/inventory/fetch_samples.py --manifest bus.json
    python3 pipeline/transit/bus_network.py     # data/cache/ -> data/city/bus/

The files never say which direction a departure runs in. How that is decided is in
data/city/bus/README.md; the guesses are A17 to A20 in docs/ASSUMPTIONS.md.
"""
import gzip
import json
import re
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / "data" / "cache"
OUT = ROOT / "data" / "city" / "bus"
CITIES = {"TPE": "blobbus", "NTPC": "ntpcbus"}
WEDNESDAY = "4"  # 1 is Sunday (A3)
DAY_STARTS = 240  # a bus at 00:10 belongs to the evening before
GO, BACK, ROUND = "go", "back", "round"


def read(folder: str, table: str) -> dict:
    """Taipei's files start with a BOM, New Taipei's do not."""
    return json.loads(gzip.decompress((CACHE / f"{folder}_{table}.json.gz").read_bytes()).decode("utf-8-sig"))


def minutes(hhmm: str) -> int:
    t = int(hhmm[:2]) * 60 + int(hhmm[2:])
    return t + 1440 if t < DAY_STARTS else t


def alike(place: str, end: str) -> bool:
    """Whether two place names share two characters in a row, station words aside."""
    a, b = (re.sub("捷運|車站|轉運站|公車|站", "", s) for s in (place, end))
    return any(a[i : i + 2] in b for i in range(len(a) - 1))


def one_end(place: str, start: str, end: str) -> str | None:
    """GO if the place is only like the end of the route, BACK if only like its start."""
    s, e = alike(place, start), alike(place, end)
    return None if s == e else GO if e else BACK


def trip_kinds(names: list[str], start: str, end: str) -> list[str]:
    """What one departure of each variant of a route is: one way, or out and back."""
    names = [n.replace("往返", "") for n in names]
    kinds: list[str | None] = []
    for n in names:
        if re.search("返|反程", n):
            kinds.append(BACK)
        elif re.search(r"去|往程|往\d", n):  # "往13:00" is outward at 13:00
            kinds.append(GO)
        elif m := re.search(r"往([^()]+)", n):
            kinds.append(one_end(m[1], start, end) or "towards")
        elif m := re.search(r"([^()\d]+?)發", n):
            way = one_end(m[1], start, end)
            kinds.append({GO: "from end", BACK: "from start", None: ROUND}[way])
        else:
            kinds.append(ROUND)
    # "往X" with an X that is neither end: the opposite of the other "往" variants of the route.
    known = {k for k in kinds if k in (GO, BACK)}
    other = GO if known == {BACK} else BACK if known == {GO} else ROUND
    both_ends = "from end" in kinds
    final = {"towards": other, "from end": BACK, "from start": GO if both_ends else ROUND}
    return [final.get(k, k) for k in kinds]


def from_headways(bands: set[tuple[int, int, int, int]]) -> list[int]:
    """Departures at the middle of the posted range. Variants of one route repeat the same
    headways, so where bands overlap only the densest counts."""
    edges = sorted({t for a, b, _, _ in bands for t in (a, b)})
    out = [a for a, b, _, _ in bands if a == b]
    at, gap = None, None
    for a, b in zip(edges, edges[1:]):
        gaps = [(low + high) / 2 for s, e, low, high in bands if s <= a and b <= e]
        if not gaps:
            at = None
            continue
        # Carry the rhythm over a change of headway.
        at = a if at is None else max(a, min(at, at - gap + min(gaps)))
        gap = min(gaps)
        while at < b:
            out.append(int(at))
            at += gap
    return sorted(set(out))


def add_headways(listed: list[int], filled: list[int]) -> list[int]:
    """Drop a filled-in departure that a listed one already stands for."""
    if not filled:
        return []
    gaps = [b - a for a, b in zip(filled, filled[1:])] or [0]
    return [t for i, t in enumerate(filled) if all(abs(t - x) * 2 >= max(1, gaps[min(i, len(gaps) - 1)]) for x in listed)]


def import_city(city: str, routes: list, stops: list, times: list, headways: list, places: dict, report: dict) -> list[dict]:
    variants: dict[int, dict] = {}
    operators = defaultdict(set)
    for r in routes:  # one row per variant and operator
        variants.setdefault(r["pathAttributeId"], r)
        operators[r["Id"]].add(r["providerName"])
    listed, bands = defaultdict(list), defaultdict(set)
    for t in times:
        if t["DateType"] == "0" and t["DateValue"] == WEDNESDAY:
            listed[t["PathAttributeId"]].append(minutes(t["DepartureTime"]))
    for h in headways:
        if h["DateType"] == "0" and h["DateValue"] == WEDNESDAY:
            a, b = minutes(h["StartTime"]), minutes(h["EndTime"])
            if b < a:
                report["headway_bands_backwards"] += 1
                continue
            bands[h["PathAttributeId"]].add((a, b, int(h["LongHeadway"]), int(h["LowHeadway"])))
    sequence = defaultdict(lambda: ([], []))
    for s in sorted(stops, key=lambda s: s["seqNo"]):
        place = str(s["stopLocationId"])
        places.setdefault(place, [s["nameZh"], float(s["longitude"]), float(s["latitude"])])
        # The boarding field (pgp) is left out: it marks many first stops as alighting only.
        sequence[s["routeId"]][int(s["goBack"])].append(place)
    by_route = defaultdict(list)
    for v in variants.values():
        by_route[v["Id"]].append(v)
    out = []
    for route, rows in sorted(by_route.items()):
        first = rows[0]
        ways = sequence[route]
        kinds = trip_kinds([v["pathAttributeName"] for v in rows], first["departureZh"], first["destinationZh"])
        trips = defaultdict(list)
        posted = defaultdict(set)
        for v, kind in zip(rows, kinds):
            p = v["pathAttributeId"]
            if not ways[1]:
                kind = GO  # a loop, or a route that lists one direction only
            if listed[p] or bands[p]:
                report["variants_with_times"] += 1
            else:
                report["variants_without_times"] += 1
            trips[kind] += listed[p]
            posted[kind] |= bands[p]
        departures = {}
        for kind in (ROUND, GO, BACK):
            every = [t for k in {kind, ROUND} for t in trips[k]]
            filled = add_headways(every, from_headways(posted[kind]))
            # One-way variants that repeat the headways of the whole route add nothing.
            if kind != ROUND and posted[kind] and posted[ROUND]:
                whole = from_headways(posted[ROUND])
                filled = [t for t in filled if not whole[0] <= t <= whole[-1]]
            if trips[kind] or filled:
                departures[kind] = {"listed": sorted(trips[kind]), "from_headway": filled}
        if not departures:
            has_hours = bool(first["goFirstBusTime"].strip())
            report["routes_gap" if has_hours else "routes_not_on_weekdays"].append(f"{city} {first['nameZh']}")
            continue
        out.append(
            {
                "id": f"{city}-{route}",
                "name": first["nameZh"],
                "operators": sorted(operators[route]),
                "from": first["departureZh"],
                "to": first["destinationZh"],
                "stops": [w for w in ways if w],
                "departures": departures,
            }
        )
    return out


def count(routes: list[dict]) -> dict[str, int]:
    n = Counter()
    for r in routes:
        for kind, d in r["departures"].items():
            n["bus_trips_listed"] += len(d["listed"]) * (1 + (kind == ROUND))
            n["bus_trips_from_headway"] += len(d["from_headway"]) * (1 + (kind == ROUND))
        n["one_direction_only"] += len(r["stops"]) == 1
    return {"routes": len(routes), **n}


def build() -> tuple[dict, dict]:
    places: dict[str, list] = {}
    report: dict = {"headway_bands_backwards": 0, "variants_with_times": 0, "variants_without_times": 0, "routes_gap": [], "routes_not_on_weekdays": []}
    routes, updated = [], {}
    for city, folder in CITIES.items():
        tables = [read(folder, t) for t in ("GetRoute", "GetStop", "GetTimeTable", "GetSemiTimeTable")]
        updated[city] = max(t["EssentialInfo"]["UpdateTime"] for t in tables)
        mine = import_city(city, *(t["BusInfo"] for t in tables), places, report)
        report[city] = count(mine)
        routes += mine
    used = {p for r in routes for way in r["stops"] for p in way}
    report["places"] = len(used)
    return {"updated": updated, "places": {p: places[p] for p in sorted(used, key=int)}, "routes": routes}, report


if __name__ == "__main__":
    net, report = build()
    OUT.mkdir(parents=True, exist_ok=True)
    text = json.dumps(net, ensure_ascii=False, separators=(",", ":"))
    (OUT / "network.json.gz").write_bytes(gzip.compress(text.encode("utf-8"), 9, mtime=0))
    (OUT / "import_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", "utf-8")
    print(json.dumps(report, ensure_ascii=False)[:1500])
