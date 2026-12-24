"""Compares metro trips of the synthetic people with the ticket gates. The gate counts of these two
weeks were used for nothing else.

    city-cli day ZONES.json ROADS.json MODES.json --metro-od OD.csv
    python3 pipeline/validation/modes_vs_metro.py OD.csv
"""
import csv
import gzip
import json
import math
import sys
from collections import Counter
from pathlib import Path

METRO = Path(__file__).resolve().parents[2] / "data" / "city" / "metro"


def correlation(pairs: list[tuple[float, float]]) -> float:
    mx, my = (sum(p[i] for p in pairs) / len(pairs) for i in (0, 1))
    top = sum((x - mx) * (y - my) for x, y in pairs)
    return top / math.sqrt(sum((x - mx) ** 2 for x, _ in pairs) * sum((y - my) ** 2 for _, y in pairs))


def together(a: Counter, b: Counter) -> float:
    """Percent of trips in the right place once both have the same total."""
    ta, tb = sum(a.values()), sum(b.values())
    return 100 * sum(min(a[k] / ta, b[k] / tb) for k in a.keys() & b.keys())


def compare(made: Counter, real: Counter, where: dict) -> dict:
    keys = made.keys() | real.keys()
    stations = lambda c, i: sum((Counter({k[i]: n}) for k, n in c.items()), Counter())
    km = lambda c: sum(n * math.hypot((where[a]["lon"] - where[b]["lon"]) * 100.9, (where[a]["lat"] - where[b]["lat"]) * 110.9)
                       for (a, b), n in c.items()) / sum(c.values())
    ma, ra = stations(made, 0), stations(real, 0)
    share = lambda c: {k: n / sum(c.values()) for k, n in c.items()}
    sm, sr = share(ma), share(ra)
    off = sorted(sm.keys() | sr.keys(), key=lambda k: sm.get(k, 0) - sr.get(k, 0))
    return {
        "trips": [round(sum(made.values())), round(sum(real.values()))],
        "mean_straight_km": [round(km(made), 1), round(km(real), 1)],
        "entries_correlation": round(correlation([(ma[k], ra[k]) for k in ma.keys() | ra.keys()]), 2),
        "pairs_correlation": round(correlation([(made[k], real[k]) for k in keys]), 2),
        "pairs_in_the_right_place_percent": round(together(made, real)),
        "stations_in_the_right_place_percent": round(together(ma, ra)),
        "too_few": [f"{k} {100 * sm.get(k, 0):.1f}% / {100 * sr.get(k, 0):.1f}%" for k in off[:5]],
        "too_many": [f"{k} {100 * sm.get(k, 0):.1f}% / {100 * sr.get(k, 0):.1f}%" for k in off[-5:]],
    }


def main() -> None:
    made, real = Counter(), Counter()
    with open(sys.argv[1], encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["origin"] != r["destination"]:
                made[r["origin"], r["destination"]] += int(r["trips"])
    with gzip.open(METRO / "od_validation.csv.gz", "rt", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["origin"] != r["destination"]:
                real[r["origin"], r["destination"]] += float(r["riders"])
    network = json.loads((METRO / "network.json").read_text("utf-8"))
    where = network["stations"]
    # The gate counts leave out the Circular line, so its own stations cannot be compared.
    others = {s for x in network["services"] if x["line"] != "Y" for s in x["stops"]}
    for counts in (made, real):
        for pair in [p for p in counts if not others.issuperset(p)]:
            del counts[pair]
    print(json.dumps(compare(made, real, where), ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
