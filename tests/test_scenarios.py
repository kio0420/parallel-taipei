"""The rules by which runs of a scenario are put together, with made-up numbers."""
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "pipeline" / "scenarios"))
import report  # noqa: E402

CITY = {"trips": 100, "unfinished": 0, "no_way": 0, "called_off": 0}
SCENARIO = {"id": "x", "name": "x", "group": "x", "trust": "僅看方向", "notes": [], "event": {"type": "rain"}, "responses": ["adapted"]}


def run(difference, zones, after=None):
    rows = [[50_000, 20.0, 20.0 + z, 0] for z in zones]
    answer = {"before": CITY, "after": after or CITY, "difference": difference, "longer_by_5_percent": 1, "shorter_by_5_percent": 1,
              "longer_by_60": 0, "recovery_min": None, "zones": rows, "ages": rows[:1], "kinds": rows[:1]}
    return {"zones": ["甲", "乙"], "ages": ["6–17"], "kinds": ["walk"], "responses": {"adapted": answer}}


class Together(unittest.TestCase):
    def answer(self, *seeds, fine=None):
        return report.together(SCENARIO, list(seeds), fine)["responses"]["adapted"]

    def test_a_district_is_named_only_when_every_run_agrees(self):
        got = self.answer(run(1.0, [3, -2, 1]), run(0.8, [2, -1, 1]), run(1.3, [4, 0.5, 2]))
        self.assertEqual(got["worst"], ["甲", "外縣市"])
        self.assertEqual(got["best"], [], "one seed says 乙 loses")
        self.assertEqual(got["seeds"], [0.8, 1.3])
        self.assertTrue(got["sure"])
        self.assertEqual(got["zones"][0]["seeds"], [2, 4])
        self.assertEqual((got["difference"], got["zones"][0]["change"]), (1.03, 3.0), "the average")

    def test_the_whole_city_needs_every_run_too(self):
        self.assertFalse(self.answer(run(0.1, [0, 0, 0]), run(-0.1, [0, 0, 0]))["sure"])
        self.assertFalse(self.answer(run(0.1, [0, 0, 0]))["sure"], "one run proves nothing")
        two = [run(0.1, [0, 0, 0]), run(0.2, [0, 0, 0])]
        self.assertTrue(self.answer(*two)["sure"])
        self.assertFalse(self.answer(*two, fine=run(-0.1, [0, 0, 0]))["sure"], "more people say otherwise")

    def test_small_places_and_small_changes_are_not_named(self):
        small = run(1.0, [3, 0.05, 1])
        small["responses"]["adapted"]["zones"][0][0] = 9_000
        self.assertEqual(self.answer(small, small)["worst"], ["外縣市"])

    def test_vanished_journeys_stop_the_report(self):
        with self.assertRaises(SystemExit):
            self.answer(run(1.0, [1, 1, 1], {"trips": 90, "unfinished": 5, "no_way": 0, "called_off": 0}))
        self.answer(run(1.0, [1, 1, 1], {"trips": 90, "unfinished": 3, "no_way": 2, "called_off": 5}))

    def test_results_must_fit_the_scenario_files(self):
        one = report.together(SCENARIO, [run(1.0, [3, 1, 1])] * 5)
        data, wanted = {"about": {"seeds": [1, 2, 3, 4, 5]}, "scenarios": [one]}, [SCENARIO]
        self.assertEqual(report.problems(data, wanted, {"甲", "乙"}, {"x": 9}), [])
        self.assertTrue(report.problems(data, wanted, {"甲"}, {"x": 9}))
        self.assertTrue(report.problems(data, wanted, {"甲", "乙"}, {"x": 16_000_000}))
        self.assertTrue(report.problems(data, [{**wanted[0], "notes": ["new"]}], {"甲", "乙"}, {"x": 9}))
        self.assertTrue(report.problems({**data, "about": {"seeds": [1]}}, wanted, {"甲", "乙"}, {"x": 9}))

    def test_seeds_are_averaged(self):
        got = report.average([{"a": [1, 2.0], "b": None, "dots": 1}, {"a": [2, 3.0], "b": 5, "dots": 2}])
        self.assertEqual(got, {"a": [2, 2.5], "b": None})

    def test_labels(self):
        with self.assertRaises(SystemExit):
            report.together({**SCENARIO, "trust": "已檢驗"}, [run(1, [1, 1, 1])])
        for s in report.scenarios():
            toy = s["event"]["type"] in ("everybody_drives", "motorcycles_to_transit")
            self.assertEqual(s["trust"], "玩具情境" if toy else "僅看方向", s["id"])


if __name__ == "__main__":
    unittest.main()
