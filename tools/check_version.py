"""The app and the recorder share one version number.
  python tools/check_version.py [v1.1.0]   -> fails if they differ (or differ from the tag)"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
found = {
    "app": re.search(r'^version = "(.+?)"', (ROOT / "app/Cargo.toml").read_text(encoding="utf-8"), re.M)[1],
    "firmware": re.search(r'PROJECT_VER "(.+?)"', (ROOT / "firmware/CMakeLists.txt").read_text(encoding="utf-8"))[1],
}
if len(sys.argv) > 1:
    found["tag"] = sys.argv[1].removeprefix("v")
print(found)
sys.exit(len(set(found.values())) != 1)
