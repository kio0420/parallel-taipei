"""Spot checks of the road network: main bridges, and lanes against the city's vehicle detectors.

    python3 pipeline/validation/road_checks.py [VD.xml]

VD.xml is `vd_static` in data/manifests/sources.json. It was not used to build the network.
"""
import gzip
import json
import math
import sys
import xml.etree.ElementTree as ElementTree
from collections import Counter, defaultdict
from pathlib import Path

ROADS = Path(__file__).resolve().parents[2] / "data" / "city" / "roads" / "network.json.gz"
BRIDGES = [
    "關渡大橋", "重陽橋", "台北大橋", "忠孝橋", "中興橋", "華江橋", "光復橋", "華翠大橋", "萬板大橋", "永福橋", "中正橋",
    "福和橋", "秀朗大橋", "景美橋", "寶橋", "百齡橋", "大直橋", "民權大橋", "成美橋", "麥帥一橋", "麥帥二橋", "南湖大橋", "成功橋", "社子大橋",
    "淡江大橋", "新海橋", "大漢橋", "浮洲橋", "城林橋", "柑園二橋", "三鶯大橋", "碧潭大橋", "新北大橋",
]
SPEC = "{http://traffic.transportdata.tw/standard/traffic/schema/}"
HEADING = {h: i * 45 for i, h in enumerate(["N", "NE", "E", "SE", "S", "SW", "W", "NW"])}


def xy(lon: float, lat: float) -> tuple[float, float]:
    return lon * 100_900, lat * 110_770


def main() -> None:
    net = json.loads(gzip.decompress(ROADS.read_bytes()))
    names, points = net["names"], [xy(x, y) for x, y, _ in net["points"]]
    found = defaultdict(lambda: [0, 0, 0.0])
    grid = defaultdict(set)
    segments = []
    for a, b, length, kind, name, flags, out, back, shape in net["roads"]:
        text = names[name] if name >= 0 else ""
        if flags & 1:
            for bridge in BRIDGES:
                if bridge in text:
                    ways = [s for s in (out, back) if s]
                    found[bridge][0] |= sum({m for s in ways for m in (1, 2) if s[2] & m})
                    found[bridge][1] += 1
                    found[bridge][2] += length / 10 * len(ways)
        line = [points[a], *(xy(x / 1e5, y / 1e5) for x, y in zip(shape[::2], shape[1::2])), points[b]]
        for (x1, y1), (x2, y2) in zip(line, line[1:]):
            size = math.hypot(x2 - x1, y2 - y1)
            if text and size > 0:
                k = len(segments)
                segments.append((text, x1, y1, x2, y2, out, back))
                for n in range(int(size // 30) + 2):
                    t = min(1.0, n * 30 / size)
                    grid[int((x1 + (x2 - x1) * t) // 60), int((y1 + (y2 - y1) * t) // 60)].add(k)
    print("bridge | pieces | metres of driving direction | cars, motorcycles")
    for bridge in BRIDGES:
        who, pieces, size = found.get(bridge, (0, 0, 0))
        print(f"{bridge} | {pieces} | {size:.0f} | {'yes' if who & 1 else 'NO'}, {'yes' if who & 2 else 'NO'}")
    if len(sys.argv) < 2:
        return
    off, unmatched = Counter(), 0
    for vd in ElementTree.parse(sys.argv[1]).iter(SPEC + "VD"):
        p = xy(float(vd.findtext(SPEC + "PositionLon")), float(vd.findtext(SPEC + "PositionLat")))
        road = vd.findtext(SPEC + "RoadName")
        cx, cy = int(p[0] // 60), int(p[1] // 60)
        near = {k for dx in (-1, 0, 1) for dy in (-1, 0, 1) for k in grid.get((cx + dx, cy + dy), ())}
        for link in vd.iter(SPEC + "DetectionLink"):
            way, lanes = link.findtext(SPEC + "RoadDirection"), int(link.findtext(SPEC + "ActualLaneNum"))
            best = None
            for k in near:
                text, x1, y1, x2, y2, out, back = segments[k]
                if text != road or way not in HEADING:
                    continue
                dx, dy = x2 - x1, y2 - y1
                t = max(0.0, min(1.0, ((p[0] - x1) * dx + (p[1] - y1) * dy) / (dx * dx + dy * dy)))
                d = math.hypot(p[0] - x1 - t * dx, p[1] - y1 - t * dy)
                course = math.degrees(math.atan2(dx, dy))
                for side, turn in ((out, 0), (back, 180)):
                    if side and d < 60 and abs((course + turn - HEADING[way] + 180) % 360 - 180) <= 50 and (best is None or d < best[0]):
                        best = (d, side[0])
            if best:
                off[best[1] - lanes] += 1
            else:
                unmatched += 1
    n = sum(off.values())
    print(f"detector directions matched {n}, not matched {unmatched}")
    print(f"same number of lanes {off[0] / n:.0%}, at most one off {(off[-1] + off[0] + off[1]) / n:.0%}, mean difference {sum(k * v for k, v in off.items()) / n:+.2f}")
    print(sorted(off.items()))


if __name__ == "__main__":
    main()
