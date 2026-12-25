import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "validation"))
import seeds  # noqa: E402


def day(minutes, stable=True):
    return {"minutes": minutes, "minutes_when_empty": 9.0, "drivers": 500, "stable": stable,
            "shares": [20.0, 1.0, 19.0, 2.0, 3.0, 15.0, 5.0, 30.0, 5.0]}


RUN = {
    "each_stands_for": 100, "rounds": [day(50.0), day(20.0)], "rounds_with_closure": [day(m) for m in (30.0, 35.0, 24.0, 22.0, 23.0, 23.0)],
    "same_rounds_without_closure": [day(m) for m in (20.0, 20.0, 19.0, 19.0, 18.0, 18.0)],
    "commute_minutes_new_taipei": {"survey": [50, 50, 0], "model": [30, 50, 20]},
    "bikes": {"from_taipei": 20_000, "no_bike": 100, "rides": 300}, "metro": {"trips": 1_000_000},
}


class Seeds(unittest.TestCase):
    def test_the_last_round_counts(self):
        got = seeds.measures(RUN)
        want = {"minutes": 20.0, "vehicles_10k": 5.0, "car_percent": 15.0, "motorcycle_percent": 30.0, "transit_percent": 24.0,
                "metro_10k": 100.0, "bikes_10k": 2.0, "no_bike_percent": 25.0, "commute_misplaced_percent": 20.0}
        self.assertEqual({k: got[k] for k in want}, want)

    def test_the_first_day_is_kept_apart(self):
        self.assertEqual(seeds.closure(RUN), {"usual": 20.0, "first_day": 30.0, "settled": 23.0, "without": 18.5})

    def test_a_closure_needs_as_many_days_without_it(self):
        with self.assertRaises(SystemExit):
            seeds.closure(RUN | {"same_rounds_without_closure": [day(20.0)]})

    def test_single_legs_vary_more_than_their_sum(self):
        self.assertEqual(seeds.leg_spread([[10] + [20] * 9, [30] + [20] * 9]), [0.0, 100.0])

    def test_a_range_only_with_several_seeds(self):
        runs = [{"each_stands_for": g, "x": x} for g, x in ((10, 3), (100, 1), (100, 2))]
        got = seeds.table(runs, {"x": ("甲", 1)}).split("\n")
        self.assertEqual(got[0], "| | 1%（2 個種子） | 10%（1 個種子） |")
        self.assertEqual(got[2], "| 甲 | 1.5（1.0–2.0） | 3.0 |")


if __name__ == "__main__":
    unittest.main()
