import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "transit"))
import bus_network as bus
import bus_streets
import bus_times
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


def place_line(*metres):
    return {str(i): ["站", 121.5 + m / 100_900, 25.0] for i, m in enumerate(metres)}


class RunningTimes(unittest.TestCase):
    PLACES = place_line(0, 200, 400, 1400)
    AB, BC, CD = ("0", "1"), ("1", "2"), ("2", "3")

    def times(self, *rows):
        # route, way, pair, window, trips, seconds
        base = [("X", 0, self.AB, w, 1, 30) for w in bus_times.WINDOWS] + [("X", 0, self.CD, w, 1, 130) for w in bus_times.WINDOWS]
        return bus_times.Times([*base, *rows], self.PLACES)

    def test_middle_counts_trips(self):
        self.assertEqual(bus_times.middle([(90, 5), (10, 1), (20, 1)]), 90)

    def test_own_before_shared(self):
        t = self.times(("R", 0, self.AB, "am", 3, 50))
        self.assertEqual(t.leg("R", 0, self.AB, "am"), (50, "o"))
        self.assertEqual(t.leg("Q", 0, self.AB, "noon"), (30, "s"))

    def test_other_window_is_scaled(self):
        # Seen in both: noon takes half of the morning. BC was seen in the morning only.
        rows = [("R", 0, ("5", str(i)), w, 9, s) for i in range(6, 12) for w, s in (("am", 80), ("noon", 40))]
        t = self.times(*rows, ("R", 0, self.BC, "am", 2, 60))
        self.assertEqual(t.leg("R", 0, self.BC, "noon"), (30, "w"))

    def test_distance_is_the_last_resort_and_interpolates(self):
        t = self.times()
        self.assertEqual(t.leg("R", 0, ("0", "3"), "am")[1], "d")
        self.assertEqual(t.by_distance(("0", "2"), "am"), 55)  # 400 m, a quarter of the way from 200 m to 1 km
        self.assertEqual(t.by_distance(("0", "3"), "am"), 182)  # beyond the last point: its speed

    def test_build_follows_the_stops(self):
        net = {"routes": [{"id": "X", "stops": [["0", "1", "2"]]}]}
        out, sources = bus_times.build(net, self.times(), bus_times.Stays([("X", 0, "1", "am", 2, 40.4)]))
        self.assertEqual(out["X"][0]["am"], [[30, 30], "od", [40, 40, 40], "coc"])
        self.assertEqual(sources["am", "run", "o"], 1)

    def test_standing_falls_back_in_order(self):
        stays = bus_times.Stays([("TPE-1", 0, "9", "am", 1, 10), ("TPE-1", 0, "9", "am", 3, 50), ("TPE-2", 0, "9", "am", 4, 80),
                                 ("TPE-2", 0, "8", "noon", 1, 25)])
        self.assertEqual(stays.stay("TPE-1", 0, "9", "am"), (40, "o"))
        self.assertEqual(stays.stay("TPE-3", 0, "9", "am"), (60, "s"))
        self.assertEqual(stays.stay("TPE-3", 0, "9", "pm"), (60, "w"))
        self.assertEqual(stays.stay("TPE-3", 0, "7", "noon"), (25, "c"))

    def test_validation_days_are_kept_out(self):
        self.assertFalse(set(bus_times.CALIBRATION) & set(bus_times.VALIDATION))
        published = {"columns": {"ride_city": ["city", "period", "n", "p50", "slow"]}, "days": ["2026-12-21"], "ride_city": []}
        with self.assertRaises(ValueError):
            bus_times.ride_factors(published)


class Streets(unittest.TestCase):
    NET = {"places": {"a": ["甲", 121.5, 25.0], "b": ["乙", 121.51, 25.0], "v": ["國道(虛擬站不停靠)", 121.505, 25.0]},
           "routes": [{"id": "TPE-1", "name": "1", "stops": [["a", "v", "b"], ["b", "a"]],
                       "departures": {"round": {"listed": [419, 420], "from_headway": []}, "back": {"listed": [300], "from_headway": []}}}]}
    TIMES = {"ride": {"TPE": {w: [1.1, 1.3] for w in bus_streets.WINDOWS}},
             "routes": {"TPE-1": [{w: [[t, t], "oo", [99, 30, 99], "ooo"] for w, t in (("am", 200), ("noon", 100), ("pm", 300))},
                                  {w: [[150], "o", [99, 99], "oo"] for w in bus_streets.WINDOWS}]}}

    def test_a_bus_comes_back_after_its_rest(self):
        routes, out = bus_streets.buses(self.NET, self.TIMES, 300)
        # Out at noon speed at 6:59 and at morning speed from 7:00, one of them only comes back.
        self.assertEqual([(s, before) for _, s, before in out], [
            (419 * 60, -1), (419 * 60 + 220 + 30 + 300, 0), (420 * 60, -1), (420 * 60 + 440 + 30 + 300, 2), (300 * 60, -1)])
        self.assertEqual(routes[out[2][0]]["run_s"], [220, 220])
        self.assertEqual(routes[out[2][0]]["dwell_s"], [0, 30, 0])
        self.assertEqual(routes[out[4][0]]["stops"], [1, 0])

    def test_walks_reach_across_cells_but_not_too_far(self):
        a = {"x": (121.5, 25.0)}
        b = {i: (121.5 + dx / 100_900, 25.0 + dy / 110_900) for i, (dx, dy) in enumerate([(300, 390), (-490, 0), (360, 360), (0, 0)])}
        self.assertEqual({(q, round(d)) for _, q, d in bus_streets.near(a, b, 500)}, {(0, 492), (1, 490), (3, 0)})

    def test_places_where_no_bus_stops(self):
        self.assertEqual([bus_streets.usable(p[0]) for p in self.NET["places"].values()], [True, True, False])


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

    def test_running_times_must_fit(self):
        net = {"routes": [{"id": "A", "stops": [["1", "2"]]}]}
        fits = lambda row: check_package.bus_time_problems(net, {"routes": {"A": [dict.fromkeys(("am", "noon", "pm"), row)]}})
        self.assertEqual(fits([[30], "o", [5, 5], "oc"]), [])
        for row in ([[30, 40], "oo", [5, 5], "oc"], [[0], "o", [5, 5], "oc"], [[30], "?", [5, 5], "oc"],
                    [[30], "o", [5], "o"], [[30], "o", [5, -1], "oc"]):
            self.assertTrue(fits(row), row)
        self.assertTrue(check_package.bus_time_problems(net, {"routes": {}}))


if __name__ == "__main__":
    unittest.main()
