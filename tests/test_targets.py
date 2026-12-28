import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "validation"))
import targets  # noqa: E402

SPEC = "### 7.2 目標\n\n| 指標 | 目標 |\n|---|---|\n| 甲 | 誤差 5% 以下 |\n| 乙 | 85% 以上 |\n\n### 7.3 標籤\n\n| 丙 | 別的表 |\n"


def data():
    return {
        "aims": {"甲": {"text": "誤差 5% 以下", "most": 5, "unit": "%"}, "乙": {"text": "85% 以上", "least": 85, "unit": "%"}},
        "targets": [
            {"metric": "甲", "what": "好的", "value": 5, "note": "剛好", "section": "一"},
            {"metric": "甲", "what": "差的", "value": 5.1, "note": "超過", "section": "一"},
            {"metric": "乙", "what": "沒有的", "missing": "沒有資料", "section": "二"},
        ],
        "others": [{"what": "其他", "model": "1", "real": "2", "note": "少", "section": "二"}],
    }


def document(d):
    return f"# 檢驗\n\n{targets.BEGIN}\n{targets.tables(d)}\n{targets.END}\n\n## 一\n\n### 二\n"


class Targets(unittest.TestCase):
    def test_the_number_decides(self):
        most, least, below = {"most": 20}, {"least": 85}, {"below": 5}
        got = [targets.label({"what": "", "value": v}, a) for v, a in
               ((20, most), (20.1, most), (85, least), (84.9, least), (4.9, below), (5, below))]
        self.assertEqual(got, ["已檢驗", "未達標"] * 3)

    def test_fitted_numbers_and_missing_ones_prove_nothing(self):
        self.assertEqual(targets.label({"what": "", "value": 0.1, "fitted": True}, {"most": 5}), "未驗證")
        self.assertEqual(targets.label({"what": "", "missing": "沒有"}, {"most": 5}), "未驗證")
        for row in ({"what": ""}, {"what": "", "value": 1, "missing": "沒有"}):
            with self.assertRaises(SystemExit):
                targets.label(row, {"most": 5})

    def test_missed_ones_come_first(self):
        self.assertEqual([r["what"] for r in targets.rows(data())], ["差的", "沒有的", "好的"])

    def test_all_is_well(self):
        self.assertEqual(targets.problems(data(), SPEC, document(data())), [])

    def test_no_aim_can_be_dropped_or_made_easier(self):
        d = data()
        d["targets"].pop()
        self.assertEqual(targets.problems(d, SPEC, document(d)), ["nothing about 乙"])
        d = data()
        d["aims"]["甲"]["text"] = "誤差 9% 以下"
        self.assertEqual(targets.problems(d, SPEC, document(d)), ["the aims are not those of SPEC 7.2", "甲: 5 is not in the words of the aim"])

    def test_the_number_must_be_that_of_the_words(self):
        d = data()
        d["aims"]["甲"]["most"] = 50
        self.assertEqual(targets.problems(d, SPEC, document(d)), ["甲: 50 is not in the words of the aim"])

    def test_the_document_must_follow_the_list(self):
        old = document(data())
        d = data()
        d["targets"][0]["value"] = 4
        self.assertEqual(len(targets.problems(d, SPEC, old)), 1)
        self.assertEqual(len(targets.problems(data(), SPEC, old.replace("### 二", "### 三"))), 2)


if __name__ == "__main__":
    unittest.main()
