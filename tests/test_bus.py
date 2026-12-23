import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "transit"))
import bus_network as bus
import check_package


def route(rid, pid, name, start="甲村", end="乙港", operator="某客運", first="0600"):
    return {"Id": rid, "pathAttributeId": pid, "nameZh": "1", "pathAttributeName": name, "providerName": operator,
            "departureZh": start, "destinationZh": end, "goFirstBusTime": first}


def stop(rid, way, seq, place):
    return {"routeId": rid, "goBack": str(way), "seqNo": seq, "stopLocationId": place, "nameZh": f"站{place}",
            "longitude": "121.5", "latitude": "25.05", "pgp": "-1"}


def leave(pid, hhmm, day="4", kind="0"):
    return {"PathAttributeId": pid, "DateType": kind, "DateValue": day, "DepartureTime": hhmm}


def every(pid, start, end, low, high, day="4"):
    return {"PathAttributeId": pid, "DateType": "0", "DateValue": day, "StartTime": start, "EndTime": end,
            "LongHeadway": low, "LowHeadway": high}


TWO_WAYS = [stop(1, 0, 2, 12), stop(1, 0, 1, 11), stop(1, 1, 1, 13), stop(1, 1, 2, 11)]


def build(routes, stops=TWO_WAYS, times=(), headways=()):
    places = {}
    report = {"headway_bands_backwards": 0, "variants_with_times": 0, "variants_without_times": 0,
              "routes_gap": [], "routes_not_on_weekdays": []}
    return bus.import_city("TPE", routes, stops, times, headways, places, report), places, report


class Kinds(unittest.TestCase):
    def kinds(self, *names, start="甲村", end="乙港"):
        return bus.trip_kinds(list(names), start, end)

    def test_plain_names_run_out_and_back(self):
        self.assertEqual(self.kinds("1路", "1繞學校", "1往返學校"), ["round"] * 3)

    def test_out_and_back_words(self):
        self.assertEqual(self.kinds("1去程半", "1返程半", "1反程半", "1去(車機)", "1往13:00至學校"), ["go", "back", "back", "go", "go"])

    def test_towards_an_end(self):
        self.assertEqual(self.kinds("1往乙港", "1往甲村"), ["go", "back"])

    def test_towards_an_unknown_place_is_the_other_way(self):
        self.assertEqual(self.kinds("1往丙園", "1往甲村"), ["go", "back"])
        self.assertEqual(self.kinds("1往丙園"), ["round"])

    def test_leaving_from_one_end_only_is_still_a_round_trip(self):
        self.assertEqual(self.kinds("1(甲村發車)"), ["round"])
        self.assertEqual(self.kinds("1(甲村發車)", "1(乙港發車)"), ["go", "back"])


class Headways(unittest.TestCase):
    def test_middle_of_the_range_and_end_left_out(self):
        self.assertEqual(bus.from_headways({(360, 400, 8, 12)}), [360, 370, 380, 390])

    def test_same_headway_twice_counts_once(self):
        self.assertEqual(bus.from_headways({(360, 400, 10, 10), (360, 400, 20, 20)}), [360, 370, 380, 390])

    def test_gap_between_bands_stays_empty(self):
        self.assertEqual(bus.from_headways({(360, 380, 10, 10), (600, 620, 10, 10)}), [360, 370, 600, 610])

    def test_denser_band_does_not_wait_out_the_old_gap(self):
        self.assertEqual(bus.from_headways({(360, 390, 20, 20), (390, 410, 5, 5)}), [360, 380, 390, 395, 400, 405])

    def test_listed_departures_replace_nearby_ones(self):
        self.assertEqual(bus.add_headways([361], [360, 370, 380]), [370, 380])


class Import(unittest.TestCase):
    def test_round_trips_weekday_only_and_night(self):
        times = [leave(5, "0600"), leave(5, "0010"), leave(5, "0700", day="1"), leave(5, "0800", kind="1")]
        (r,), places, _ = build([route(1, 5, "1"), route(1, 5, "1", operator="另一家")], times=times)
        self.assertEqual(r["departures"], {"round": {"listed": [360, 1450], "from_headway": []}})
        self.assertEqual(r["stops"], [["11", "12"], ["13", "11"]])
        self.assertEqual(r["operators"], ["另一家", "某客運"])
        self.assertEqual(len(places), 3)

    def test_variants_repeating_a_headway(self):
        routes = [route(1, 5, "1"), route(1, 6, "1繞學校"), route(1, 7, "1去"), route(1, 8, "1返")]
        (r,), _, _ = build(routes, headways=[every(p, "0600", "0630", "10", "10") for p in (5, 6, 7, 8)])
        self.assertEqual(r["departures"], {"round": {"listed": [], "from_headway": [360, 370, 380]}})

    def test_listed_round_trip_stands_for_a_one_way_headway(self):
        routes = [route(1, 5, "1"), route(1, 7, "1去")]
        (r,), _, _ = build(routes, times=[leave(5, "0610")], headways=[every(7, "0600", "0630", "10", "10")])
        self.assertEqual(r["departures"]["go"]["from_headway"], [360, 380])

    def test_one_direction_never_comes_back(self):
        (r,), _, _ = build([route(1, 5, "1")], stops=TWO_WAYS[:2], times=[leave(5, "0600")])
        self.assertEqual(list(r["departures"]), ["go"])

    def test_missing_times_are_reported_not_invented(self):
        routes, _, report = build([route(1, 5, "1")])
        self.assertEqual((routes, report["routes_gap"]), ([], ["TPE 1"]))
        _, _, report = build([route(1, 5, "1", first=" ")])
        self.assertEqual(report["routes_not_on_weekdays"], ["TPE 1"])


class Package(unittest.TestCase):
    def test_problems_are_found(self):
        good = {"places": {"1": ["站", 121.5, 25.0], "2": ["站", 121.5, 25.0]},
                "routes": [{"id": "TPE-1", "stops": [["1", "2"]], "departures": {"go": {"listed": [360], "from_headway": []}}}]}
        self.assertEqual(check_package.bus_problems(good), [])
        for change in ({"stops": [["1", "9"]]}, {"stops": [["1"]]}, {"departures": {}},
                       {"departures": {"round": {"listed": [360], "from_headway": []}}},
                       {"departures": {"go": {"listed": [10], "from_headway": []}}}):
            bad = {**good, "routes": [{**good["routes"][0], **change}]}
            self.assertTrue(check_package.bus_problems(bad), change)


if __name__ == "__main__":
    unittest.main()
