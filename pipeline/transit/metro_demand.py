"""Average weekday station-to-station demand, with the Circular line's missing trips filled in.

    python3 pipeline/transit/metro_demand.py     # about a minute; needs data/cache/mrt_od_*_full.csv

Writes to data/city/metro/:
  od_calibration.csv.gz  November 2026, weeks 1 and 3, plus the filled trips (estimated = 1)
  od_validation.csv.gz   weeks 2 and 4 as recorded, nothing filled. Never use it for tuning.
  fill_report.json       how large the fill is and how well the method does where the truth is known

Hours are the hour of leaving the station (A1). A service day runs from 05 to 25: hours 24 and
25 are 00 and 01 of the next calendar day.
"""
import csv
import datetime
import gzip
import io
import json
import math
from collections import defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / "data" / "cache"
OUT = ROOT / "data" / "city" / "metro"

CIRCULAR = {"Y板橋", "中原", "中和", "十四張", "幸福", "新北產業園區", "新埔民生", "景平", "板新", "橋和", "秀朗橋"}
SHARED = {"大坪林", "景安", "頭前庄"}
SAME = {"BL板橋": "板橋", "G大坪林": "大坪林", "O景安": "景安", "O頭前庄": "頭前庄", "大橋頭站": "大橋頭"}
NEW_SINCE_2023 = {"廣慈/奉天宮"}

Demand = dict[tuple[int, str, str], float]


def weekdays(year: int, month: int, spans: list[tuple[int, int]]) -> list[str]:
    days = [datetime.date(year, month, d) for a, b in spans for d in range(a, b + 1)]
    return [d.isoformat() for d in days if d.weekday() < 5]


CALIBRATION = weekdays(2026, 11, [(2, 6), (16, 20)])
VALIDATION = weekdays(2026, 11, [(9, 13), (23, 27)])
# From the 6th: 3 to 5 April 2023 were holidays.
BASE = weekdays(2023, 4, [(6, 28)])


def average(lines, days: list[str]) -> Demand:
    """Mean riders per service day by (hour, origin, destination)."""
    wanted = {}
    for d in days:
        after = (datetime.date.fromisoformat(d) + datetime.timedelta(1)).isoformat()
        for h in range(5, 24):
            wanted[d, f"{h:02}"] = h
        for h in (0, 1):
            wanted[after, f"{h:02}"] = 24 + h
    total = defaultdict(int)
    reader = csv.reader(lines)
    if next(reader) != ["日期", "時段", "進站", "出站", "人次"]:
        raise ValueError("unexpected columns")
    for day, hour, a, b, n in reader:
        if n != "0" and (day, hour) in wanted:
            total[wanted[day, hour], SAME.get(a, a), SAME.get(b, b)] += int(n)
    return {k: n / len(days) for k, n in total.items()}


def lost(a: str, b: str) -> bool:
    """Trips the file stopped listing in June 2023: out at a Circular line station, or
    possible on the Circular line alone."""
    return b in CIRCULAR or (a in CIRCULAR and b in SHARED) or (a in SHARED and b in SHARED and a != b)


def growth(now: Demand, base: Demand, stations: set[str], toward: set[str]) -> dict[str, float]:
    """How much the trips from each station to `toward` grew since the base month."""
    new, old = defaultdict(float), defaultdict(float)
    for d, into in ((now, new), (base, old)):
        for (_, a, b), n in d.items():
            if a in stations and b in toward:
                into[a] += n
    return {s: new[s] / old[s] for s in stations}


def fill(now: Demand, base: Demand) -> Demand:
    """The lost trips: base month trips times the growth of the Circular line stations involved."""
    names = {s for _, a, b in base for s in (a, b)}
    ends = CIRCULAR | SHARED
    g = growth(now, base, ends & names, names - ends)
    out = {}
    for (h, a, b), n in base.items():
        if lost(a, b):
            factors = [g[s] for s in (a, b) if s in ends]
            out[h, a, b] = n * math.prod(factors) ** (1 / len(factors))
    return out


