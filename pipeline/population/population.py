"""Zones, people by age and work, and who goes where: the input of the synthetic population.

    pip install duckdb
    python3 pipeline/inventory/fetch_samples.py --manifest population.json
    python3 pipeline/roads/fetch_osm.py
    python3 pipeline/population/population.py

Writes data/city/population/{zones.json.gz,report.json}. Holds only totals per district; the
people themselves are made by `city-cli people`. Guesses are in docs/ASSUMPTIONS.md (A35 on).
"""
import csv
import gzip
import hashlib
import json
import math
import random
import re
import struct
import sys
import xml.etree.ElementTree as ElementTree
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from tables import fit, gravity, inside, match_shares, search, shares, stay_shares, under, whole

ROOT = Path(__file__).resolve().parents[2]
CACHE, CITY = ROOT / "data" / "cache", ROOT / "data" / "city"
OUT = CITY / "population"
CITIES = ("臺北市", "新北市")
# Neighbours whose people come in to work: name, share of those working in another county who come here.
OUTSIDE = (("桃園市", 0.7), ("基隆市", 1.0), ("宜蘭縣", 1.0))
AGES = [0, 6, 12, 15, 18, 22, 25, 35, 45, 55, 65, 200]
AT_WORK = 0.9  # part of workers who go to work on a given weekday (A38)
FAST = {0, 1, 2, 3}  # motorway and trunk classes: nobody lives on them


def rows(name: str) -> list[list[str]]:
    return list(csv.reader((CACHE / name).read_text("utf-8-sig").splitlines()))


def plain(text: str) -> str:
    """Without a leading '[33]' or '30 ' code, and with the city written one way."""
    return re.sub(r"^\[?\d+\]?\s*", "", text.strip()).replace("台北市", "臺北市")


def census(name: str) -> dict[str, tuple[int, int, int]]:
    """Home -> people staying in the district, elsewhere in the county, elsewhere.
    Read as text: one of the two files has tags that are not valid XML."""
    cells = re.findall(r">([^<>\n]*)</", (CACHE / name).read_text("utf-8-sig"))
    out = {}
    for r in zip(*[iter(cells)] * 5):
        if r[1]:
            out.setdefault(r[0].strip("\u3000 "), tuple(map(int, r[2:])))
    return out


def polygon(wkb: bytes) -> list[list[tuple[float, float]]]:
    """Rings of a little-endian WKB polygon or multipolygon."""
    at, rings = 0, []

    def take(form: str):
        nonlocal at
        out = struct.unpack_from("<" + form, wkb, at)
        at += struct.calcsize("<" + form)
        return out

    def shape():
        _, kind, n = take("BII")
        for _ in range(n):
            if kind == 6:
                shape()
            else:
                flat = take(f"{2 * take('I')[0]}d")
                rings.append(list(zip(flat[::2], flat[1::2])))
    if wkb[1] in (3, 6):
        shape()
    return rings


class Area:
    def __init__(self, name: str, wkb: bytes):
        self.name, self.rings = name, polygon(wkb)
        xs, ys = zip(*(p for r in self.rings for p in r)) if self.rings else ((0,), (0,))
        self.box = min(xs), min(ys), max(xs), max(ys)

    def has(self, x: float, y: float) -> bool:
        a, b, c, d = self.box
        return a <= x <= c and b <= y <= d and inside(x, y, self.rings)


