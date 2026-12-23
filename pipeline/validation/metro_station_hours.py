"""Compare simulated exits per station and hour with the ridership file (SPEC 7.2, target 15%).

    python3 pipeline/validation/metro_station_hours.py station_hours.csv data/city/metro/od_validation.csv.gz

Circular line stations and the three stations it shares are left out: their exits are estimated.
"""
import csv
import gzip
import json
import sys
from collections import defaultdict

LEFT_OUT = set("Y板橋 中原 中和 十四張 幸福 新北產業園區 新埔民生 景平 板新 橋和 秀朗橋 大坪林 景安 頭前庄".split())


def weighted_error(simulated: dict, observed: dict) -> float:
    keys = simulated.keys() | observed.keys()
    return sum(abs(simulated.get(k, 0) - observed.get(k, 0)) for k in keys) / sum(observed.values())


def main(simulated_file: str, observed_file: str, *json_file: str) -> None:
    observed = defaultdict(float)
    with gzip.open(observed_file, "rt", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["estimated"] == "0" and r["destination"] not in LEFT_OUT:
                observed[r["destination"], int(r["exit_hour"])] += float(r["riders"])
    simulated = {}
    with open(simulated_file, encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["station"] not in LEFT_OUT:
                simulated[r["station"], int(r["hour"])] = float(r["left"])
    if json_file:
        flag, path = json_file
        if flag != "--json":
            raise SystemExit("only --json FILE may follow")
        result = {"weighted_error": round(weighted_error(simulated, observed), 4), "stations": len({s for s, _ in observed})}
        with open(path, "w", encoding="utf-8") as f:
            json.dump(result, f)
        return
    print(f"weighted error of exits per station and hour: {weighted_error(simulated, observed):.1%}")
    for h in sorted({h for _, h in observed}):
        a, b = (sum(n for (_, hour), n in d.items() if hour == h) for d in (simulated, observed))
        print(f"{h:02} simulated {a:9.0f} observed {b:9.0f}")


if __name__ == "__main__":
    main(*sys.argv[1:])
