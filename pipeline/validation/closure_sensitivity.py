"""How much the guesses A23 and A25 to A29 matter when the Blue Line closes from 07:30 to 09:30.

    cargo build --release && python3 pipeline/validation/closure_sensitivity.py

One passenger stands for ten. Prints a Markdown table. Not a validation: there is no real day to compare with.
"""
import gzip
import json
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
METRO = ROOT / "data" / "city" / "metro"
CLOSED = ["--close", "BL", "07:30", "09:30"]
# Name, options of the simulation, options of bus_streets.py.
CASES = [
    ("基準", [], []),
    ("每車空位 15", ["--bus-room", "15"], []),
    ("每車空位 60", ["--bus-room", "60"], []),
    ("空位不限、上下車 0 秒", ["--bus-room", "100000", "--per-person-s", "0"], []),
    ("上下車每人 0 秒", ["--per-person-s", "0"], []),
    ("上下車每人 5 秒", ["--per-person-s", "5"], []),
    ("多花 5 分就改道", ["--bother-min", "5"], []),
    ("多花 20 分才改道", ["--bother-min", "20"], []),
    ("最多晚到 30 分", ["--extra-min", "30"], []),
    ("最多晚到 90 分", ["--extra-min", "90"], []),
    ("最多等 15 分", ["--patience-min", "15"], []),
    ("最多等 60 分", ["--patience-min", "60"], []),
    ("晚 15 分得知", ["--told-after-min", "15"], []),
    ("晚 30 分得知", ["--told-after-min", "30"], []),
    ("步行每秒 0.9 公尺", [], ["--walk-speed", "0.9"]),
    ("終點休息 15 分", [], ["--rest-s", "900"]),
]


def main() -> None:
    demand = gzip.decompress((METRO / "od_calibration.csv.gz").read_bytes())
    with tempfile.TemporaryDirectory() as tmp:

        def run(case: tuple) -> dict:
            name, options, streets = case
            file = Path(tmp) / f"{CASES.index(case)}.json"
            with file.open("wb") as f:
                subprocess.run([sys.executable, str(ROOT / "pipeline/transit/bus_streets.py"), *streets], stdout=f, check=True)
            command = [str(ROOT / "target/release/city-cli"), "metro", str(METRO / "network.json"), "--sample", "10", *CLOSED]
            done = subprocess.run([*command, "--streets", str(file), *options], input=demand, stdout=subprocess.PIPE, check=True)
            return json.loads(done.stdout)["spoiled"]

        with ThreadPoolExecutor(4) as pool:
            results = list(pool.map(run, CASES))
    print("| 情況 | 受影響 | 只搭捷運 | 用到公車 | 放棄 | 放棄比例 | 到達者中位晚到（分） |\n|---|---:|---:|---:|---:|---:|---:|")
    for (name, *_), r in zip(CASES, results):
        o, n = r["outcome"], r["people"]
        assert r["unaccounted_for"] == 0
        print(f"| {name} | {n:,} | {o['metro']:,} | {o['bus'] + o['bus_and_metro']:,} | {o['gave_up']:,} | {o['gave_up'] / n:.0%} | {r['late_min']['median']} |")


if __name__ == "__main__":
    main()
