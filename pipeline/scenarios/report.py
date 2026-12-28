"""Puts the runs of `city-cli day --scenarios` together: the average of the seeds, how far they agree,
and whether a run with more people agrees too. Standard library only.

    python3 pipeline/scenarios/report.py FINE_DIR SEED_DIR SEED_DIR ...     FINE_DIR may lack scenarios
    python3 pipeline/scenarios/report.py web OUT_DIR     what the page shows, from the committed results
    python3 pipeline/scenarios/report.py table           the table of docs/VALIDATION.md
    python3 pipeline/scenarios/report.py check           are the committed results of these scenarios?

Writes data/results/scenarios.json, and data/results/cities/ID.json.gz with people to show on the map.
"""
import functools
import gzip
import json
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RESULTS = ROOT / "data" / "results"
# A district needs this many journeys a day before it is named. About 100 sampled ones at 1%.
ENOUGH = 10_000
# Changes smaller than this, in minutes per journey, are not worth a name.
WORTH = 0.1
# SPEC: 15 MB compressed at most to open a scenario.
MOST = 15_000_000
ORDER = ["bl_peak_closure", "taipei_main_closed", "zhongxiao_bridge_closed", "heavy_rain", "bus_307_doubled", "dunhua_bus_lane",
         "work_from_home", "start_an_hour_later", "everybody_drives", "motorcycles_to_transit"]
TRUST = {"僅看方向", "玩具情境"}


def agree(values: list[float]) -> bool:
    """All better or all worse."""
    return bool(values) and (min(values) > 0 or max(values) < 0)


def average(values: list):
    """The same report from several seeds as one. Without a recovery in one seed there is none."""
    first = values[0]
    if any(v is None for v in values):
        return None
    if isinstance(first, dict):
        return {k: average([v[k] for v in values]) for k in first if k != "dots"}
    if isinstance(first, list):
        return [average(list(v)) for v in zip(*values)]
    mean = sum(values) / len(values)
    return round(mean) if all(isinstance(v, int) for v in values) else round(mean, 2)


def rows(names: list[str], main: list, others: list[list]) -> list[dict]:
    """Change per group of people: [journeys, before, after, given up] on average, checked against every seed."""
    out = []
    for i, name in enumerate(names):
        n, before, after, lost = main[i]
        seen = [round(o[i][2] - o[i][1], 2) for o in others]
        change = round(after - before, 2)
        out.append({"name": name, "journeys": n, "before": before, "after": after, "change": change, "given_up": lost,
                    "seeds": [min(seen), max(seen)], "sure": len(seen) > 1 and agree(seen) and n >= ENOUGH})
    return out


def ends(zones: list[dict]) -> tuple[list[dict], list[dict]]:
    """Districts that lose most and that gain most, only where every run says so."""
    sure = [z for z in zones if z["sure"] and abs(z["change"]) >= WORTH]
    worst = sorted((z for z in sure if z["change"] > 0), key=lambda z: -z["change"])[:5]
    best = sorted((z for z in sure if z["change"] < 0), key=lambda z: z["change"])[:5]
    return worst, best


def nobody_lost(x: dict) -> bool:
    total = lambda c: c["trips"] + c["unfinished"] + c["no_way"] + c["called_off"]
    # Averages over days round to one person.
    return abs(total(x["before"]) - total(x["after"])) <= 2


def together(scenario: dict, seeds: list[dict], fine: dict | None = None) -> dict:
    out = {k: scenario[k] for k in ("id", "name", "group", "trust", "notes")}
    if scenario["trust"] not in TRUST:
        raise SystemExit(f"{scenario['id']}: no such label")
    out["responses"] = {}
    for r in scenario["responses"]:
        others = [s["responses"][r] for s in seeds]
        if not all(nobody_lost(o) for o in others):
            raise SystemExit(f"{scenario['id']} {r}: journeys vanished")
        x = average(others)
        finer = fine["responses"].get(r) if fine else None
        seen = [o["difference"] for o in others]
        zones = rows([*seeds[0]["zones"], "外縣市"], x["zones"], [o["zones"] for o in others])
        worst, best = ends(zones)
        out["responses"][r] = {
            **{k: x[k] for k in ("before", "after", "difference", "longer_by_5_percent", "shorter_by_5_percent", "longer_by_60", "recovery_min")},
            "seeds": [min(seen), max(seen)], "sure": len(seen) > 1 and agree([*seen, *([finer["difference"]] if finer else [])]),
            "finer": finer["difference"] if finer else None,
            "zones": zones, "worst": [z["name"] for z in worst], "best": [z["name"] for z in best],
            "ages": rows(seeds[0]["ages"], x["ages"], [o["ages"] for o in others]),
            "kinds": rows(seeds[0]["kinds"], x["kinds"], [o["kinds"] for o in others]),
        }
    return out


@functools.cache
def crowd(demand: Path, close: tuple[str, ...]) -> dict:
    """The metro of that day, train by train: how many could not get on the first one."""
    command = [str(ROOT / "target/release/city-cli"), "metro", str(ROOT / "data/city/metro/network.json"), "--sample", "10", *close]
    with open(demand, "rb") as f:
        found = json.loads(subprocess.run(command, stdin=f, capture_output=True, check=True).stdout)
    return {"riders": found["people"], "left_behind": found["left_behind_people"]}


def closed(event: dict) -> tuple[str, ...]:
    """The metro is closed after people adapted too."""
    if event["type"] not in ("rail_closure", "station_closure"):
        return ()
    return ("--close", event.get("line") or event["station"], event["from"], event["to"])


