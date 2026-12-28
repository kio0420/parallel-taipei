import sys
import unittest
from collections import Counter
from pathlib import Path

for part in ("modes", "transit", "validation"):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / part))
import check_package
import mode_data
import modes_vs_metro


class Data(unittest.TestCase):
    def test_vehicles_come_from_the_latest_month_and_are_shared_out_by_people(self):
        row = lambda month, zone, cars, bikes: {
            "統計期": month, "行政區別": zone, "機動車輛登記數/汽車/小型車自用": cars, "機動車輛登記數/機車": bikes}
        taipei = [row("1月", "甲區", "1", "2"), row("2月", "甲區", "30", "40")]
        county = lambda year, cars, bikes: {"年": year, "地區": "新北市", "小客車數": cars, "機車數": bikes}
        cars, bikes = mode_data.vehicles(
            ["新北市乙區", "臺北市甲區", "新北市丙區"], [100, 999, 300], taipei, [county("2024", "1000", "4000"), county("2023", "1", "1")])
        self.assertEqual(bikes, [1000, 40, 3000])
        self.assertEqual(cars[1], 30)
        self.assertAlmostEqual(cars[0] + cars[2], 1000 * mode_data.PRIVATE, delta=1)

    def test_closed_bike_stations_are_left_out_and_bikes_fit_the_docks(self):
        here = {"sna": "YouBike2.0_甲", "longitude": 121.5, "latitude": 25, "Quantity": 5, "available_rent_bikes": 9, "act": "1"}
        there = {"sna": "YouBike2.0_乙", "lng": "121.4", "lat": "25", "tot_quantity": "8", "sbi_quantity": "3", "act": "1"}
        found = mode_data.stations([here, {**here, "act": "0"}], [there, {**there, "act": "0"}])
        self.assertEqual([(s[0], s[3], s[4], s[5]) for s in found], [("甲", 5, 5, "TPE"), ("乙", 8, 3, "NTPC")])

    def test_rides_are_averaged_and_speed_ignores_round_trips(self):
        place = {"a": (121.5, 25.0), "b": (121.51, 25.0)}  # 1,009 m apart
        got = mode_data.rides_of(2, [("a", "b", 8, 500, 6), ("a", "a", 9, 3000, 2), ("a", "?", 9, 60, 2)], place)
        self.assertEqual((got["rides"], got["by_hour"][8], got["by_hour"][9], got["by_half_km"][2]), (5, 3, 2, 3))
        self.assertAlmostEqual(got["median_straight_m_per_s"], 1009 / 500, places=1)

    def test_headways(self):
        self.assertEqual(mode_data.headway([400, 430, 460, 570], (420, 570)), 150 * 60 // 2)
        self.assertEqual(mode_data.headway([400], (420, 570)), 0)
        rows = [{"from_min": 0, "to_min": 60, "low_min": 4, "high_min": 6}, {"from_min": 60, "to_min": 120, "low_min": 10, "high_min": 10}]
        self.assertEqual(mode_data.metro_headway(rows, (0, 120)), 120 * 60 // 18)
        self.assertEqual(mode_data.metro_headway(rows, (200, 300)), 0)

    def test_lines_skip_places_without_a_stop_but_keep_the_time(self):
        metro = {"stations": {"A": {"lon": 1, "lat": 1}, "B": {"lon": 1, "lat": 2}, "C": {"lon": 1, "lat": 3}}, "transfers": [],
                 "services": [{"stops": ["A", "B", "C"], "run_s": [60, 90], "dwell_s": [0, 20, 0], "platform": "R",
                               "weekday": [{"from_min": 0, "to_min": 1600, "low_min": 5, "high_min": 5}]}]}
        way = [[10, 20, 30], "ooo", [99, 5, 6, 99], "oooo"]
        bus = {"places": {"1": ["甲", 1, 1], "2": ["虛擬", 1, 1], "3": ["乙", 1, 1], "4": ["丙", 1, 1]},
               "routes": [{"id": "TPE-1", "name": "1路", "stops": [["1", "2", "3", "4"]], "departures": {"go": {"listed": [430, 500], "from_headway": []}}}]}
        times = {"ride": {"TPE": {w: [1.0, 2] for w in ("am", "noon", "pm")}}, "routes": {"TPE-1": [{w: way for w in ("am", "noon", "pm")}]}}
        got = mode_data.transit(metro, bus, times)
        self.assertEqual([p["stops"] for p in got["patterns"]], [[0, 1, 2], [2, 1, 0], [3, 4, 5]])
        self.assertEqual([p["seconds"][1] for p in got["patterns"]], [[60, 110], [90, 80], [10 + 20 + 5, 30 + 6]])
        self.assertEqual(got["patterns"][2]["headway"], [0, 4500, 0, 0, 0])
        self.assertEqual(got["patterns"][2]["route"], "1路")


class Checks(unittest.TestCase):
    def test_a_broken_package_is_noticed(self):
        good = lambda: {"roads_sha256": "x", "zones": ["甲"], "cars": [1], "motorcycles": [1], "periods": [[0, 5], [5, 9]],
                        "bikes": [["a", 1, 1, 5, 5, "TPE"]],
                        "transit": {"stops": [[0, 0]] * 3, "metro_stations": ["A", "B"],
                                    "patterns": [{"line": "R", "stops": [0, 1], "seconds": [[9], [9]], "headway": [60, 60]}]}}
        self.assertEqual(check_package.mode_problems(good(), ["甲"], "x"), [])
        for change, words in ((lambda m: m.update(roads_sha256="y"), "another road network"), (lambda m: m["cars"].append(1), "zones differ"),
                              (lambda m: m["bikes"][0].__setitem__(4, 6), "more bikes than docks"),
                              (lambda m: m["periods"][1].__setitem__(0, 6), "a gap"),
                              (lambda m: m["transit"]["patterns"][0]["stops"].__setitem__(1, 2), "no such stop"),
                              (lambda m: m["transit"]["patterns"][0]["headway"].pop(), "do not fit"),
                              (lambda m: m["transit"]["patterns"][0]["seconds"][0].__setitem__(0, 0), "takes no time")):
            broken = good()
            change(broken)
            self.assertTrue(any(words in p for p in check_package.mode_problems(broken, ["甲"], "x")), words)

    def test_metro_comparison(self):
        where = {k: {"lon": 121 + i / 100, "lat": 25} for i, k in enumerate("ABC")}
        real = Counter({("A", "B"): 60, ("B", "C"): 40})
        same = modes_vs_metro.compare(Counter({("A", "B"): 6, ("B", "C"): 4}), real, where)
        self.assertEqual((same["pairs_in_the_right_place_percent"], same["entries_correlation"]), (100, 1.0))
        self.assertEqual(modes_vs_metro.compare(Counter({("A", "C"): 5, ("A", "B"): 5}), real, where)["pairs_in_the_right_place_percent"], 50)


if __name__ == "__main__":
    unittest.main()
