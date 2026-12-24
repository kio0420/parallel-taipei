"""Do the made-up commutes run between the same districts as real morning metro trips?

    python3 pipeline/validation/commute_vs_metro.py

Metro trips were not used to choose destinations. They cannot match exactly: the metro serves
some pairs of districts better than others, and not every morning trip is a commute.
"""
import csv
import gzip
import json
import math
import random
from collections import Counter
from pathlib import Path

CITY = Path(__file__).resolve().parents[2] / "data" / "city"
HOURS = {"7", "8", "9"}


def correlation(a: list[float], b: list[float]) -> float:
    ma, mb = sum(a) / len(a), sum(b) / len(b)
    return sum((x - ma) * (y - mb) for x, y in zip(a, b)) / math.sqrt(sum((x - ma) ** 2 for x in a) * sum((y - mb) ** 2 for y in b))


def main() -> None:
    town = json.loads(gzip.decompress((CITY / "population/zones.json.gz").read_bytes()))
    points = json.loads(gzip.decompress((CITY / "roads/network.json.gz").read_bytes()))["points"]
    zones, km = town["zones"], town["distance_m"]
    pick = random.Random(1)
    homes = [(points[p][0], points[p][1], z) for z, zone in enumerate(zones) for v in zone["villages"] for p in pick.sample(v[1], min(len(v[1]), 25))]
    stations = json.loads((CITY / "metro/network.json").read_text("utf-8"))["stations"]
    of = {}
    for name, s in stations.items():
        x, y = s["lon"], s["lat"]
        of[name] = min(homes, key=lambda h: (h[0] - x) ** 2 * 0.83 + (h[1] - y) ** 2)[2]
    metro = Counter()
    with gzip.open(CITY / "metro/od_validation.csv.gz", "rt", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["exit_hour"] in HOURS:
                metro[of[r["origin"]], of[r["destination"]]] += float(r["riders"])
    served = sorted(set(of.values()))
    pairs = [(a, b) for a in served for b in served if a != b]
    made = {(a, b): zones[a]["work_to"][b] + sum(t[b] for t in zones[a]["school_to"][2:]) for a, b in pairs}
    # The same people spread by jobs alone, for comparison.
    jobs = [sum(z["work_to"][b] for z in zones) for b in range(len(zones))]
    blind = {(a, b): sum(zones[a]["workers"]) * jobs[b] for a, b in pairs}
    print(f"{len(served)} districts with stations, {len(pairs)} pairs, {sum(metro[p] for p in pairs):.0f} metro trips between them from 7 to 10")
    for name, flow in (("made", made), ("by jobs alone", blind)):
        total, real = sum(flow.values()), sum(metro[p] for p in pairs)
        a, b = [flow[p] / total for p in pairs], [metro[p] / real for p in pairs]
        big = [i for i, v in enumerate(b) if v > 0.0005]
        print(f"{name}: correlation {correlation(a, b):.2f}, of logs {correlation([math.log(a[i] + 1e-6) for i in big], [math.log(b[i]) for i in big]):.2f}, "
              f"trips in the right pair {sum(min(x, y) for x, y in zip(a, b)):.0%}, mean {sum(flow[p] * km[p[0]][p[1]] for p in pairs) / total / 1000:.1f} km "
              f"(metro {sum(metro[p] * km[p[0]][p[1]] for p in pairs) / real / 1000:.1f})")
    total, real = sum(made.values()), sum(metro[p] for p in pairs)
    into = lambda flow, all_, z: sum(v for (a, b), v in flow.items() if b == z and a != b and (a, b) in made) / all_
    print("destination | made | metro")
    for z in sorted(served, key=lambda z: -into(metro, real, z))[:14]:
        print(f"{zones[z]['name']} | {into(made, total, z):.1%} | {into(metro, real, z):.1%}")


if __name__ == "__main__":
    main()
