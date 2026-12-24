import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "population"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "transit"))
import check_package
import population
import tables


class Tables(unittest.TestCase):
    def close(self, a, b, places=3):
        self.assertEqual(len(a), len(b))
        for x, y in zip(a, b):
            self.assertAlmostEqual(x, y, places=places)

    def test_fit_meets_rows_and_columns_and_keeps_the_pattern(self):
        t = tables.fit([[1, 2], [3, 1]], [30, 70], [60, 40])
        self.close([sum(r) for r in t], [30, 70])
        self.close([sum(c) for c in zip(*t)], [60, 40])
        self.assertAlmostEqual(t[0][0] * t[1][1] / (t[0][1] * t[1][0]), 1 / 6, places=3)

    def test_caps_move_the_surplus_to_cells_with_room(self):
        self.close(tables.under([8, 1, 0], [5, 9, 9]), [5, 4, 0])
        t = tables.fit([[1, 1], [1, 1]], [10, 10], None, [[2, 20], [20, 20]])
        self.close(t[0], [2, 8])

    def test_gravity_prefers_near_places_and_fills_them_in_proportion(self):
        km = [[1, 10], [10, 1]]
        t = tables.gravity([50, 50], [10, 10], km, 0.2)
        self.assertGreater(t[0][0], 3 * t[0][1])
        self.close([sum(c) for c in zip(*t)], [50, 50])
        self.close(tables.gravity([50, 50], [10, 30], km, 0.0)[0], [12.5, 37.5])

    def test_shares_are_kept_exactly(self):
        county, wanted = [0, 0, 1], [(0.5, 0.2, 0.3), (0.4, 0.4, 0.2), (0.7, 0.0, 0.3)]
        start = tables.gravity([100, 100, 100], [120, 100, 80], [[1, 3, 5], [3, 1, 4], [5, 4, 1]], 0.2)
        t = tables.match_shares(start, county, county, wanted, [120, 100, 80])
        for got, want in zip(tables.shares(t, county), wanted):
            self.close(got, want)
        self.close([sum(r) for r in t], [100, 100, 100])
        t = tables.stay_shares(start, [0.5, 0.4, 0.7], [120, 100, 80])
        self.close([t[i][i] for i in range(3)], [50, 40, 70])

    def test_search_finds_the_zero_of_a_falling_function(self):
        self.assertAlmostEqual(tables.search(lambda x: 2 - x, 0, 10), 2, places=5)

    def test_whole_numbers_keep_the_sum(self):
        self.assertEqual(tables.whole([1.5, 2.4, 3.1]), [2, 2, 3])
        self.assertEqual(sum(tables.whole([0.3] * 10)), 3)

    def test_inside_respects_holes(self):
        ring = lambda a, b: [(a, a), (b, a), (b, b), (a, b), (a, a)]
        shape = [ring(0, 10), ring(4, 6)]
        self.assertEqual([tables.inside(*p, shape) for p in ((1, 1), (5, 5), (11, 1))], [True, False, False])


class Reading(unittest.TestCase):
    def test_polygons_with_several_parts(self):
        one = lambda *p: struct.pack("<BIII", 1, 3, 1, len(p)) + b"".join(struct.pack("<2d", *q) for q in p)
        a, b = [(0, 0), (1, 0), (0, 1), (0, 0)], [(5, 5), (6, 5), (5, 6), (5, 5)]
        self.assertEqual(population.polygon(one(*a)), [a])
        self.assertEqual(population.polygon(struct.pack("<BII", 1, 6, 2) + one(*a) + one(*b)), [a, b])
        self.assertEqual(population.polygon(struct.pack("<BI2d", 1, 1, 0, 0)), [])

    def test_names_without_codes(self):
        self.assertEqual([population.plain(t) for t in ("[33]臺北市", "30 臺北市", "台北市")], ["臺北市"] * 3)


class Package(unittest.TestCase):
    def town(self):
        ages = [10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10]
        zone = {"name": "甲區", "people": ages, "students": [0, 10, 10, 10] + [0] * 7, "workers": [0] * 6 + [5] * 5, "households": [30, 20] + [0] * 8,
                "villages": [[110, [0, 1]]], "work_to": [20, 5], "school_to": [[10], [10], [10], [0]], "schools": [[[2, 5]], [[2, 5]], [[2, 5]], []],
                "work": [[3, 1]], "shop": [[3, 1]], "leisure": [[3, 1]], "errand": [[3, 1]]}
        return {"zones": [zone], "outside": [{"name": "外", "commuters": 3, "work_to": [3, 0], "points": [9]}], "distance_m": [[1, 2], [2, 1]],
                "roads_sha256": "x", "night": [110]}

    def test_a_good_town_passes_and_broken_ones_do_not(self):
        self.assertEqual(check_package.population_problems(self.town(), 10, "x"), [])
        for change, words in ((lambda t: t.update(roads_sha256="y"), "another road network"),
                              (lambda t: t["zones"][0]["villages"][0][1].append(10), "no such road point"),
                              (lambda t: t["zones"][0]["workers"].__setitem__(1, 1), "more students and workers than people"),
                              (lambda t: t["zones"][0]["schools"][1].clear(), "pupils but no school"),
                              (lambda t: t.update(night=[150]), "night-time total"),
                              (lambda t: t["zones"][0]["work_to"].pop(), "destinations do not fit")):
            town = self.town()
            change(town)
            problems = check_package.population_problems(town, 10, "x")
            self.assertTrue(any(words in p for p in problems), (words, problems))


if __name__ == "__main__":
    unittest.main()