def places() -> tuple[list[tuple[float, float]], set[int], dict[int, tuple[str, str]], dict[int, str], list[str]]:
    """Road points, those one can live at, their district and village, and the neighbours' points."""
    import duckdb

    net = json.loads(gzip.decompress((CITY / "roads" / "network.json.gz").read_bytes()))
    points = [(x, y) for x, y, _ in net["points"]]
    streets = {p for a, b, _, kind, *_ in net["roads"] if kind not in FAST for p in (a, b)}
    db = duckdb.connect()
    read = lambda level: [Area(n, bytes(g)) for n, g in db.execute(
        "select name[1], geometry from read_parquet(?) where admin_level = ? order by id", [str(CACHE / "osm_boundaries.parquet"), level]).fetchall() if n]
    districts, villages, counties = read("7"), read("9"), read("4")
    grid = defaultdict(list)
    for v in villages:
        a, b, c, d = v.box
        for gx in range(int(a * 100), int(c * 100) + 1):
            for gy in range(int(b * 100), int(d * 100) + 1):
                grid[gx, gy].append(v)
    of_village, first = {}, {}
    for p in sorted(streets):
        x, y = points[p]
        v = next((v for v in grid[int(x * 100), int(y * 100)] if v.has(x, y)), None)
        if v:
            of_village[p] = v
            first.setdefault(id(v), p)
    # Villages carry no district: take that of one point inside, and the county the same way.
    home = {}
    for v in villages:
        if id(v) in first:
            x, y = points[first[id(v)]]
            county = next((c.name for c in counties if c.has(x, y)), "")
            home[id(v)] = county, next((d.name for d in districts if d.has(x, y)), "")
    where = {p: (home[id(v)][0] + home[id(v)][1], v.name) for p, v in of_village.items() if home[id(v)][0] in CITIES}
    beyond = {}
    rest = [p for p in sorted(streets) if p not in where]
    random.Random(1).shuffle(rest)
    for p in rest[:12_000]:
        name = next((c.name for c in counties if c.name in {n for n, _ in OUTSIDE} and c.has(*points[p])), None)
        if name:
            beyond[p] = name
    return points, streets, where, beyond, net["classes"]


def opportunities(points: list, streets: set[int]) -> tuple[dict[str, Counter], dict[str, list]]:
    """Places to work, shop, relax or run errands, each counted at its nearest road point."""
    import duckdb

    grid = defaultdict(list)
    for p in streets:
        x, y = points[p]
        grid[int(x * 500), int(y * 500)].append(p)
    found, schools = {k: Counter() for k in ("work", "shop", "leisure", "errand")}, defaultdict(list)
    skip = {"bench", "parking", "bicycle_parking", "motorcycle_parking", "parking_entrance", "parking_space", "waste_basket", "vending_machine", "toilets",
            "shelter", "drinking_water", "recycling", "telephone", "atm", "charging_station", "fountain", "post_box", "waste_disposal", "bicycle_rental", "grave_yard"}
    fun = {"restaurant", "cafe", "bar", "pub", "cinema", "theatre", "fast_food", "food_court", "karaoke_box", "nightclub", "library"}
    query = """select amenity, craft, healthcare, leisure, office, shop, tourism, name[1],
                      (bbox.xmin + bbox.xmax) / 2, (bbox.ymin + bbox.ymax) / 2 from read_parquet(?) order by type, id"""
    for amenity, craft, health, leisure, office, shop, tourism, name, x, y in duckdb.connect().execute(query, [str(CACHE / "osm_pois.parquet")]).fetchall():
        gx, gy = int(x * 500), int(y * 500)
        near = [p for dx in (-1, 0, 1) for dy in (-1, 0, 1) for p in grid.get((gx + dx, gy + dy), ())]
        if not near:
            continue
        p = min(near, key=lambda p: ((points[p][0] - x) ** 2 + (points[p][1] - y) ** 2, p))
        if amenity in ("school", "university", "college") and name:
            schools[name].append(p)
        useful = amenity and amenity not in skip
        found["work"][p] += bool(useful or craft or health or office or shop or tourism in ("hotel", "museum", "attraction"))
        found["shop"][p] += bool(shop or amenity == "marketplace")
        found["leisure"][p] += bool(amenity in fun or leisure in ("park", "sports_centre", "fitness_centre", "stadium", "sports_hall") or tourism in ("museum", "attraction", "gallery"))
        found["errand"][p] += bool(health or office == "government" or amenity in (
            "bank", "post_office", "townhall", "clinic", "hospital", "doctors", "dentist", "pharmacy", "kindergarten", "place_of_worship", "social_facility"))
    return {k: +c for k, c in found.items()}, schools


