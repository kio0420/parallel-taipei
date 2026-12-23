"""Download the files listed in a manifest into data/cache/.

    python3 pipeline/inventory/fetch_samples.py [id ...]                # small samples
    python3 pipeline/inventory/fetch_samples.py --manifest metro.json   # T05 input, 630 MB

Prints the SHA-256 of each file. Live feeds and republished files change, so a hash that
differs from the manifest is reported, not treated as an error. No key is needed.
"""
import hashlib
import json
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / "data" / "cache"


def main(wanted: list[str]) -> int:
    manifest = "sources.json"
    if wanted[:1] == ["--manifest"]:
        manifest, wanted = wanted[1], wanted[2:]
    CACHE.mkdir(parents=True, exist_ok=True)
    failed = 0
    for s in json.loads((ROOT / "data/manifests" / manifest).read_text("utf-8"))["samples"]:
        if wanted and s["id"] not in wanted:
            continue
        headers = {"User-Agent": "parallel-taipei-inventory/0.1"}
        if s["bytes_requested"]:
            headers["Range"] = f"bytes={s['bytes_requested']}"
        try:
            req = urllib.request.Request(s["url"], headers=headers)
            with urllib.request.urlopen(req, timeout=60) as resp:
                body = resp.read()
        except OSError as e:
            print(f"{s['id']}: FAILED {e}")
            failed += 1
            continue
        (CACHE / s["file"]).write_bytes(body)
        same = hashlib.sha256(body).hexdigest() == s["sha256"]
        print(f"{s['id']}: {len(body)} bytes, {'same as' if same else 'differs from'} manifest")
        time.sleep(1)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
