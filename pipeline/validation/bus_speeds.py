"""Do the simulated roads take as long as real buses need between their stops?

    python3 pipeline/validation/bus_speeds.py WAYS.json.gz ROAD_TIMES.json [--validate]

WAYS comes from bus_ways.py, ROAD_TIMES from `city-cli day --road-times`. A bus also has to pull out
and stop again, which a car does not: STOP_S for every leg. Without --validate only the calibration
legs are read, so that nobody looks at the others by accident.
"""
import gzip
import json
import sys
from pathlib import Path

from bus_on_roads import CITY

STOP_S = 10
WINDOWS = ("am", "noon", "pm")


def link_numbers(roads: list) -> dict:
    """(road, forward) to the place in the simulator's list: every open direction in turn."""
    out = {}
    for i, road in enumerate(roads):
        for forward in (1, 0):
            if road[7 - forward]:
                out[i, forward] = len(out)
    return out


def modelled(steps: list, times: list, number: dict, roads: list) -> float:
    return sum(times[number[i, f]] / 1000 * min(1, m / (roads[i][2] / 10)) for i, f, m in steps) + STOP_S


def score(legs: list, times: dict, number: dict, roads: list) -> dict:
    out = {}
    for w in WINDOWS:
        pairs = [(modelled(l[3], times[w], number, roads), l[4][w], sum(s[2] for s in l[3])) for l in legs if w in l[4]]
        errors = sorted(abs(a - b) / b for a, b, _ in pairs)
        model, real, metres = map(sum, zip(*pairs))
        out[w] = {
            "legs": len(pairs),
            "median_error": round(errors[len(errors) // 2], 3),
            "total_model_over_real": round(model / real, 3),
            "kmh_real": round(3.6 * metres / real, 1),
            "kmh_model": round(3.6 * metres / model, 1),
        }
    return out


def main(ways: str, times: str, *more: str) -> None:
    roads = json.loads(gzip.decompress((CITY / "roads/network.json.gz").read_bytes()))["roads"]
    legs, times = json.loads(gzip.decompress(Path(ways).read_bytes())), json.loads(Path(times).read_text())
    group = "validation" if "--validate" in more else "calibration"
    number = link_numbers(roads)
    if len(number) != len(times["am"]):
        sys.exit("the road times belong to another network")
    print(group)
    for w, row in score([l for l in legs if l[2] == group], times, number, roads).items():
        print(w, row)


if __name__ == "__main__":
    main(*sys.argv[1:])
