"""Checks on a sample of the Taipei Metro station-to-station file. Standard library only.

    python3 pipeline/inventory/mrt_od.py data/cache/mrt_od_202611.csv
"""
import csv
import sys
from collections import Counter
from collections.abc import Iterable

COLUMNS = ["日期", "時段", "進站", "出站", "人次"]


def read(lines: Iterable[str]) -> list[tuple[str, str, str, str, int]]:
    reader = csv.reader(lines)
    head = next(reader)
    if head != COLUMNS:
        raise ValueError(f"unexpected columns: {head}")
    return [(d, h, a, b, int(n)) for d, h, a, b, n in reader]


def summarise(rows: list[tuple[str, str, str, str, int]]) -> dict:
    entries, exits = {r[2] for r in rows}, {r[3] for r in rows}
    keys = Counter(r[:4] for r in rows)
    riders = Counter()
    for r in rows:
        riders[r[0]] += r[4]
    return {
        "entry_stations": len(entries),
        "exit_stations": len(exits),
        "entry_only": sorted(entries - exits),
        "exit_only": sorted(exits - entries),
        "hours": sorted({r[1] for r in rows}),
        "duplicates": sum(n - 1 for n in keys.values()),
        "riders_by_date": dict(riders),
    }


def main(path: str) -> None:
    with open(path, encoding="utf-8-sig", newline="") as f:
        lines = f.read().split("\n")
    # A range download starts at the header and stops in the middle of a line.
    for key, value in summarise(read(lines[:-1])).items():
        print(f"{key}: {value}")


if __name__ == "__main__":
    main(sys.argv[1])
