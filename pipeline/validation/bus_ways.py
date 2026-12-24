"""Which roads a bus takes from one stop to the next, with the seconds buses really need.

    python3 pipeline/validation/bus_ways.py OUT.json.gz

Only legs where buses of that very route were seen in that window are used. The observed time is the
time between leaving a stop and reaching the next. The way is the shortest one by car between the two
stops; legs where it is much longer than the straight line are left out, because the way is then
probably wrong. Legs are split by place, not by chance: neighbouring legs share their traffic.
"""
import gzip
import heapq
import json
import math
import sys
import zlib
from collections import defaultdict
from pathlib import Path

from bus_on_roads import CAR, CITY, Roads, xy

WINDOWS = ("am", "noon", "pm")
BLOCK = 2000  # metres; blocks go to calibration or to validation as a whole


def block(x: float, y: float) -> str:
    return f"{int(x // BLOCK)},{int(y // BLOCK)}"


def group(name: str) -> str:
    """Two blocks of three calibrate, the third is only looked at in the end."""
    return "validation" if zlib.crc32(name.encode()) % 3 == 0 else "calibration"


def way(roads: Roads, start: list, goal: list, limit: float) -> list | None:
    """Shortest drive as [road, forward, metres driven on it]."""
    allowed = lambda i, k: roads.roads[i][6 + k] and roads.roads[i][6 + k][2] & CAR
    best, found, ends, heap, came = limit, None, defaultdict(list), [], {}
    for d, i, s in start:
        a, b, length = roads.roads[i][:3]
        length /= 10
        for e, j, t in goal:
            if i == j and allowed(i, int(t < s)) and d + e + abs(t - s) < best:
                best, found = d + e + abs(t - s), [[i, t >= s, abs(t - s)]]
        for k, rest, node in ((0, length - s, b), (1, s, a)):
            if allowed(i, k):
                heap.append((d + rest, node, -1, (i, k == 0, rest)))
    for e, j, t in goal:
        a, b, length = roads.roads[j][:3]
        for k, rest, node in ((0, t, a), (1, length / 10 - t, b)):
            if allowed(j, k):
                ends[node].append((e, rest, (j, k == 0, rest)))
    heapq.heapify(heap)
    while heap:
        cost, node, before, by = heapq.heappop(heap)
        if cost >= best:
            break
        if node in came:
            continue
        came[node] = (before, by)
        for off, rest, last in ends.get(node, ()):
            if cost + off + rest < best:
                best, found = cost + off + rest, (node, last)
        for i, forward, nxt, length in roads.out[node]:
            if nxt not in came:
                heapq.heappush(heap, (cost + length, nxt, node, (i, forward, length)))
    if isinstance(found, tuple):
        node, last = found
        steps = [list(last)]
        while node >= 0:
            node, by = came[node]
            steps.append(list(by))
        found = steps[::-1]
    return found


def main(out: Path) -> None:
    read = lambda f: json.loads(gzip.decompress((CITY / f).read_bytes()))
    roads, bus, times = Roads(read("roads/network.json.gz")), read("bus/network.json.gz"), read("bus/times.json.gz")
    roads.out = defaultdict(list)
    for i, (a, b, length, _, _, _, there, back, _) in enumerate(roads.roads):
        if there and there[2] & CAR:
            roads.out[a].append((i, True, b, length / 10))
        if back and back[2] & CAR:
            roads.out[b].append((i, False, a, length / 10))
    seen = defaultdict(lambda: defaultdict(list))
    for route in bus["routes"]:
        for stops, windows in zip(route["stops"], times["routes"].get(route["id"], ())):
            for name in WINDOWS:
                for leg, seconds, source in zip(zip(stops, stops[1:]), *(windows or {}).get(name, ((), ""))[:2]):
                    if source == "o" and leg[0] != leg[1] and "虛擬" not in bus["places"][leg[0]][0] + bus["places"][leg[1]][0]:
                        seen[leg][name].append(seconds)
    at = {p: xy(*bus["places"][p][1:]) for leg in seen for p in leg}
    near = {p: roads.near(q) for p, q in at.items()}
    legs, lost = [], 0
    for (a, b), windows in sorted(seen.items()):
        straight = math.dist(at[a], at[b])
        steps = way(roads, near[a], near[b], 3 * straight + 1500) if near[a] and near[b] else None
        if not steps or sum(s[2] for s in steps) > 1.3 * straight + 150 or straight < 150:
            lost += 1
            continue
        middle = block((at[a][0] + at[b][0]) / 2, (at[a][1] + at[b][1]) / 2)
        median = {n: sorted(v)[len(v) // 2] for n, v in windows.items()}
        legs.append([a, b, group(middle), [[i, int(f), round(m)] for i, f, m in steps], median, middle])
    out.write_bytes(gzip.compress(json.dumps(legs, separators=(",", ":")).encode(), mtime=0))
    print(f"legs {len(legs)}, left out {lost}, for validation {sum(l[2] == 'validation' for l in legs)}")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
