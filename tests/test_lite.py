"""How the quick guess of a new bus is held against the full model, with made-up numbers."""
import hashlib
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "pipeline" / "lite"))
import against_full  # noqa: E402


def quick(i, riders):
    return {"id": f"made_up_{i:02}", "stops": 9, "headway_min": 10, "metres": [4_000, 4_100], "covered_percent": 20, "riders": riders, "instead": [10, 20, 70]}


def full(riders):
    return {"riders": riders, "fewer_by_vehicle": 5}


class Compare(unittest.TestCase):
    def test_the_range_is_that_of_lines_held_out(self):
        lines = against_full.merge([quick(1, 100), quick(2, 100), quick(3, 200)], {"made_up_01": full(900), "made_up_02": full(85), "made_up_03": full(222)}, {"made_up_02", "made_up_03"})
        self.assertEqual([x["ratio"] for x in lines], [9.0, 0.85, 1.11])
        self.assertEqual(against_full.spread(lines), {"low": 0.8, "high": 1.2, "lines": 2})

    def test_round_bounds_stay(self):
        self.assertEqual(against_full.bounds([0.7, 1.1, 1.3]), (0.7, 1.3))

    def test_files_must_belong_together(self):
        lines = against_full.merge([quick(i, 100) for i in range(8)], {f"made_up_{i:02}": full(100 + i) for i in range(8)}, {f"made_up_{i:02}" for i in range(8)})
        data = {"town": {"zones": 500, "sha256": hashlib.sha256(b"town").hexdigest()}, "range": against_full.spread(lines), "lines": lines}
        self.assertEqual(against_full.problems(data, b"town", 9), [])
        self.assertTrue(against_full.problems(data, b"other", 9))
        self.assertTrue(against_full.problems(data, b"town", 16_000_000))
        self.assertTrue(against_full.problems({**data, "range": {"low": 0.9, "high": 1.1, "lines": 8}}, b"town", 9))
        self.assertTrue(against_full.problems({**data, "lines": lines[:7], "range": against_full.spread(lines[:7])}, b"town", 9))
        self.assertTrue(against_full.problems({**data, "town": {**data["town"], "zones": 900}}, b"town", 9))


if __name__ == "__main__":
    unittest.main()
