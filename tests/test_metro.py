"""Synthetic input only; the real package is checked by pipeline/transit/check_package.py."""
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "pipeline/transit"), str(ROOT / "pipeline/validation")]

import check_package  # noqa: E402
import metro_demand as md  # noqa: E402
import metro_network as mn  # noqa: E402
import metro_station_hours as msh  # noqa: E402

HEAD = "日期,時段,進站,出站,人次"


class Demand(unittest.TestCase):
    def test_after_midnight_belongs_to_the_day_before(self):
        lines = [HEAD, "2026-11-03,00,甲,乙,9", "2026-11-03,23,甲,乙,4", "2026-11-04,00,甲,乙,6", "2026-11-04,08,甲,乙,7"]
        self.assertEqual(md.average(lines, ["2026-11-03"]), {(23, "甲", "乙"): 4, (24, "甲", "乙"): 6})

    def test_averages_over_days_and_joins_the_two_names_of_a_station(self):
        lines = [HEAD, "2026-11-03,08,甲,G大坪林,4", "2026-11-04,08,甲,大坪林,2"]
        self.assertEqual(md.average(lines, ["2026-11-03", "2026-11-04"]), {(8, "甲", "大坪林"): 3})

    def test_calibration_and_validation_share_no_day(self):
        self.assertEqual((len(md.CALIBRATION), len(md.VALIDATION)), (10, 10))
        self.assertFalse(set(md.CALIBRATION) & set(md.VALIDATION))

    def test_which_trips_are_lost(self):
        lost = [("甲", "中和"), ("景安", "中和"), ("中和", "板新"), ("中和", "景安"), ("景安", "大坪林")]
        kept = [("中和", "甲"), ("甲", "景安"), ("景安", "甲"), ("景安", "景安"), ("甲", "乙")]
        self.assertTrue(all(md.lost(*p) for p in lost))
        self.assertFalse(any(md.lost(*p) for p in kept))

    def test_fill_scales_by_growth_of_the_circular_stations(self):
        ends = sorted(md.CIRCULAR | md.SHARED)
        base = {(18, s, "甲"): 10.0 for s in ends} | {(8, "甲", "中和"): 5.0, (8, "中和", "板新"): 3.0}
        now = {(18, s, "甲"): 10.0 for s in ends} | {(18, "中和", "甲"): 20.0, (18, "板新", "甲"): 80.0}
        filled = md.fill(now, base)
        self.assertAlmostEqual(filled[8, "甲", "中和"], 5 * 2)
        self.assertAlmostEqual(filled[8, "中和", "板新"], 3 * (2 * 8) ** 0.5)
        self.assertEqual(len(filled), 2, "recorded pairs are never filled")


class NetworkImport(unittest.TestCase):
    def test_station_names(self):
        for raw, want in {"捷運永春站": "永春", "永春站出口2": "永春", "台北車站M5": "台北車站", "捷運台北車站": "台北車站"}.items():
            self.assertEqual(mn.station_name(raw), want)

    def test_headways_end_at_midnight_and_skip_hours_without_trains(self):
        got = mn.spans("'{0,'06:00','07:00',0,0},{1,'07:00','09:00',4,6},{0,'23:00','00:00',12,12}'")
        self.assertEqual([(s["from_min"], s["to_min"], s["low_min"], s["high_min"]) for s in got], [(420, 540, 4, 6), (1380, 1440, 12, 12)])

    def test_broken_chain_is_refused(self):
        rows = [["1", "七張-小碧潭", "捷運甲站", "捷運乙站", "60", "1", "0"], ["2", "七張-小碧潭", "捷運丙站", "捷運丁站", "60", "2", "20"]]
        with self.assertRaises(ValueError):
            mn.patterns(rows, {})


class Comparison(unittest.TestCase):
    def test_error_counts_missing_and_extra_exits(self):
        self.assertAlmostEqual(msh.weighted_error({("a", 8): 90, ("b", 8): 5}, {("a", 8): 100, ("c", 9): 100}), 115 / 200)


class Package(unittest.TestCase):
    def test_finds_an_unreachable_station(self):
        span = {"from_min": 0, "to_min": 9, "low_min": 1, "high_min": 1}
        service = {"id": "X", "stops": ["a", "b"], "run_s": [60], "dwell_s": [0, 0], "weekday": [span]}
        net = {"stations": {"a": {}, "b": {}, "c": {}}, "services": [service], "transfers": []}
        self.assertEqual(check_package.network_problems(net), ["cannot reach c"])

    def test_estimates_may_not_enter_validation(self):
        row = {"exit_hour": "8", "origin": "a", "destination": "b", "riders": "1", "estimated": "1"}
        self.assertEqual(check_package.demand_problems([row], {"a", "b"}, True), [])
        self.assertEqual(len(check_package.demand_problems([row, row], {"a"}, False)), 3)


if __name__ == "__main__":
    unittest.main()
