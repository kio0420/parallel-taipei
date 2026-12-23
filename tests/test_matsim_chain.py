import csv
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/matsim-crosscheck"))

import compare  # noqa: E402


class Chain(unittest.TestCase):
    """The SPEC 5.1 formula against MATSim's recorded run, car by car."""

    def test_formula_matches_matsim(self):
        got = [[0] * compare.CARS for _ in range(4)]
        with open(ROOT / "tests/toy-cities/chain/matsim_leave.csv") as f:
            for row in csv.DictReader(f):
                got[int(row["link"][1:])][int(row["vehicle"])] = int(row["time"])
        for link, (a, b) in enumerate(zip(got, compare.reference(), strict=True)):
            with self.subTest(link=link):
                self.assertLessEqual(max(abs(x - y) for x, y in zip(a, b, strict=True)), 10)

    def test_queue_reaches_the_first_link_and_capacity_holds(self):
        leave = compare.reference()
        last_release = compare.START + 2 * (compare.CARS - 1)
        self.assertGreater(leave[0][-1], last_release + 600)
        gaps = [b - a for a, b in zip(leave[3], leave[3][1:])]
        self.assertGreaterEqual(min(gaps), 3600 / 600 - 1e-6)


if __name__ == "__main__":
    unittest.main()
