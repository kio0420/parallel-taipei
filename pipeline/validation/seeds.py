"""How much do the results depend on the seed and on how many people one citizen stands for?

    python3 pipeline/validation/seeds.py collect RESULTS.json WAYS.json.gz RUN.json...
    python3 pipeline/validation/seeds.py show RESULTS.json

RUN.json is what `city-cli day` prints, for example p10_s3.json for seed 3 at one in ten, and
p10_s3_close.json for the same with a closed road. RUN.rt.json beside it holds its --road-times.
`collect` keeps the few numbers that matter, `show` prints Markdown tables.
"""
import gzip
import json
import re
import sys
from pathlib import Path

import bus_speeds

# Name, digits. The order of the table.
MEASURES = {
    "minutes": ("平均開車或騎車分鐘", 1),
    "minutes_when_empty": ("空路分鐘", 1),
    "vehicles_10k": ("上路車輛（萬趟）", 1),
    "car_percent": ("汽車駕駛（%）", 1),
    "motorcycle_percent": ("機車騎士（%）", 1),
    "transit_percent": ("大眾運輸（%）", 1),
    "walk_percent": ("步行（%）", 1),
    "metro_10k": ("捷運人次（萬，含環狀線）", 1),
    "bikes_10k": ("臺北 YouBike 借出（萬）", 1),
    "no_bike_percent": ("借不到 YouBike（%）", 0),
    "commute_misplaced_percent": ("新北通勤分鐘放錯（%）", 1),
    "am_kmh": ("公車路徑車速，早上", 1),
    "noon_kmh": ("公車路徑車速，中午", 1),
    "pm_kmh": ("公車路徑車速，傍晚", 1),
}
CLOSURE = {"usual": "平常", "first_day": "第一天", "settled": "適應後", "without": "沒有封閉，多過同樣天數"}
# Rounds averaged at the end, as many as `learn` compares.
LAST = 4


def measures(run: dict) -> dict:
    last, each = run["rounds"][-1], run["each_stands_for"]
    walk, _, transit, bus, bike_metro, car, _, motorcycle, _ = last["shares"]
    asked, made = (run["commute_minutes_new_taipei"][k] for k in ("survey", "model"))
    bikes = run["bikes"]
    return {
        "minutes": last["minutes"],
        "minutes_when_empty": last["minutes_when_empty"],
        "vehicles_10k": round(last["drivers"] * each / 10_000, 1),
        "car_percent": car,
        "motorcycle_percent": motorcycle,
        "transit_percent": round(transit + bus + bike_metro, 1),
        "walk_percent": walk,
        "metro_10k": round(run["metro"]["trips"] / 10_000, 1),
        "bikes_10k": round(bikes["from_taipei"] / 10_000, 1),
        "no_bike_percent": round(100 * bikes["no_bike"] / (bikes["no_bike"] + bikes["rides"]), 1),
        "commute_misplaced_percent": round(sum(abs(a - b) for a, b in zip(asked, made)) / 2, 1),
    }


def closure(run: dict) -> dict:
    """More days alone change the minutes too, so a closure is compared with as many days without it."""
    days, same = ([r["minutes"] for r in run[k]] for k in ("rounds_with_closure", "same_rounds_without_closure"))
    if len(days) != len(same):
        sys.exit("not as many days without the closure")
    end = lambda minutes: round(sum(minutes[-LAST:]) / len(minutes[-LAST:]), 2)
    return {"usual": run["rounds"][-1]["minutes"], "first_day": days[0], "settled": end(days), "without": end(same)}


def spread(values: list) -> tuple:
    return sum(values) / len(values), min(values), max(values)


def leg_spread(times: list) -> list:
    """(slowest seed - quickest seed) / mean of a bus leg: the median leg and the one of ten that varies most."""
    ranges = sorted((max(t) - min(t)) / (sum(t) / len(t)) for t in zip(*times))
    return [round(100 * ranges[int(len(ranges) * q)], 1) for q in (0.5, 0.9)]


