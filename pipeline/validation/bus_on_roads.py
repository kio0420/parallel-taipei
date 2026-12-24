"""Do real bus routes fit the road network? Buses were not used to build it.

    python3 pipeline/validation/bus_on_roads.py

For every pair of consecutive bus stops: is there a way by car from one to the other, and how much
longer is it than the straight line? Missing roads and wrong one-way streets show up as detours.
"""
import gzip
import heapq
import json
import math
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CITY = ROOT / "data" / "city"
CELL = 60  # metres; also how far a stop may be from its road
CAR = 1


def xy(lon: float, lat: float) -> tuple[float, float]:
    return lon * 100_900, lat * 110_770


class Roads:
    def __init__(self, net: dict):
        self.names, self.roads = net["names"], net["roads"]
        self.points = [xy(x, y) for x, y, _ in net["points"]]
        self.ahead, self.grid = defaultdict(list), defaultdict(set)
        self.lines = []
        for i, (a, b, length, _, _, _, out, back, shape) in enumerate(self.roads):
            line = [self.points[a], *(xy(x / 1e5, y / 1e5) for x, y in zip(shape[::2], shape[1::2])), self.points[b]]
            self.lines.append(line)
            if out and out[2] & CAR:
                self.ahead[a].append((b, length / 10))
            if back and back[2] & CAR:
                self.ahead[b].append((a, length / 10))
            if any(s and s[2] & CAR for s in (out, back)):
                for (x1, y1), (x2, y2) in zip(line, line[1:]):
                    n = int(math.hypot(x2 - x1, y2 - y1) // 30) + 1
                    for k in range(n + 1):
                        self.grid[int((x1 + (x2 - x1) * k / n) // CELL), int((y1 + (y2 - y1) * k / n) // CELL)].add(i)

    def near(self, p: tuple[float, float]) -> list[tuple[float, int, float]]:
        """(distance, road, metres along it) of the roads around a stop."""
        cx, cy = int(p[0] // CELL), int(p[1] // CELL)
        out = []
        for i in {r for dx in (-1, 0, 1) for dy in (-1, 0, 1) for r in self.grid.get((cx + dx, cy + dy), ())}:
            best, along = (math.inf, 0.0), 0.0
            for (x1, y1), (x2, y2) in zip(self.lines[i], self.lines[i][1:]):
                dx, dy = x2 - x1, y2 - y1
                size = math.hypot(dx, dy)
                t = max(0.0, min(1.0, ((p[0] - x1) * dx + (p[1] - y1) * dy) / size**2)) if size else 0.0
                best = min(best, (math.hypot(p[0] - x1 - t * dx, p[1] - y1 - t * dy), along + t * size))
                along += size
            if best[0] <= CELL:
                out.append((best[0], i, min(best[1], self.roads[i][2] / 10)))
        return sorted(out)[:12]

    def drive(self, start: list, goal: list, limit: float) -> float | None:
        """Shortest drive in metres from any road near one stop to any near the other."""
        ends = defaultdict(list)
        best = math.inf
        heap = []
        for d, i, s in start:
            a, b, length, *_, out, back, _ = self.roads[i]
            length /= 10
            for e, j, t in goal:
                if i == j and (t >= s - 15 and out and out[2] & CAR or t <= s + 15 and back and back[2] & CAR):
                    best = min(best, abs(t - s))
            if out and out[2] & CAR:
                heap.append((length - s, b))
            if back and back[2] & CAR:
                heap.append((s, a))
        for _, j, t in goal:
            a, b, length, *_, out, back, _ = self.roads[j]
            if out and out[2] & CAR:
                ends[a].append(t)
            if back and back[2] & CAR:
                ends[b].append(length / 10 - t)
        heapq.heapify(heap)
        done = set()
        while heap:
            cost, node = heapq.heappop(heap)
            if cost >= min(best, limit):
                break
            if node in done:
                continue
            done.add(node)
            for rest in ends.get(node, ()):
                best = min(best, cost + rest)
            for nxt, length in self.ahead[node]:
                if nxt not in done:
                    heapq.heappush(heap, (cost + length, nxt))
        return best if best < math.inf else None


def main() -> None:
    read = lambda f: json.loads(gzip.decompress((CITY / f).read_bytes()))
    roads, bus = Roads(read("roads/network.json.gz")), read("bus/network.json.gz")
    legs = Counter((a, b) for r in bus["routes"] for way in r["stops"] for a, b in zip(way, way[1:]) if a != b)
    places = bus["places"]
    near = {p: roads.near(xy(*places[p][1:])) for p in {p for leg in legs for p in leg} if "虛擬" not in places[p][0]}
    legs = {leg: n for leg, n in legs.items() if leg[0] in near and leg[1] in near}
    off = [p for p, found in near.items() if not found]
    gaps, detours = [], []
    for (a, b), n in legs.items():
        straight = math.dist(xy(*places[a][1:]), xy(*places[b][1:]))
        length = roads.drive(near[a], near[b], 3 * straight + 1500) if near[a] and near[b] else None
        if length is None:
            gaps.append((n, a, b, round(straight)))
        else:
            detours.append((length - straight, length, straight, n, a, b))
    total = len(legs)
    share = lambda f: sum(map(f, detours)) / total
    name = lambda a, b: f"{places[a][0]} → {places[b][0]}"
    print(f"stops {len(near)}, further than {CELL} m from any road: {len(off)}")
    print(f"legs {total}, no way within three times the distance and 1.5 km: {len(gaps)} ({len(gaps) / total:.1%})")
    print(f"longer than the straight line by at most 100 m: {share(lambda d: d[0] <= 100):.1%}, 300 m: {share(lambda d: d[0] <= 300):.1%}")
    print(f"at most 1.5 times the straight line and 200 m: {share(lambda d: d[1] <= 1.5 * d[2] + 200):.1%}")
    if "-v" in sys.argv:
        for n, a, b, d in sorted(gaps, reverse=True)[:40]:
            print("gap", n, name(a, b), d, places[a][1:], places[b][1:])
        for extra, length, straight, n, a, b in sorted(detours, key=lambda d: -d[0] * d[3])[:30]:
            print("detour", n, name(a, b), round(straight), round(length), places[a][1:], places[b][1:])


if __name__ == "__main__":
    main()