def school_places() -> list[tuple[str, str, str, int]]:
    """(level, district, school, pupils). Latest school year, day classes only at colleges."""
    def addresses(name: str) -> dict[str, str]:
        table = rows(name)[1:]
        last = max(r[0] for r in table if r[0].isdigit())
        out = {}
        for r in table:
            if r[0] == last and (m := re.search(r"([臺台新]北市)(\S{2}區)", r[5])):
                out[r[1].lstrip("0")] = plain(m[1]) + m[2]
        return out
    out = []
    for r in rows("school_elementary.csv")[1:]:
        if len(r) > 23 and plain(r[2]) in CITIES:
            out.append(("elementary", plain(r[2]) + plain(r[3]), plain(r[5]), sum(int(v or 0) for v in r[12:24])))
    senior = addresses("address_senior.csv")
    for level, name, where, code, first, last in (("junior", "school_junior.csv", addresses("address_junior.csv") | senior, 3, 8, 14),
                                                  ("senior", "school_senior.csv", senior, 3, 12, 14)):
        table = rows(name)[1:]
        year = max(r[0] for r in table if r[0].isdigit())
        for r in table:
            if r[0] == year and plain(r[2]) in CITIES:
                out.append((level, where.get(r[code].lstrip("0"), ""), r[4], sum(int(v or 0) for v in r[first:last])))
    where, table = addresses("address_college.csv"), rows("school_college.csv")[1:]
    year, colleges = max(r[0] for r in table if r[0].isdigit()), Counter()
    for r in table:
        if r[0] == year and r[3].startswith("D") and r[1].lstrip("0") in where:
            colleges[where[r[1].lstrip("0")], r[2]] += int(r[5])
    return out + [("college", d, n, c) for (d, n), c in sorted(colleges.items())]


def employment() -> list[float]:
    """Share of each age group with a job, from the national labour survey."""
    def latest(name: str) -> dict[str, float]:
        root = ElementTree.parse(CACHE / name).getroot()
        out = {}
        for cell in [r for r in root if "年平均" in (r[0].text or "") or "Ave" in (r[0].text or "")][-1]:
            if ("小計" in cell.tag or "合計" in cell.tag) and (m := re.search(r"(\d\d)(?:-\d\d)?_years(?:_and_above)?_Total|_(\d\d)-\d\d_years_Total", cell.tag)):
                out[m[2] or m[1]] = float(cell.text)
        return out
    active, idle = latest("labour_participation.xml"), latest("labour_unemployment.xml")
    rate = {a: active[a] / 100 * (1 - idle.get(a, 0) / 100) for a in active}
    pair = lambda a, b: (rate[a] + rate[b]) / 2
    return [0, 0, 0, 0, pair("15", "20"), rate["20"], pair("25", "30"), pair("35", "40"), pair("45", "50"), pair("55", "60"), rate["65"]]


def telecom(name: str, *columns: int) -> dict[str, tuple[int, ...]]:
    return {r[1] + r[3]: tuple(int(r[c]) for c in columns) for r in rows(name) if r[2].isdigit()}