def collect(out: str, ways: str, *files: str) -> None:
    roads = json.loads(gzip.decompress((bus_speeds.CITY / "roads/network.json.gz").read_bytes()))["roads"]
    number = bus_speeds.link_numbers(roads)
    legs = [l for l in json.loads(gzip.decompress(Path(ways).read_bytes())) if l[2] == "calibration"]
    runs, by_leg = [], {}
    for file in map(Path, files):
        run = json.loads(file.read_text())
        found = re.fullmatch(r"p(\d+)_s(\d+)(_close)?", file.stem)
        if not found or int(found[1]) != run["each_stands_for"]:
            sys.exit(f"{file}: the name does not say what is inside")
        shut = bool(run["rounds_with_closure"])
        if shut != bool(found[3]):
            sys.exit(f"{file}: closed or not?")
        stable = all(r[-1]["stable"] for r in (run["rounds"], run["rounds_with_closure"]) if r)
        row = {"each_stands_for": run["each_stands_for"], "seed": int(found[2]), "closed": shut, "rounds": len(run["rounds"]), "stable": stable}
        if shut:
            row |= closure(run)
        else:
            times = json.loads(file.with_suffix(".rt.json").read_text())
            scores = bus_speeds.score(legs, times, number, roads)
            row |= measures(run) | {f"{w}_kmh": s["kmh_model"] for w, s in scores.items()}
            by_leg.setdefault(row["each_stands_for"], []).append(
                [bus_speeds.modelled(l[3], times["am"], number, roads) for l in legs])
        runs.append(row)
    runs.sort(key=lambda r: (r["closed"], -r["each_stands_for"], r["seed"]))
    legs_vary = {str(k): leg_spread(v) for k, v in by_leg.items() if len(v) > 1}
    text = ",\n  ".join(json.dumps(r) for r in runs)
    Path(out).write_text(f'{{"single_leg_am_range_percent": {json.dumps(legs_vary)},\n "runs": [\n  {text}\n]}}\n')


def table(runs: list, names: dict) -> str:
    groups = sorted({r["each_stands_for"] for r in runs}, reverse=True)
    of = {g: [r for r in runs if r["each_stands_for"] == g] for g in groups}
    lines = ["| | " + " | ".join(f"{100 / g:g}%（{len(of[g])} 個種子）" for g in groups) + " |", "|---|" + "---:|" * len(groups)]
    for key, (name, digits) in names.items():
        cells = []
        for g in groups:
            mean, low, high = spread([r[key] for r in of[g]])
            cells.append(f"{mean:.{digits}f}" + (f"（{low:.{digits}f}–{high:.{digits}f}）" if len(of[g]) > 1 else ""))
        lines.append(f"| {name} | " + " | ".join(cells) + " |")
    return "\n".join(lines)


def show(file: str) -> None:
    data = json.loads(Path(file).read_text())
    usual, closed = ([r for r in data["runs"] if r["closed"] == c] for c in (False, True))
    print("平均（最小–最大）\n\n" + table(usual, MEASURES))
    print("\n單一路段早上時間，換種子的全距（中位、90 百分位，%）：", data["single_leg_am_range_percent"])
    if closed:
        for r in closed:
            r |= {"more_first": r["first_day"] - r["usual"], "more_settled": r["settled"] - r["without"]}
        extra = {"more_first": ("第一天多", 1), "more_settled": ("適應後多（對照同樣天數）", 1)}
        print("\n" + table(closed, {k: (n, 1) for k, n in CLOSURE.items()} | extra))
    if not all(r["stable"] for r in data["runs"]):
        print("\n沒有穩定的：", [(r["each_stands_for"], r["seed"], r["closed"]) for r in data["runs"] if not r["stable"]])


if __name__ == "__main__":
    {"collect": collect, "show": show}[sys.argv[1]](*sys.argv[2:])
