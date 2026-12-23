"""Taipei Metro network from the operator's open data. Standard library only.

    python3 pipeline/transit/metro_network.py    # data/cache/metro_*.csv -> data/city/metro/network.json

Values that are not in the data carry "source": "assumed" and are listed in docs/ASSUMPTIONS.md.
"""
import csv
import json
import re
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / "data" / "cache"
OUT = ROOT / "data" / "city" / "metro" / "network.json"

LINES = {"BR": "文湖線", "R": "淡水信義線", "G": "松山新店線", "O": "中和新蘆線", "BL": "板南線", "Y": "環狀線"}
# The headway file names services by a code only. Matched by extent and running hours (A10).
SERVICES = {
    "淡水-廣慈/奉天宮": "R-1",
    "北投-大安": "R-2",
    "北投-新北投": "R-3",
    "松山-新店": "G-1",
    "松山-台電大樓": "G-2",
    "七張-小碧潭": "G-3",
    "南勢角-蘆洲": "O-1",
    "南勢角-迴龍": "O-2",
    "南港展覽館-頂埔": "BL-1",
    "南港展覽館-亞東醫院": "BL-2",
    "動物園-南港展覽館": "BR-1",
    "新北產業園區-大坪林": "Y-1",
}
# Not in the headway file: what New Taipei Metro told the press in December 2024 (A9).
CIRCULAR = [(360, 420, 8, 10), (420, 540, 5, 7), (540, 1020, 8, 10), (1020, 1170, 5, 7), (1170, 1440, 8, 10)]
# Two stations called 板橋, 11 minutes apart on foot; the ridership file tells them apart too.
CIRCULAR_NAMES = {"板橋": "Y板橋"}
PASSAGES = [("板橋", "Y板橋"), ("新埔", "新埔民生")]
ASSUMED_TRANSFER_MIN = 3
# People per train, from a training deck of the city's metro construction agency (December 2024).
CAPACITY = {"BR": 488, "Y": 650}
HEAVY_CAPACITY = 2220
# Three-car shuttles from their own platforms. The deck names 3 cars for Xiaobitan only (A13).
SHUTTLES = {"R-3", "G-3"}
# The Wenhu line carried about 13,000 people an hour past Zhongxiao Fuxing in the 2023 morning peak.
# Trains of 488 can only do that at the short end of the published 2 to 4 minutes (A16).
SHORTEST_IN_PEAK = {"BR-1"}
PEAKS = {420, 1020}
# Short turns run halfway between the trains of the full-length service (A15).
FOLLOWS = {"R-2": "R-1", "G-2": "G-1", "O-2": "O-1", "BL-2": "BL-1"}

SPAN = re.compile(r"\{\d,'(\d\d):(\d\d)','(\d\d):(\d\d)',(\d+),(\d+)\}")


def station_name(raw: str) -> str:
    """'捷運永春站' and '永春站出口2' -> '永春'; 台北車站 keeps its 站."""
    name = re.sub(r"出口.*$", "", raw.strip().removeprefix("捷運"))
    name = re.sub(r"M\d+$", "", name)
    return name if name == "台北車站" else name.removesuffix("站")


def read(name: str) -> list[dict[str, str]]:
    raw = (CACHE / name).read_bytes()
    try:
        text = raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = raw.decode("cp950")
    return list(csv.DictReader(text.splitlines()))


def spans(text: str) -> list[dict[str, int]]:
    """Minutes after midnight, with the shortest and longest headway. No train: left out."""
    out = []
    for h1, m1, h2, m2, low, high in SPAN.findall(text):
        start, end = int(h1) * 60 + int(m1), int(h2) * 60 + int(m2) or 1440
        if int(high):
            out.append({"from_min": start, "to_min": end, "low_min": int(low), "high_min": int(high)})
    return out


def patterns(s2s: list[list[str]], headways: dict[str, list[dict]]) -> list[dict]:
    """One entry per service pattern, in the direction the file lists it."""
    rows = defaultdict(list)
    for r in s2s:
        rows[r[1]].append(r)
    for code in SHORTEST_IN_PEAK & headways.keys():
        for band in headways[code]:
            if band["from_min"] in PEAKS:
                band["high_min"] = band["low_min"]
    out = []
    for name, legs in rows.items():
        code = SERVICES[name]
        line = code.split("-")[0]
        fix = CIRCULAR_NAMES if line == "Y" else {}
        ends = [(station_name(r[2]), station_name(r[3])) for r in legs]
        for i, (r, (a, _)) in enumerate(zip(legs, ends)):
            if int(r[5]) != i + 1 or (i and ends[i - 1][1] != a):
                raise ValueError(f"{name}: stations are not one chain at {a}")
        stops = [ends[0][0]] + [b for _, b in ends]
        known = code in headways
        out.append(
            {
                "id": code,
                "line": line,
                "platform": code if code in SHUTTLES else line,
                "follows": FOLLOWS.get(code),
                "capacity": HEAVY_CAPACITY // 2 if code in SHUTTLES else CAPACITY.get(line, HEAVY_CAPACITY),
                "stops": [fix.get(s, s) for s in stops],
                "run_s": [int(r[4]) for r in legs],
                # The file gives the stop at the station a leg starts from.
                "dwell_s": [0] + [int(r[6]) for r in legs[1:]] + [0],
                "weekday": headways[code] if known else [dict(zip(("from_min", "to_min", "low_min", "high_min"), c)) for c in CIRCULAR],
                "headway_source": "data.gov.tw 131736" if known else "assumed",
            }
        )
    return out


def transfers(services: list[dict], minutes: dict[str, int]) -> list[dict]:
    lines = defaultdict(set)
    for p in services:
        for s in p["stops"]:
            lines[s].add(p["line"])
    pairs = [(s, s) for s in sorted(lines) if len(lines[s]) > 1] + PASSAGES
    # Branches of the same line change at these stations.
    pairs += [(s, s) for s in ("北投", "七張", "大橋頭")]
    out = []
    for a, b in pairs:
        known = minutes.get(a)
        out.append({"from": a, "to": b, "minutes": known or ASSUMED_TRANSFER_MIN, "source": "data.gov.tw 128417" if known else "assumed"})
    return out


def build() -> dict:
    headways = {}
    for r in read("metro_headways.csv"):
        if "平日" in r["ServiceDays"]:
            headways[r["RouteID"].strip("'")] = spans(r["Headways"])
    raw = (CACHE / "metro_s2s.csv").read_bytes().decode("cp950").splitlines()
    services = patterns(list(csv.reader(raw))[1:], headways)
    points = defaultdict(list)
    for r in read("metro_exits.csv"):
        points[station_name(r["出入口名稱"])].append((float(r["經度"]), float(r["緯度"])))
    stations = {}
    for p in services:
        for s in p["stops"]:
            spot = points[s.removeprefix("Y")]
            stations[s] = {
                "name": s.removeprefix("Y"),
                "lon": round(sum(x for x, _ in spot) / len(spot), 6),
                "lat": round(sum(y for _, y in spot) / len(spot), 6),
            }
    minutes = {station_name(r["station"]): int(r["Time"]) for r in read("metro_transfers.csv")}
    return {"lines": LINES, "stations": stations, "services": services, "transfers": transfers(services, minutes)}


if __name__ == "__main__":
    net = build()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(net, ensure_ascii=False, indent=1) + "\n", "utf-8")
    assumed = [t["from"] for t in net["transfers"] if t["source"] == "assumed"]
    print(f"{len(net['stations'])} stations, {len(net['services'])} services, transfers assumed: {assumed}")