def backtest(now: Demand, base: Demand) -> dict:
    """Pretend each ordinary station lost its exits, fill them the same way, compare."""
    names = {s for _, a, b in base for s in (a, b)}
    plain = names - CIRCULAR - SHARED
    g = growth(now, base, plain, plain)
    guess, truth = defaultdict(float), defaultdict(float)
    for (h, a, b), n in base.items():
        if a in plain and b in plain and a != b:
            guess[b, h] += n * g[b]
    for (h, a, b), n in now.items():
        if a in plain and b in plain and a != b:
            truth[b, h] += n
    hourly = sum(abs(guess[k] - truth[k]) for k in guess.keys() | truth.keys()) / sum(truth.values())
    day_guess, day_truth = defaultdict(float), defaultdict(float)
    for (b, _), n in guess.items():
        day_guess[b] += n
    for (b, _), n in truth.items():
        day_truth[b] += n
    errors = sorted(abs(day_guess[b] / day_truth[b] - 1) for b in day_truth)
    return {
        "stations": len(errors),
        "weighted_error_station_hour": round(hourly, 4),
        "median_error_station_day": round(errors[len(errors) // 2], 4),
        "p90_error_station_day": round(errors[int(len(errors) * 0.9)], 4),
    }


def write(path: Path, parts: list[tuple[Demand, int]]) -> None:
    rows = sorted((h, a, b, est, n) for d, est in parts for (h, a, b), n in d.items())
    text = io.StringIO()
    w = csv.writer(text, lineterminator="\n")
    w.writerow(["exit_hour", "origin", "destination", "riders", "estimated"])
    w.writerows((h, a, b, f"{n:.2f}".rstrip("0").rstrip("."), est) for h, a, b, est, n in rows)
    # No timestamp, so the same input gives the same bytes.
    path.write_bytes(gzip.compress(text.getvalue().encode(), 9, mtime=0))


def load(job: tuple[str, list[str]]) -> Demand:
    with open(CACHE / job[0], encoding="utf-8-sig", newline="") as f:
        return average(f, job[1])


def main() -> None:
    jobs = [("mrt_od_202611_full.csv", CALIBRATION), ("mrt_od_202611_full.csv", VALIDATION), ("mrt_od_202304_full.csv", BASE)]
    with ProcessPoolExecutor(3) as pool:
        now, held_out, base = pool.map(load, jobs)
    still = sum(n for (_, a, b), n in now.items() if lost(a, b))
    if still:
        raise ValueError(f"{still} riders a day on pairs that should be missing: the file has changed")
    extra = fill(now, base)
    OUT.mkdir(parents=True, exist_ok=True)
    write(OUT / "od_calibration.csv.gz", [(now, 0), (extra, 1)])
    write(OUT / "od_validation.csv.gz", [(held_out, 0)])
    names = {s for _, a, b in base for s in (a, b)}
    ends = CIRCULAR | SHARED
    report = {
        "calibration_days": CALIBRATION,
        "validation_days": VALIDATION,
        "base_days": BASE,
        "recorded_riders_calibration": round(sum(now.values())),
        "recorded_riders_validation": round(sum(held_out.values())),
        "filled_riders": round(sum(extra.values())),
        "base_riders_on_the_same_pairs": round(sum(n for (_, a, b), n in base.items() if lost(a, b))),
        "growth": {s: round(g, 3) for s, g in sorted(growth(now, base, ends, names - ends).items())},
        "backtest": backtest(now, base),
        "spread_between_calibration_and_validation": round(
            sum(abs(now.get(k, 0) - held_out.get(k, 0)) for k in now.keys() | held_out.keys()) / sum(now.values()), 4
        ),
    }
    (OUT / "fill_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", "utf-8")
    print(json.dumps({k: v for k, v in report.items() if not k.endswith("days")}, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
