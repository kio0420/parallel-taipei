"""Which aims are met, which are missed, and which nobody can tell (SPEC 7.2 and 7.3).

    python3 pipeline/validation/targets.py table         prints the tables of docs/VALIDATION.md
    python3 pipeline/validation/targets.py check         stops if those tables or the list are out of date
    python3 pipeline/validation/targets.py json OUT      writes what the web page shows

data/results/targets.json holds the numbers. The label is worked out here, so nobody can write
that an aim is met when the number says otherwise.
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MET, MISSED, UNKNOWN = "已檢驗", "未達標", "未驗證"
BEGIN, END = "<!-- targets.py: begin -->", "<!-- targets.py: end -->"


def label(row: dict, aim: dict) -> str:
    """No number, or a number the model was fitted to, proves nothing."""
    if ("missing" in row) == ("value" in row):
        raise SystemExit(f"{row['what']}: needs either a value or why it is missing")
    if "missing" in row or row.get("fitted"):
        return UNKNOWN
    value = row["value"]
    met = value < aim["below"] if "below" in aim else value <= aim["most"] if "most" in aim else value >= aim["least"]
    return MET if met else MISSED


def rows(data: dict) -> list:
    order = [MISSED, UNKNOWN, MET]
    found = []
    for r in data["targets"]:
        aim = data["aims"][r["metric"]]
        found.append({
            "metric": r["metric"], "aim": aim["text"], "what": r["what"], "label": label(r, aim),
            "result": f"{r['value']}{aim['unit']}" if "value" in r else "沒有資料", "why": r.get("missing") or r["note"],
        })
    return sorted(found, key=lambda r: order.index(r["label"]))


def tables(data: dict) -> str:
    lines = ["| 指標 | 目標 | 比的是什麼 | 結果 | 標籤 | 說明 |", "|---|---|---|---|---|---|"]
    for r in rows(data):
        lines.append(f"| {r['metric']} | {r['aim']} | {r['what']} | {r['result']} | **{r['label']}** | {r['why']} |")
    lines += ["", "**其他和實際不符、或沒有做到的事**", "", "| 項目 | 模型 | 實際或目標 | 說明 |", "|---|---|---|---|"]
    return "\n".join(lines + [f"| {o['what']} | {o['model']} | {o['real']} | {o['note']} |" for o in data["others"]])


def problems(data: dict, spec: str, validation: str) -> list:
    """Every aim of SPEC 7.2 is in the list with the same words, and the document shows this list."""
    found = []
    part = spec.split("### 7.2")[1].split("### 7.3")[0]
    aims = dict(re.findall(r"^\| (?!指標|---)(.+?) \| (.+?) \|$", part, re.M))
    if aims != {k: a["text"] for k, a in data["aims"].items()}:
        found.append("the aims are not those of SPEC 7.2")
    for k, a in data["aims"].items():
        number = next(a[w] for w in ("below", "most", "least") if w in a)
        if not re.search(rf"(?<!\d){number}(?!\d)", a["text"]):
            found.append(f"{k}: {number} is not in the words of the aim")
    found += [f"nothing about {k}" for k in aims if not any(r["metric"] == k for r in data["targets"])]
    headings = set(re.findall(r"^#+ (.+)$", validation, re.M))
    found += [f"{r['what']}: no section {r['section']}" for r in data["targets"] + data["others"] if r["section"] not in headings]
    if tables(data) != validation.partition(BEGIN)[2].partition(END)[0].strip():
        found.append("docs/VALIDATION.md does not show the list; run `targets.py table`")
    return found


def main(what: str, *out: str) -> None:
    data = json.loads((ROOT / "data/results/targets.json").read_text(encoding="utf-8"))
    if what == "table":
        print(tables(data))
    elif what == "json":
        Path(out[0]).write_text(json.dumps({"targets": rows(data), "others": data["others"]}, ensure_ascii=False), encoding="utf-8")
    elif what == "check":
        wrong = problems(data, (ROOT / "SPEC.md").read_text(encoding="utf-8"), (ROOT / "docs/VALIDATION.md").read_text(encoding="utf-8"))
        if wrong:
            sys.exit("\n".join(wrong))
        print("targets are up to date")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(*sys.argv[1:])
