"""Clean OpenStreetMap roads into a network for cars and motorcycles. Needs `pip install duckdb`.

    python3 pipeline/roads/fetch_osm.py
    python3 pipeline/roads/road_network.py

Writes data/city/roads/network.json.gz and import_report.json. Every guess is counted in the report
and listed in docs/ASSUMPTIONS.md (A30 to A34).
"""
import gzip
import hashlib
import json
import math
import re
import statistics
import struct
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "data" / "cache" / "osm_highways.parquet"
OUT = ROOT / "data" / "city" / "roads"
CAR, MOTORCYCLE = 1, 2
# Vehicles per lane and hour: the defaults of MATSim's OsmNetworkReader; service is ours (A31).
CAPACITY = {
    "motorway": 2000, "motorway_link": 1500, "trunk": 2000, "trunk_link": 1500, "primary": 1500, "primary_link": 1500,
    "secondary": 1000, "secondary_link": 1000, "tertiary": 600, "tertiary_link": 600, "unclassified": 600,
    "residential": 600, "living_street": 300, "service": 300,
}
CLASSES = list(CAPACITY)
FAST = {"motorway", "motorway_link", "trunk", "trunk_link"}
CLOSED = {"no", "private", "permit", "emergency", "delivery", "customers"}
TAGS = ["highway", "service", "name", "ref", "bridge", "tunnel", "lanes", "maxspeed", "oneway", "access", "motor_vehicle", "motorcycle"]


def modes(tags: dict, notes: Counter) -> int:
    """Who may drive here. The most exact tag wins; what nobody wrote down is not taken as allowed
    on fast roads, where ordinary motorcycles are usually banned."""
    kind = tags["highway"]
    if kind not in CAPACITY:
        # Lanes for motorcycles alone are sometimes drawn as cycleways.
        return MOTORCYCLE if kind == "cycleway" and tags["motorcycle"] in ("yes", "designated") else 0
    if kind == "service" and tags["service"] not in (None, "alley"):
        return 0
    motor = tags["motor_vehicle"] or tags["access"]
    out = 0 if motor in CLOSED else CAR
    rider = tags["motorcycle"]
    if rider is None:
        if kind in FAST:
            notes["motorcycles_unknown_taken_as_banned"] += 1
        elif out:
            out |= MOTORCYCLE
    elif rider not in CLOSED and not rider.startswith(">"):
        out |= MOTORCYCLE
        if rider == "designated" and kind in ("service", "unclassified", "residential") and motor not in ("yes", "designated"):
            out = MOTORCYCLE
    return out


def directions(tags: dict, notes: Counter) -> tuple[bool, bool]:
    """Whether one may drive along the way as drawn, and against it."""
    way = tags["oneway"]
    if way == "yes":
        return True, False
    if way == "-1":
        return False, True
    if way is None and tags["highway"] in ("motorway", "motorway_link"):
        notes["oneway_implied"] += 1
        return True, False
    if way not in (None, "no"):
        notes["oneway_unclear"] += 1
    return True, True


def number(text: str | None) -> int | None:
    """A plain number, or None: '50', '50kmh', but not '50|40' or '30 mph'."""
    found = re.fullmatch(r"(\d+)\s*(km/?h)?", text or "")
    return int(found[1]) if found and int(found[1]) > 0 else None