def clock_profile() -> tuple[list[int], list[int]]:
    """Weights of the hours of reaching work and of leaving it: metro exits above the midday level."""
    exits = Counter()
    with gzip.open(CITY / "metro" / "od_calibration.csv.gz", "rt", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            exits[int(r["exit_hour"])] += float(r["riders"])
    midday = sum(exits[h] for h in range(10, 15)) / 5
    part = lambda hours: [round(max(0.0, exits[h] - midday) / 1000) if h in hours else 0 for h in range(24)]
    return part(range(5, 11)), part(range(16, 23))


def main() -> None:
    points, streets, where, beyond, _ = places()
    kinds, school_points = opportunities(points, streets)
    night = {k: v[0] for k, v in telecom("telecom_162908_0.csv", 4).items()}
    days = [telecom(f"telecom_162907_{i}.csv", 6, 4, 5) for i in (0, 1)]
    names = sorted(k for k in night if k.startswith(CITIES))
    index = {n: i for i, n in enumerate(names)}
    county = [CITIES.index(n[:3]) for n in names]
    report: dict = {"zones": len(names)}

    # People: the night-time total of the telecom data, with the ages of the register.
    registered = [[0] * 11 for _ in names]
    of_village: dict[int, Counter] = defaultdict(Counter)
    for r in rows("population_age.csv")[1:]:
        if r[2] in index:
            i = index[r[2]]
            of_village[i][r[3].strip()] += int(r[5])
            for n, v in enumerate(r[8:]):
                registered[i][next(g for g in range(11) if min(100, n // 2) < AGES[g + 1])] += int(v)
    people = []
    for name, ages in zip(names, registered):
        extra = night[name] - sum(ages)
        grown = sum(ages[4:10])
        people.append([v + extra * v / grown if 4 <= g < 10 else float(v) for g, v in enumerate(ages)] if extra > 0
                      else [v * night[name] / sum(ages) for v in ages])
    report["registered"], report["night"] = sum(map(sum, registered)), round(sum(map(sum, people)))

    # Pupils and students, then workers among the rest.
    schools = school_places()
    places_at = {level: [0.0] * len(names) for level in ("elementary", "junior", "senior", "college")}
    lost = Counter()
    for level, district, _, pupils in schools:
        if district in index:
            places_at[level][index[district]] += pupils
        else:
            lost[level] += pupils
    at_home = {"elementary": 1, "junior": 2, "senior": 3}
    report["pupils"] = {level: {"living_here": round(sum(p[g] for p in people)), "places": round(sum(places_at[level])), "places_without_address": lost[level]}
                        for level, g in at_home.items()}
    college_seed = [[p[4] * 0.8, p[5] * 0.35, p[6] * 0.05] for p in people]
    size = sum(places_at["college"]) / sum(map(sum, college_seed))
    college = [under([v * size for v in r], [p[4] * 0.95, p[5] * 0.8, p[6] * 0.3]) for r, p in zip(college_seed, people)]
    students = [[0.0, p[1], p[2], p[3], *c, 0.0, 0.0, 0.0, 0.0] for p, c in zip(people, college)]
    work = census("census_work.xml")
    room = [[(a - s) * 0.97 if g >= 4 else 0.0 for g, (a, s) in enumerate(zip(p, st))] for p, st in zip(people, students)]
    rate = employment()
    seed = [[r * w for r, w in zip(line, rate)] for line in room]
    jobs_held = [float(sum(work[n])) for n in names]
    by_age = [sum(c) for c in zip(*seed)]
    workers = fit(seed, jobs_held, [v * sum(jobs_held) / sum(by_age) for v in by_age], room)
    report["workers"] = {"census": round(sum(jobs_held)), "made": round(sum(map(sum, workers))),
                         "share_of_age_group": [round(sum(w[g] for w in workers) / sum(p[g] for p in people), 2) for g in range(11)]}

    # Distances between districts, by where the streets are.
    of_zone: dict[int, list[int]] = defaultdict(list)
    for p, (district, _) in sorted(where.items()):
        if district in index:
            of_zone[index[district]].append(p)
    outside = [n for n, _ in OUTSIDE]
    for p, name in sorted(beyond.items()):
        of_zone[len(names) + outside.index(name)].append(p)
    pick = random.Random(1)
    flat = lambda p: (points[p][0] * 100.9, points[p][1] * 110.77)
    sample = [[flat(p) for p in pick.sample(of_zone[z], min(40, len(of_zone[z])))] for z in range(len(names) + len(outside))]
    km = [[sum(math.dist(a, b) for a in s for b in t) / (len(s) * len(t)) for t in sample] for s in sample]

    # School trips: keep close at first, and as far as the census says for the older ones.
    study = census("census_study.xml")
    away = {}
    for level, g, decay in (("elementary", 1, 3.0), ("junior", 2, 1.5)):
        away[level] = gravity([p[g] for p in people], places_at[level], km[:len(names)], decay)
    home_college = [sum(c) for c in college]
    home_senior = [p[3] for p in people]
    want = sum(study[n][0] for n in names) / sum(sum(study[n]) for n in names)
    total = sum(sum(p[1:4]) for p in people) + sum(home_college)

    def older(decay: float) -> dict:
        return {"senior": gravity(home_senior, places_at["senior"], km[:len(names)], decay),
                "college": gravity(home_college, places_at["college"], km[:len(names)], decay)}
    staying = lambda tables: sum(t[i][i] for t in tables.values() for i in range(len(names))) / total
    decay_school = search(lambda d: want - staying(away | older(d)), 0.0, 3.0)
    away |= older(decay_school)
    report["school"] = {"decay_per_km": round(decay_school, 3), "same_district": {"census": round(want, 3), "made": round(staying(away), 3)}}

    # Work: what daytime presence is left after those at home and at school is work.
    present = [(days[0][n][0] + days[1][n][0]) / 2 for n in names]
    pupils_here = [sum(t[i][j] for t in away.values() for i in range(len(names))) for j in range(len(names))]
    staying_home = [sum(p) - sum(s) - AT_WORK * sum(w) for p, s, w in zip(people, students, workers)]
    jobs = [d - h - s for d, h, s in zip(present, staying_home, pupils_here)]
    report["districts_without_room_for_jobs"] = [n for n, j in zip(names, jobs) if j <= 0]
    jobs = [max(j, 100.0) for j in jobs]
    coming = [AT_WORK * work[n][2] * share for n, share in OUTSIDE]
    going = AT_WORK * sum(map(sum, workers)) + sum(coming) - sum(jobs)
    report["commuters"] = {"in": {n: round(c) for (n, _), c in zip(OUTSIDE, coming)}, "out": round(going)}
    supply = [AT_WORK * sum(w) for w in workers] + coming
    demand = jobs + [going, 0.0, 0.0]
    zone_county = county + [2, 3, 4]
    wanted = [tuple(v / sum(work[n]) for v in work[n]) for n in names]
    from_here = lambda t: t[:len(names)]
    # Nobody commutes between two outside places.
    far = [[1e6 if a >= len(names) and b >= len(names) else d for b, d in enumerate(r)] for a, r in enumerate(km)]
    leaving = sum(work[n][2] for n in names) / sum(sum(work[n]) for n in names)
    staying_here = [w[0] for w in wanted] + [0.0] * 3

    def trips(decay: float) -> list[list[float]]:
        return stay_shares(gravity(supply, demand, far, decay), staying_here, demand)

    def crossing(decay: float) -> float:
        s = shares(from_here(trips(decay)), county, zone_county)
        return sum(w * v[2] for w, v in zip(supply, s)) / sum(supply[:len(names)])
    # Staying is set by the census; the decay is what sends the right total out of each county.
    decay_work = search(lambda d: crossing(d) - leaving, 0.0, 1.0, 14)
    free = trips(decay_work)
    free_shares = shares(from_here(free), county, zone_county)
    # Outside rows keep their gravity result; only rows with a census share are held to it.
    commute = match_shares(free, zone_county, zone_county, wanted + [(0.0, 0.0, 1.0)] * 3, demand)
    made = shares(from_here(commute), county, zone_county)
    got = [sum(c) for c in zip(*commute)]
    weight = supply[:len(names)]
    gap = lambda s, k: sum(w * abs(a[k] - b[k]) for w, a, b in zip(weight, s, wanted)) / sum(weight)
    report["work_trips"] = {
        "decay_per_km": round(decay_work, 3),
        "leaving_the_county": {"census": round(leaving, 3), "gravity": round(crossing(decay_work), 3), "no_decay": round(crossing(0.0), 3)},
        "mean_km": round(sum(v * d for r, k in zip(from_here(commute), km) for v, d in zip(r, k)) / sum(weight), 1),
        "mean_gap_other_county": {"one_decay_for_all": round(gap(free_shares, 2), 3), "after_fitting": round(gap(made, 2), 3)},
        "jobs_missed": round(sum(abs(a - b) for a, b in zip(got, demand)) / sum(demand), 3),
        "worst_jobs": sorted(((names + outside)[j], round(got[j] / demand[j], 2)) for j in range(len(names) + 1) if abs(got[j] / demand[j] - 1) > 0.05),
    }

    # Homes by village, and single places for everything else.
    listed: dict[tuple[int, str], list[int]] = defaultdict(list)
    for z in range(len(names)):
        for p in of_zone[z]:
            listed[z, where[p][1]].append(p)
    sizes = [[0] * 10 for _ in names]
    for page in range(1, 5):
        for r in json.loads((CACHE / f"households_{page}.json").read_text("utf-8"))["responseData"]:
            if r["site_id"] in index:
                for n in range(10):
                    key = "household_single_total" if n == 0 else f"home_group_{n + 1:02}" + ("up" if n == 9 else "")
                    sizes[index[r["site_id"]]][n] += int(r[key])
    located, pupils_all = 0, 0
    zones, unmatched = [], []
    for z, name in enumerate(names):
        villages, spare = [], 0
        for village, count in sorted(of_village[z].items()):
            if listed[z, village]:
                villages.append([count, listed[z, village]])
            else:
                spare += count
                unmatched.append(name + village)
        if spare:
            villages.append([spare, of_zone[z][::20]])
        here = {k: sorted([p, c[p]] for p in of_zone[z] if c[p]) or [[p, 1] for p in of_zone[z][::20]] for k, c in kinds.items()}
        school = []
        for level in ("elementary", "junior", "senior", "college"):
            at = []
            for lv, d, s, pupils in schools:
                if lv != level or d != name or not pupils:
                    continue
                key = re.sub(r"^(國立|市立|私立|縣立|新北市立|臺北市立)|(附設\S*|日間部|高級中學|高中|國中部|國中|國小|國民小學|國民中學|大學|科技大學)$", "", s)
                near = [p for n, ps in school_points.items() if key and key in n for p in ps if where.get(p, ("",))[0] == name]
                pupils_all += pupils
                located += pupils * bool(near)
                at.append([near[0] if near else pick.choice(of_zone[z]), pupils])
            school.append(at)
        # Rounded one by one, a group could end up with one pupil more than people.
        folk = whole(people[z])
        pupils = [min(a, b) for a, b in zip(whole(students[z]), folk)]
        staff = [min(a, b - c) for a, b, c in zip(whole(workers[z]), folk, pupils)]
        zones.append({
            "name": name, "people": folk, "students": pupils, "workers": staff, "households": sizes[z], "villages": villages,
            "work_to": whole(commute[z]), "school_to": [whole(away[level][z]) for level in ("elementary", "junior", "senior", "college")],
            "schools": school, **here,
        })
    report["villages_without_streets"] = unmatched
    report["pupils_at_a_located_school"] = round(located / pupils_all, 2)
    arrive, leave = clock_profile()
    package = {
        "attribution": "© OpenStreetMap contributors, ODbL 1.0 (places); other sources in data/manifests/population.json",
        "roads_sha256": hashlib.sha256((CITY / "roads" / "network.json.gz").read_bytes()).hexdigest(),
        "ages": AGES[:-1], "zones": zones,
        "outside": [{"name": n, "commuters": round(c), "work_to": whole(commute[len(names) + i]), "points": of_zone[len(names) + i][:400]}
                    for i, (n, c) in enumerate(zip(outside, coming))],
        "distance_m": [[round(1000 * d) for d in r] for r in km],
        "arrive_work": arrive, "leave_work": leave, "at_work_percent": round(100 * AT_WORK),
        "night": [night[n] for n in names], "day": [[d[n][0] for n in names] for d in days],
        "morning": [[d[n][1] for n in names] for d in days], "afternoon": [[d[n][2] for n in names] for d in days],
    }
    OUT.mkdir(parents=True, exist_ok=True)
    text = json.dumps(package, ensure_ascii=False, separators=(",", ":"))
    (OUT / "zones.json.gz").write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    (OUT / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", "utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
