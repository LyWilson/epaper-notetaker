"""Cut the merged firmware into the pieces of site/manifest.json, leaving out the recorder's settings.
  python tools/site_firmware.py recorder.bin [folder]   (folder: site)
The merged file is blank where the settings are, so writing it whole erases the Bluetooth pairings."""
import csv
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def settings():
    lines = (ROOT / "firmware/partitions.csv").read_text(encoding="utf-8").splitlines()
    rows = [[c.strip() for c in r] for r in csv.reader(l for l in lines if l.strip() and not l.startswith("#"))]
    return [(int(r[3], 0), int(r[3], 0) + int(r[4], 0)) for r in rows if r[1] == "data"]


def cut(merged):
    """{file name: (offset, bytes)}; stops if a piece would touch the settings or something would be lost."""
    kept = settings()
    parts = json.loads((ROOT / "site/manifest.json").read_text(encoding="utf-8"))["builds"][0]["parts"]
    starts = [p["offset"] for p in parts] + [a for a, _ in kept] + [len(merged)]
    out, rest = {}, bytearray(merged)
    for p in parts:
        a = p["offset"]
        if any(s <= a < e for s, e in kept):
            sys.exit(f"{p['path']} would overwrite the recorder's settings")
        b = min((s for s in starts if s > a), default=a)
        out[p["path"]] = (a, merged[a:b])
        rest[a:b] = b"\xff" * (b - a)
    if any(not d.strip(b"\xff") for _, d in out.values()) or rest.strip(b"\xff"):
        sys.exit("the firmware does not match site/manifest.json")
    return out


if __name__ == "__main__":
    folder = Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / "site"
    for name, (offset, data) in cut(Path(sys.argv[1]).read_bytes()).items():
        (folder / name).write_bytes(data)
        print(f"{name}: {len(data)} bytes at {offset:#x}")
