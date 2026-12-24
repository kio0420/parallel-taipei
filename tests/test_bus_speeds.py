import sys
import unittest
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "validation"))
import bus_speeds  # noqa: E402
import bus_ways  # noqa: E402


class BusSpeeds(unittest.TestCase):
    # A: 0 to 1, 100 m, both ways. B: 1 to 2, 200 m, one way. C: 0 to 2, 900 m, one way.
    ROADS = [
        [0, 1, 1000, 0, -1, 0, [1, 36, 3], [1, 36, 3], []],
        [1, 2, 2000, 0, -1, 0, [1, 36, 3], 0, []],
        [0, 2, 9000, 0, -1, 0, [1, 36, 3], 0, []],
    ]

    def roads(self):
        class Fake:
            roads = self.ROADS
            out = defaultdict(list, {0: [(0, True, 1, 100.0), (2, True, 2, 900.0)], 1: [(1, True, 2, 200.0), (0, False, 0, 100.0)]})

        return Fake()

    def test_the_shortest_way_with_parts_of_the_first_and_last_road(self):
        self.assertEqual(bus_ways.way(self.roads(), [(0, 0, 40.0)], [(0, 1, 50.0)], 1000), [[0, True, 60.0], [1, True, 50.0]])

    def test_never_against_a_one_way_road(self):
        self.assertIsNone(bus_ways.way(self.roads(), [(0, 1, 150.0)], [(0, 1, 50.0)], 1000))
        self.assertEqual(bus_ways.way(self.roads(), [(0, 0, 80.0)], [(0, 0, 20.0)], 1000), [[0, False, 60.0]])

    def test_links_are_numbered_like_in_the_simulator(self):
        number = bus_speeds.link_numbers(self.ROADS)
        self.assertEqual(number, {(0, 1): 0, (0, 0): 1, (1, 1): 2, (2, 1): 3})

    def test_score(self):
        times = {w: [10_000, 10_000, 20_000, 90_000] for w in bus_speeds.WINDOWS}
        legs = [["a", "b", "calibration", [[0, 1, 50], [1, 1, 200]], {"am": 70, "noon": 35, "pm": 35}, "0,0"]] * 20
        got = bus_speeds.score(legs, times, bus_speeds.link_numbers(self.ROADS), self.ROADS)
        self.assertEqual((got["am"]["median_error"], got["noon"]["total_model_over_real"]), (0.5, 1.0))
        self.assertEqual((got["am"]["blocks"], got["am"]["median_block_error"]), (1, 0.5))

    def test_errors_of_single_legs_cancel_in_a_block_but_few_legs_do_not_count(self):
        leg = lambda seconds, block: ["a", "b", "calibration", [[0, 1, 100]], {"am": seconds}, block]
        legs = [leg(10, "0,0"), leg(30, "0,0")] * 10 + [leg(10, "1,0")] * 19
        got = bus_speeds.by_block(legs, [10_000] * 4, bus_speeds.link_numbers(self.ROADS), self.ROADS, "am")
        self.assertEqual(got, [0.0])


if __name__ == "__main__":
    unittest.main()
