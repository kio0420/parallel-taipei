"""Compare MATSim's exit times on the chain with the SPEC 5.1 formula.

    python3 compare.py OUTPUT_DIR/leave.csv

The formula, solved vehicle by vehicle: a car leaves a link at the latest of
(entry + free-flow time), (previous exit + 1 / capacity) and (space on the next link).
"""
import csv
import math
import sys
from collections import defaultdict

LENGTH = [1000, 1000, 500, 500, 1000]
PER_HOUR = [7200, 3600, 3600, 600, 7200]
SPEED, CAR_SPACE, CARS, START = 10, 7.5, 600, 8 * 3600


def reference() -> list[list[float]]:
    """leave[link][car] for the links the cars drive out of (0 to 3)."""
    room = [math.ceil(m / CAR_SPACE) for m in LENGTH]
    leave = [[0.0] * CARS for _ in range(4)]
    for k in range(CARS):
        for i in range(4):
            # Cars start at the downstream end of link 0, as in MATSim.
            t = START + 2 * k if i == 0 else leave[i - 1][k] + LENGTH[i] / SPEED
            if k:
                t = max(t, leave[i][k - 1] + 3600 / PER_HOUR[i])
            if i < 3 and k >= room[i + 1]:
                t = max(t, leave[i + 1][k - room[i + 1]])
            leave[i][k] = t
    return leave


def main(path: str) -> None:
    got = defaultdict(dict)
    with open(path) as f:
        for row in csv.DictReader(f):
            got[int(row["link"][1:])][int(row["vehicle"])] = int(row["time"])
    want = reference()
    for i in range(4):
        order = sorted(got[i].values())
        diff = [a - b for a, b in zip(order, want[i], strict=True)]
        hours = (order[-1] - order[0]) / 3600
        print(f"L{i}: cars {len(order)}, last exit MATSim {order[-1] - START} s, formula {want[i][-1] - START:.0f} s, "
              f"largest gap {max(map(abs, diff)):.0f} s, mean gap {sum(diff) / len(diff):+.1f} s, "
              f"rate {(len(order) - 1) / hours:.0f}/h")


if __name__ == "__main__":
    main(sys.argv[1])
