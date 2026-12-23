"""Fail when a tracked file holds something that looks like a filled-in key."""
import re
import subprocess
import sys
from pathlib import Path

PATTERN = re.compile(
    r"(TDX_CLIENT_(?:ID|SECRET)|client_secret|api[_-]?key)[\"']?[ \t]*[=:][ \t]*[\"']?([A-Za-z0-9_\-]{12,})", re.I
)


def find(text: str) -> list[str]:
    """Names of the settings that have a value; never the value itself."""
    return [m.group(1) for m in PATTERN.finditer(text)]


def main() -> int:
    root = Path(__file__).resolve().parents[1]
    names = subprocess.run(["git", "ls-files", "-z"], cwd=root, capture_output=True, check=True).stdout
    bad = 0
    for name in filter(None, names.decode().split("\0")):
        path = root / name
        if path.name == ".env":
            print(f"{name}: .env must not be committed")
            bad += 1
        for key in find(path.read_text("utf-8", errors="ignore")):
            print(f"{name}: {key} has a value")
            bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
