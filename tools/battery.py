"""How long the battery lasts, measured by the recorder itself.

  python tools/battery.py start          log the battery once a minute on the memory card
  python tools/battery.py report [FILE]  hours per use, and the measured charge curve
  python tools/battery.py stop           stop logging; the file stays on the card

Charge fully, "start", unplug, record (or leave it idle) until it switches off, plug in, "report".
"""
import statistics
import sys
from itertools import groupby
from pathlib import Path

CARD_FILE = "/sdcard/battery.csv"
NAMES = {"rec": "recording", "idle": "idle"}
PERCENT = (100, 85, 70, 55, 40, 25, 12, 3, 0)
FULL_MV = 4000  # a run that starts lower was not fully charged
MIN_S = 600
TURN_MV = 80  # a rise like this only comes from a wall charger, which the recorder cannot see
EMPTY_MV = 3600  # no recorder switches itself off above this


def read(text):
    """[(seconds since it was switched on, state, millivolts)]; a line cut by the power loss is skipped."""
    rows = []
    for line in text.splitlines(keepends=True):
        f = line.strip().split(",")
        if line.endswith("\n") and len(f) == 4 and f[1].isdigit() and f[3].isdigit() and f[2] in ("on", "usb", *NAMES):
            rows.append((int(f[1]), f[2], int(f[3])))
    return rows


def falling(points):
    """The stretches in which the battery went down, without the time on a wall charger in between."""
    legs, start, low = [], 0, 0
    charging = False
    # The middle of three neighbours, so that one odd reading changes nothing.
    level = [statistics.median(mv for _, mv in points[max(i - 1, 0) : i + 2]) for i in range(len(points))]
    for i, mv in enumerate(level):
        if charging:
            top = max(top, mv)
            if mv >= top - 10:  # full and still plugged in counts as charging
                start = i
            elif mv <= top - 30:
                charging, low = False, i
        elif mv <= level[low]:
            low = i
        elif mv >= level[low] + TURN_MV:
            legs.append(points[start : low + 1])
            charging, start, top = True, i, mv
    if not charging:
        legs.append(points[start:])
    return legs


def runs(rows):
    """Stretches of one use on battery: (state, [(seconds, millivolts)], lasted until the battery was empty)."""
    boot, tagged = 0, []
    for i, (up, state, mv) in enumerate(rows):
        boot += state == "on" or (i > 0 and up < rows[i - 1][0])
        if state != "on":
            tagged.append((boot, state, up, mv))
    groups = [(k, [(up, mv) for _, _, up, mv in g]) for k, g in groupby(tagged, key=lambda r: r[:2])]
    out = []
    for i, ((boot, state), points) in enumerate(groups):
        if state == "usb":
            continue
        last_of_boot = i + 1 == len(groups) or groups[i + 1][0][0] != boot
        for leg in falling(points):
            empty = last_of_boot and leg[-1] == points[-1] and leg[-1][1] <= EMPTY_MV
            if leg[-1][0] - leg[0][0] >= MIN_S:
                out.append((state, leg, empty))
    return out


def curve(points):
    """[(millivolts, percent)], taking the time left as the charge left."""
    start, end = points[0][0], points[-1][0]
    out = []
    for pct in PERCENT:
        at = start + (end - start) * (100 - pct) / 100
        near = sorted(points, key=lambda p: abs(p[0] - at))[:5]
        out.append((round(statistics.median(mv for _, mv in near)), pct))
    return out


def report(text):
    found = runs(read(text))
    if not found:
        return "Nothing measured on battery yet (at least 10 minutes are needed)."
    out = []
    for state, points, empty in found:
        minutes = (points[-1][0] - points[0][0]) // 60
        end = "until it switched off" if empty else "stopped before the battery was empty"
        out.append(f"{NAMES[state]}: {minutes // 60} h {minutes % 60:02d} min, {points[0][1]} to {points[-1][1]} mV, {end}")
        if empty and points[0][1] >= FULL_MV:
            out.append("  curve: " + ", ".join(f"{{{mv}, {pct}}}" for mv, pct in curve(points)))
    return "\n".join(out)


def main(argv):
    if argv[:1] == ["report"] and len(argv) == 2:
        print(report(Path(argv[1]).read_text(encoding="utf-8", errors="replace")))
        return 0
    if argv not in (["start"], ["stop"], ["report"]):
        print(__doc__)
        return 1
    import devctl

    s = devctl.open_port()
    if argv == ["report"]:
        file = devctl.get(s, CARD_FILE, Path(__file__).resolve().parents[1] / "recordings")
        print(report(file.read_text(encoding="utf-8", errors="replace")))
        return 0
    reply = devctl.command(s, "BATLOG ON" if argv == ["start"] else "BATLOG OFF")
    return int(reply[-1].startswith("@@ERR"))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
