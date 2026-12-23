import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "pipeline/inventory"), str(ROOT / "scripts")]

import check_secrets  # noqa: E402
import mrt_od  # noqa: E402

FIXTURE = (ROOT / "data/fixtures/mrt_od_synthetic.csv").read_text("utf-8").splitlines()


class MrtOd(unittest.TestCase):
    def test_reports_one_sided_stations(self):
        s = mrt_od.summarise(mrt_od.read(FIXTURE))
        self.assertEqual(s["entry_only"], ["丙", "乙"])
        self.assertEqual(s["exit_only"], ["Z乙"])
        self.assertEqual(s["riders_by_date"], {"2000-01-01": 15})
        self.assertEqual(s["duplicates"], 0)

    def test_counts_duplicate_rows(self):
        self.assertEqual(mrt_od.summarise(mrt_od.read([*FIXTURE, FIXTURE[1]]))["duplicates"], 1)

    def test_rejects_other_columns(self):
        with self.assertRaises(ValueError):
            mrt_od.read(["a,b", "1,2"])


class Manifest(unittest.TestCase):
    def test_every_sample_is_traceable(self):
        manifests = sorted((ROOT / "data/manifests").glob("*.json"))
        samples = [s for m in manifests for s in json.loads(m.read_text("utf-8"))["samples"]]
        self.assertTrue(samples)
        self.assertEqual(len({s["id"] for s in samples}), len(samples))
        for s in samples:
            with self.subTest(s["id"]):
                self.assertTrue(s["url"].startswith("https://"))
                self.assertRegex(s["sha256"], r"^[0-9a-f]{64}$")
                self.assertRegex(s["downloaded"], r"^\d{4}-\d\d-\d\d$")
                self.assertTrue(s["licence"])


class Secrets(unittest.TestCase):
    def test_finds_filled_in_keys_only(self):
        name = "TDX_CLIENT_SECRET"
        self.assertEqual(check_secrets.find(f"{name}={'a' * 20}"), [name])
        self.assertEqual(check_secrets.find(f"{name}=\nTDX_CLIENT_ID=\n"), [])


if __name__ == "__main__":
    unittest.main()