def scenarios() -> list[dict]:
    found = {s["id"]: s for s in (json.loads(p.read_text("utf-8")) for p in (ROOT / "scenarios").glob("*.json"))}
    if set(found) != set(ORDER):
        raise SystemExit(f"scenarios/ and ORDER differ: {sorted(set(found) ^ set(ORDER))}")
    return [found[i] for i in ORDER]


def build(fine_dir: Path, seed_dirs: list[Path]) -> None:
    load = lambda d, i: json.loads((d / f"{i}.json").read_text("utf-8"))
    (RESULTS / "cities").mkdir(parents=True, exist_ok=True)
    out, about = [], None
    for s in scenarios():
        seeds = [load(d, s["id"]) for d in seed_dirs]
        fine = load(fine_dir, s["id"]) if (fine_dir / f"{s['id']}.json").exists() else None
        each = seeds[0]["each_stands_for"]
        about = {"each_stands_for": each, "seeds": [x["seed"] for x in seeds], "days": seeds[0]["days"], "finer_each_stands_for": 10}
        if fine and fine["each_stands_for"] != about["finer_each_stands_for"]:
            raise SystemExit("the finer run is not of 10%")
        one = together(s, seeds, fine)
        for r, x in one["responses"].items():
            usual = "usual.od.csv" if r == "first_day" else "same.od.csv"
            x["before"]["metro"] = average([crowd(d / usual, ()) for d in seed_dirs])
            x["after"]["metro"] = average([crowd(d / f"{s['id']}.{r}.od.csv", closed(s["event"])) for d in seed_dirs])
        out.append(one)
        # The people on the map are those of the first seed.
        shown = {r: {"dots": seeds[0]["responses"][r]["dots"], "on_the_way": average([x["responses"][r]["on_the_way"] for x in seeds])} for r in s["responses"]}
        text = json.dumps(shown, separators=(",", ":")).encode()
        (RESULTS / "cities" / f"{s['id']}.json.gz").write_bytes(gzip.compress(text, 9, mtime=0))
    lines = ",\n".join(json.dumps(s, ensure_ascii=False) for s in out)
    (RESULTS / "scenarios.json").write_text(f'{{"about": {json.dumps(about)},\n "scenarios": [\n{lines}\n]}}\n', "utf-8")


def signed(v: float) -> str:
    return f"{v:+.1f}".replace("-", "−") if abs(v) >= 0.05 else "0.0"


def table(data: dict) -> str:
    out = ["| 情境 | 標籤 | 結果 | 平均每趟多花（分） | 5 個種子 | 10% 抽樣 | 多花 5 分以上 | 少花 5 分以上 | 準時到 | 沒走完 | 只能走 3 小時以上 |", "|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for s in data["scenarios"]:
        for r, x in s["responses"].items():
            when = {"first_day": "第一天", "adapted": "適應後"}[r]
            late = f"{x['before']['on_time_percent']:.0f}% → {x['after']['on_time_percent']:.0f}%"
            name, low, high = s["name"], *x["seeds"]
            out.append(f"| {name} | {s['trust']} | {when} | {signed(x['difference'])} | {signed(low)} 至 {signed(high)} | {signed(x['finer']) if x['finer'] is not None else '未算'} | {x['longer_by_5_percent']:.1f}% | "
                       f"{x['shorter_by_5_percent']:.1f}% | {late} | {x['after']['unfinished']:,} | {x['before']['no_way']:,} → {x['after']['no_way']:,} |")
    return "\n".join(out)


def problems(data: dict, wanted: list[dict], districts: set[str], sizes: dict[str, int]) -> list[str]:
    """What is wrong with the committed results."""
    out = []
    if len(data["about"]["seeds"]) < 5:
        out.append("fewer than five seeds")
    if [s["id"] for s in data["scenarios"]] != [s["id"] for s in wanted]:
        return [*out, "the results are of other scenarios"]
    for s, w in zip(data["scenarios"], wanted):
        out += [f"{s['id']}: {k} differs from the scenario file" for k in ("name", "group", "trust", "notes") if s[k] != w[k]]
        if list(s["responses"]) != w["responses"]:
            out.append(f"{s['id']}: other responses")
        if sizes.get(s["id"], MOST + 1) > MOST:
            out.append(f"{s['id']}: too large for the page, or missing")
        for r, x in s["responses"].items():
            if not nobody_lost(x):
                out.append(f"{s['id']} {r}: journeys vanished")
            if {z["name"] for z in x["zones"]} != districts | {"外縣市"}:
                out.append(f"{s['id']} {r}: districts differ from the map")
    return out


def check() -> int:
    data = json.loads((RESULTS / "scenarios.json").read_text("utf-8"))
    districts = json.loads((ROOT / "data/city/basemap/districts.json").read_text("utf-8"))["districts"]
    found = problems(data, scenarios(), set(districts), {p.name[:-8]: p.stat().st_size for p in (RESULTS / "cities").glob("*.json.gz")})
    print("\n".join(found) or f"{len(data['scenarios'])} scenarios are consistent")
    return 1 if found else 0


def web(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    shutil.copy(RESULTS / "scenarios.json", out / "index.json")
    shutil.copy(ROOT / "data/city/basemap/districts.json", out / "districts.json")
    for p in (RESULTS / "cities").glob("*.json.gz"):
        (out / p.name[:-3]).write_bytes(gzip.decompress(p.read_bytes()))


if __name__ == "__main__":
    if sys.argv[1:2] == ["web"]:
        web(Path(sys.argv[2]))
    elif sys.argv[1:2] == ["check"]:
        sys.exit(check())
    elif sys.argv[1:2] == ["table"]:
        print(table(json.loads((RESULTS / "scenarios.json").read_text("utf-8"))))
    elif len(sys.argv) > 2:
        build(Path(sys.argv[1]), [Path(p) for p in sys.argv[2:]])
    else:
        raise SystemExit(__doc__)
