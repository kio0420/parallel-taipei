"""Holds the quick guess of a new bus (crates/city-lite) against the full model. Standard library only.

    python3 pipeline/lite/against_full.py collect TOWN QUICK TRY_DIR SCENARIO_DIR    TOWN is what `day --lite` wrote;
                                     QUICK is what `city-cli lite` printed; TRY_DIR has what `day --try` wrote
    python3 pipeline/lite/against_full.py table         the table of docs/VALIDATION.md
    python3 pipeline/lite/against_full.py check         do the committed files belong together?
    python3 pipeline/lite/against_full.py web FILE      what the page needs besides the town

Writes data/results/lite.json, data/city/lite/town.bin.gz and names.json. The made-up lines are only
for this comparison. The first half may be used to find faults; the range comes from the others.
"""
import gzip
import hashlib
import json
import math
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RESULT = ROOT / "data" / "results" / "lite.json"
TOWN = ROOT / "data" / "city" / "lite" / "town.bin.gz"
NAMES = ROOT / "data" / "city" / "lite" / "names.json"
EXAMPLE = ROOT / "data" / "city" / "lite" / "example.json"
# SPEC: 15 MB compressed at most to begin with.
MOST = 15_000_000
FEWEST = 8


def bounds(ratios: list[float]) -> tuple[float, float]:
    """The lowest and highest ratio of full to quick, rounded outwards to tenths."""
    return math.floor(min(ratios) * 10 + 1e-9) / 10, math.ceil(max(ratios) * 10 - 1e-9) / 10


def merge(quick: list[dict], full: dict[str, dict], held: set[str]) -> list[dict]:
    out = []
    for q in quick:
        f = full[q["id"]]
        out.append({
            "id": q["id"], "held_out": q["id"] in held, "stops": q["stops"], "headway_min": q["headway_min"],
            "km": round(q["metres"][0] / 1000, 1), "covered_percent": q["covered_percent"],
            "quick": round(q["riders"]), "full": round(f["riders"]), "ratio": round(f["riders"] / q["riders"], 2),
            "vehicles_quick": round(q["instead"][0]), "vehicles_full": round(f["fewer_by_vehicle"]),
        })
    return out


def spread(lines: list[dict]) -> dict:
    held = [x["ratio"] for x in lines if x["held_out"]]
    low, high = bounds(held)
    return {"low": low, "high": high, "lines": len(held)}


def collect(town: Path, quick: Path, tried: Path, scenarios: Path) -> None:
    raw = town.read_bytes()
    about = json.loads(Path(f"{town}.json").read_text("utf-8"))
    TOWN.parent.mkdir(parents=True, exist_ok=True)
    TOWN.write_bytes(gzip.compress(raw, 9, mtime=0))
    NAMES.write_text(json.dumps({k: about.pop(k) for k in ("routes", "stations", "at", "lines")}, ensure_ascii=False, separators=(",", ":")) + "\n", "utf-8")
    found = [json.loads(line) for line in quick.read_text("utf-8").splitlines()]
    ids = sorted(x["id"] for x in found)
    full = {i: json.loads((tried / f"{i}.try.json").read_text("utf-8")) for i in ids}
    lines = merge(found, full, set(ids[len(ids) // 2:]))
    where = {i: json.loads((scenarios / f"{i}.json").read_text("utf-8"))["event"]["stops"] for i in ids}
    rows = ",\n".join(json.dumps({**x, "ends": [where[x["id"]][0], where[x["id"]][-1]]}) for x in lines)
    head = json.dumps({"town": {**about, "sha256": hashlib.sha256(raw).hexdigest()}, "range": spread(lines)}, ensure_ascii=False)
    RESULT.write_text(f'{head[:-1]},\n "lines": [\n{rows}\n]}}\n', "utf-8")


def table(data: dict) -> str:
    out = ["| 測試路線 | 用途 | 站數 | 公里 | 班距 | 重疊 | 快速估計 | 精細版 | 精細版÷快速 | 少開車（快速） | 少開車（精細） |", "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for x in data["lines"]:
        use = "檢驗" if x["held_out"] else "除錯"
        out.append(f"| {x['id'][-2:]} | {use} | {x['stops']} | {x['km']} | {x['headway_min']} 分 | {x['covered_percent']}% | {x['quick']:,} | {x['full']:,} | {x['ratio']:.2f} | {x['vehicles_quick']:,} | {x['vehicles_full']:,} |")
    return "\n".join(out)


def problems(data: dict, raw: bytes, size: int) -> list[str]:
    out = []
    if hashlib.sha256(raw).hexdigest() != data["town"]["sha256"]:
        out.append("the comparison is of another town file")
    if data["range"] != spread(data["lines"]):
        out.append("the range is not that of the lines held out")
    if data["range"]["lines"] < FEWEST:
        out.append(f"fewer than {FEWEST} lines held out")
    if not 300 <= data["town"]["zones"] <= 500:
        out.append("SPEC asks for 300 to 500 zones")
    if size > MOST:
        out.append("the town is too large to load")
    return out


def main(args: list[str]) -> None:
    if args[:1] == ["collect"] and len(args) == 5:
        return collect(*map(Path, args[1:]))
    data = json.loads(RESULT.read_text("utf-8"))
    match args:
        case ["table"]:
            print(table(data))
        case ["check"]:
            wrong = problems(data, gzip.decompress(TOWN.read_bytes()), TOWN.stat().st_size)
            if wrong:
                raise SystemExit("\n".join(wrong))
            print(f"{len(data['lines'])} lines compared, range {data['range']['low']} to {data['range']['high']}")
        case ["web", path]:
            about = {**json.loads(NAMES.read_text("utf-8")), "range": data["range"], "example": json.loads(EXAMPLE.read_text("utf-8"))}
            Path(path).write_text(json.dumps(about, ensure_ascii=False, separators=(",", ":")), "utf-8")
        case _:
            raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