def usual(ways: list[dict]) -> tuple[dict, dict]:
    """Median speed per class, and lanes per direction per class and one-way or not, where written down."""
    speeds, lanes = defaultdict(list), defaultdict(list)
    for w in ways:
        kind, both = w["highway"], all(w["ways"])
        if speed := number(w["maxspeed"]):
            speeds[kind].append(speed)
        if total := number(w["lanes"]):
            lanes[kind, both].append(max(1, total // 2) if both else total)
    return ({k: round(statistics.median(v)) for k, v in speeds.items()}, {k: round(statistics.median(v)) for k, v in lanes.items()})


def metres(line: list[tuple[float, float]]) -> float:
    total = 0.0
    for (x1, y1), (x2, y2) in zip(line, line[1:]):
        total += math.hypot((x2 - x1) * 111_320 * math.cos(math.radians((y1 + y2) / 2)), (y2 - y1) * 110_770)
    return total


def linestring(wkb: bytes) -> list[tuple[float, float]]:
    """Points of a little-endian WKB line; other shapes give none."""
    if wkb[:5] != b"\x01\x02\x00\x00\x00":
        return []
    n = struct.unpack_from("<I", wkb, 5)[0]
    flat = struct.unpack_from(f"<{2 * n}d", wkb, 9)
    return list(zip(flat[::2], flat[1::2]))


def cut(ways: list[dict]) -> list[dict]:
    """Ways cut wherever they meet. OpenStreetMap roads that cross without meeting, such as a
    bridge over a street, do not share a point there."""
    uses = Counter(p for w in ways for p in w["line"])
    for w in ways:
        uses[w["line"][0]] += 1
        uses[w["line"][-1]] += 1
    out = []
    for w in ways:
        start = 0
        for i in range(1, len(w["line"])):
            if uses[w["line"][i]] > 1:
                piece = w["line"][start:i + 1]
                start = i
                if len(piece) > 2 or piece[0] != piece[1]:
                    out.append({**w, "line": piece})
    return out


def turned(road: dict) -> dict:
    return {**road, "line": road["line"][::-1], "sides": road["sides"][::-1]}


def join(roads: list[dict], keep: set) -> list[dict]:
    """Roads merged across points where nothing happens: exactly two meet, and they are alike."""
    at = defaultdict(list)
    for i, r in enumerate(roads):
        at[r["line"][0]].append(i)
        at[r["line"][-1]].append(i)
    alike = lambda a, b: all(a[k] == b[k] for k in ("highway", "name", "sides", "bridge", "tunnel"))
    done, out = [False] * len(roads), []
    for i, r in enumerate(roads):
        if done[i]:
            continue
        done[i] = True
        for _ in range(2):  # Onwards from the end, turn round, onwards from the other end.
            while True:
                end = r["line"][-1]
                near = [j for j in at[end] if not done[j]]
                if len(at[end]) != 2 or len(near) != 1 or end in keep:
                    break
                other = roads[near[0]]
                if other["line"][0] != end:
                    other = turned(other)
                if not alike(r, other):
                    break
                done[near[0]] = True
                r = {**r, "line": r["line"] + other["line"][1:]}
            r = turned(r)
        out.append(r)
    return out


def main_part(roads: list[dict], mode: int) -> set:
    """The largest set of points from each of which this mode can reach all others and return."""
    ahead, back = defaultdict(list), defaultdict(list)
    for r in roads:
        a, b = r["line"][0], r["line"][-1]
        for (s, t), side in (((a, b), r["sides"][0]), ((b, a), r["sides"][1])):
            if side and side[2] & mode:
                ahead[s].append(t)
                back[t].append(s)
    # Kosaraju: order by finishing time, then collect on the reversed graph.
    seen, order = set(), []
    for first in list(ahead):
        if first in seen:
            continue
        seen.add(first)
        stack = [(first, iter(ahead[first]))]
        while stack:
            node, rest = stack[-1]
            for nxt in rest:
                if nxt not in seen:
                    seen.add(nxt)
                    stack.append((nxt, iter(ahead.get(nxt, ()))))
                    break
            else:
                order.append(node)
                stack.pop()
    best, seen = set(), set()
    for first in reversed(order):
        if first in seen:
            continue
        part, todo = {first}, [first]
        seen.add(first)
        while todo:
            for nxt in back.get(todo.pop(), ()):
                if nxt not in seen:
                    seen.add(nxt)
                    part.add(nxt)
                    todo.append(nxt)
        best = max(best, part, key=len)
    return best


def open_short_ramps(pieces: list[dict]) -> dict[str, int]:
    """Lets motorcycles on untagged ramps, where a stretch begins and ends at ordinary roads open to
    them: it joins streets rather than leading onto the fast road. Returns metres opened by name."""
    can_ride = lambda r: any(s and s[2] & MOTORCYCLE for s in r["sides"])
    ordinary = {p for r in pieces if r["highway"] not in FAST and can_ride(r) for p in (r["line"][0], r["line"][-1])}
    opened = Counter()
    for r in pieces:
        if r["highway"] == "trunk_link" and r["motorcycle"] is None and not can_ride(r) and {r["line"][0], r["line"][-1]} <= ordinary:
            r["sides"] = tuple((*s[:2], s[2] | MOTORCYCLE) if s else None for s in r["sides"])
            opened[str(r["name"])] += metres(r["line"])
    return {k: round(v) for k, v in opened.most_common()}


def only_connected(roads: list[dict]) -> list[dict]:
    """Takes each mode off the roads from which it cannot get everywhere and back."""
    parts = {m: main_part(roads, m) for m in (CAR, MOTORCYCLE)}
    out = []
    for r in roads:
        ends = {r["line"][0], r["line"][-1]}
        allowed = sum(m for m, part in parts.items() if ends <= part)
        sides = tuple((s[0], s[1], s[2] & allowed) if s and s[2] & allowed else None for s in r["sides"])
        if any(sides):
            out.append({**r, "sides": sides})
    return out


def without_dead_alleys(roads: list[dict]) -> list[dict]:
    """Leaves out unnamed service roads that lead nowhere else: no through traffic, and very many.
    Those with a name are often the only road of a village."""
    at = defaultdict(set)
    for i, r in enumerate(roads):
        for p in (r["line"][0], r["line"][-1]):
            at[p].add(i)
    gone, todo = set(), list(at)
    while todo:
        p = todo.pop()
        if len(at[p]) == 1:
            i = next(iter(at[p]))
            r = roads[i]
            if r["highway"] == "service" and not r["name"]:
                gone.add(i)
                for q in (r["line"][0], r["line"][-1]):
                    at[q].discard(i)
                    todo.append(q)
    return [r for i, r in enumerate(roads) if i not in gone]


def simple(line: list[tuple], reach: float = 3.0) -> list[tuple]:
    """Douglas and Peucker: leaves out points closer than `reach` metres to the line without them."""
    keep, todo = {0, len(line) - 1}, [(0, len(line) - 1)]
    while todo:
        a, b = todo.pop()
        (x1, y1), (x2, y2) = line[a], line[b]
        dx, dy = (x2 - x1) * 100_900, (y2 - y1) * 110_770
        far, at = reach, None
        for i in range(a + 1, b):
            px, py = (line[i][0] - x1) * 100_900, (line[i][1] - y1) * 110_770
            along = max(0.0, min(1.0, (px * dx + py * dy) / (dx * dx + dy * dy))) if dx or dy else 0.0
            if (d := math.hypot(px - along * dx, py - along * dy)) > far:
                far, at = d, i
        if at is not None:
            keep.add(at)
            todo += [(a, at), (at, b)]
    return [line[i] for i in sorted(keep)]


def build(rows: list[dict], signals: set) -> tuple[dict, dict]:
    """`rows` are OpenStreetMap ways: their tags and `line`."""
    notes = Counter()
    ways = []
    for tags in rows:
        allowed = modes(tags, notes)
        if allowed and len(tags["line"]) > 1:
            kind = tags["highway"] if tags["highway"] in CAPACITY else "service"
            ways.append({**tags, "highway": kind, "allowed": allowed, "ways": directions(tags, notes)})
    speeds, lanes = usual(ways)
    guessed = defaultdict(lambda: [0.0] * 4)
    for w in ways:
        kind, both, length = w["highway"], all(w["ways"]), metres(w["line"])
        speed, total = number(w["maxspeed"]), number(w["lanes"])
        for i, add in enumerate((True, speed is None, total is None, w["motorcycle"] is None)):
            guessed[kind][i] += length * add
        if total and both and total % 2 and total > 1:
            notes["odd_lanes_rounded_down"] += 1
        each = (max(1, total // 2) if both else total) if total else lanes.get((kind, both), 1)
        side = (each, speed or speeds.get(kind, 30), w["allowed"])
        w["sides"] = tuple(side if open_ else None for open_ in w["ways"])
    pieces = cut([{k: w[k] for k in ("highway", "name", "bridge", "tunnel", "motorcycle", "line", "sides")} for w in ways])
    for p in pieces:
        p["bridge"], p["tunnel"] = p["bridge"] not in (None, "no"), p["tunnel"] not in (None, "no")
    opened = open_short_ramps(pieces)
    length = lambda roads: {k: round(sum(metres(r["line"]) for r in roads if r["highway"] == k) / 1000, 1) for k in CLASSES}
    before = length(pieces)
    connected = only_connected(pieces)
    roads = join(without_dead_alleys(connected), signals)
    kept = {(r["line"][0], r["line"][1], r["line"][-1]) for r in connected}
    lost = Counter()
    for r in pieces:
        if (r["line"][0], r["line"][1], r["line"][-1]) not in kept and r["highway"] not in ("service", "residential", "unclassified", "living_street"):
            lost[f"{r['name']} ({r['highway']})"] += metres(r["line"])
    riding = {(r["line"][0], r["line"][1], r["line"][-1]) for r in connected if any(s and s[2] & MOTORCYCLE for s in r["sides"])}
    lost_lanes = Counter()
    for r in pieces:
        if {s[2] for s in r["sides"] if s} == {MOTORCYCLE} and (r["line"][0], r["line"][1], r["line"][-1]) not in riding:
            lost_lanes[str(r["name"])] += metres(r["line"])
    points = {p: i for i, p in enumerate(dict.fromkeys(p for r in roads for p in (r["line"][0], r["line"][-1])))}
    names = {n: i for i, n in enumerate(sorted({r["name"] for r in roads if r["name"]}))}
    rows_out = []
    for r in roads:
        shape = [round(c * 1e5) for p in simple(r["line"])[1:-1] for c in p]
        rows_out.append([
            points[r["line"][0]], points[r["line"][-1]], max(1, round(metres(r["line"]) * 10)), CLASSES.index(r["highway"]),
            names.get(r["name"], -1), r["bridge"] + 2 * r["tunnel"], *(list(s) if s else 0 for s in r["sides"]), shape,
        ])
    net = {
        "attribution": "© OpenStreetMap contributors, ODbL 1.0",
        "classes": [[k, CAPACITY[k]] for k in CLASSES],
        "names": list(names),
        "points": [[round(x, 6), round(y, 6), int((x, y) in signals)] for x, y in points],
        "roads": rows_out,
    }
    report = {
        "ways_read": len(rows), "ways_for_vehicles": len(ways), "points": len(points), "roads": len(roads),
        "links": sum(bool(s) for r in roads for s in r["sides"]),
        "signals_on_network": sum(p in signals for p in points),
        "speed_when_missing": speeds, "lanes_per_direction_when_missing": {f"{k}, {'two-way' if b else 'one-way'}": v for (k, b), v in sorted(lanes.items())},
        "km": {k: {"read": before[k], "kept": length(roads)[k], "speed_guessed": round(guessed[k][1] / max(1, guessed[k][0]), 2),
                   "lanes_guessed": round(guessed[k][2] / max(1, guessed[k][0]), 2),
                   "motorcycles_untagged": round(guessed[k][3] / max(1, guessed[k][0]), 2)} for k in CLASSES},
        "notes": dict(sorted(notes.items())),
        "ramps_opened_to_motorcycles_m": opened,
        "motorcycle_lanes_dropped_m": {k: round(v) for k, v in lost_lanes.most_common()},
        "main_roads_dropped_m": {k: round(v) for k, v in lost.most_common(40)},
    }
    return net, report


def main() -> None:
    import duckdb

    columns = ", ".join(TAGS)
    db = duckdb.connect()
    read = lambda where: db.execute(f"select {columns}, geometry from read_parquet(?) where {where} order by id", [str(SOURCE)]).fetchall()
    rows = [dict(zip(TAGS, r)) | {"line": linestring(bytes(r[-1]))} for r in read("type = 'way'")]
    signals = {struct.unpack_from("<2d", bytes(r[-1]), 5) for r in read("type = 'node'")}
    net, report = build(rows, signals)
    text = json.dumps(net, ensure_ascii=False, separators=(",", ":"))
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "network.json.gz").write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    report = {"input_sha256": hashlib.sha256(SOURCE.read_bytes()).hexdigest(), **report}
    (OUT / "import_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", "utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
