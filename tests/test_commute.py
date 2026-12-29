"""The opening question's answers, with made-up riders."""
import io
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "scenarios"))
import commute  # noqa: E402

HEAD = "set_out_s,from,to,usual_s,takes_s,spoiled\n"


def day(*rows):
    return io.StringIO(HEAD + "".join(f"{t},{a},{b},{was},{takes},{met}\n" for t, a, b, was, takes, met in rows))


class Commute(unittest.TestCase):
    where = {"甲站": "甲", "乙站": "乙"}

    def test_times_are_of_those_who_met_the_closure(self):
        met = [(8 * 3600, "甲站", "乙站", 1200, 2400 + 60 * i, 1) for i in range(60)]
        rest = [(8 * 3600 + 1799, "甲站", "乙站", 600, 600, 0)] * 60
        got = commute.together([day(*met, *rest)], self.where)
        self.assertEqual(got["甲"]["乙"], [None, None, None, [120, 50, 20, 45, 69, 93, 0], None, None])

    def test_who_never_arrives_counts_as_given_up_not_as_fast(self):
        rows = [(8 * 3600, "甲站", "乙站", 1200, 3000, 1)] * 60 + [(8 * 3600, "甲站", "乙站", 1200, "", 1)] * 20
        self.assertEqual(commute.together([day(*rows)], self.where)["甲"]["乙"][3], [80, 100, 20, 50, 50, 50, 25])

    def test_hardly_anybody_arrives(self):
        rows = [(8 * 3600, "甲站", "乙站", 1200, "", 1)] * 60 + [(8 * 3600, "甲站", "乙站", 1200, 3000, 1)] * 20
        self.assertEqual(commute.together([day(*rows)], self.where)["甲"]["乙"][3], [80, 100, 20, None, None, None, 75], "not the same as few riders")

    def test_nobody_met_it(self):
        rows = [(6.5 * 3600, "甲站", "乙站", 1200, 1200, 0)] * 60
        rows = [(int(r[0]), *r[1:]) for r in rows]
        self.assertEqual(commute.together([day(*rows)], self.where)["甲"]["乙"][0], [60, 0, 20, 20, 20, 20, 0])

    def test_few_riders_or_other_hours_say_nothing(self):
        few = [(8 * 3600, "甲站", "乙站", 1200, 1200, 0)] * 49
        late = [(9 * 3600 + 1800, "甲站", "乙站", 1200, 1200, 0)] * 99
        self.assertEqual(commute.together([day(*few, *late)], self.where), {})
        self.assertEqual(commute.together([day(*few), day(*few)], self.where), {}, "per day, not in all")

    def test_a_station_belongs_to_one_district(self):
        square = lambda x: {"rings": [[[x, 0], [x + 1, 0], [x + 1, 1], [x, 1]]]}
        self.assertEqual(commute.homes({"甲站": {"lon": 1.5, "lat": 0.5}}, {"甲": square(1), "乙": square(2)}), {"甲站": "甲"})
        with self.assertRaises(SystemExit):
            commute.homes({"丙站": {"lon": 9, "lat": 0.5}}, {"甲": square(1)})

    def test_bad_answers_are_found(self):
        about = {"seeds": 5, "slots": [0]}
        good = {"about": about, "pairs": {"甲": {"乙": [[60, 50, 20, 30, 40, 50, 1]]}}}
        self.assertEqual(commute.problems(good, {"甲", "乙"}), [])
        self.assertTrue(commute.problems(good, {"甲"}))
        self.assertTrue(commute.problems({"about": about, "pairs": {"甲": {"乙": [[60, 50, 20, 50, 40, 50, 1]]}}}, {"甲", "乙"}))


if __name__ == "__main__":
    unittest.main()
