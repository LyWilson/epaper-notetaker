"""Laptop side of the device maintenance console (COM15).

  python tools/devctl.py ls                 list SD card
  python tools/devctl.py info               SD size / free
  python tools/devctl.py format             FAT32 format (asks to type YES)
  python tools/devctl.py rec SECONDS GAIN   record stereo WAV on the SD
  python tools/devctl.py get PATH OUTDIR    download a file, verify CRC
  python tools/devctl.py time               set board clock to laptop local time
  python tools/devctl.py recopus SECONDS    record with the real Opus recorder
  python tools/devctl.py recstart           start recording and return (power-cut test)
  python tools/devctl.py failafter BYTES    make recorder writes fail after BYTES (0 = off)
"""
import sys
import time
import zlib
from pathlib import Path

import serial

PORT = "COM15"


def open_port() -> serial.Serial:
    s = serial.Serial()
    s.port, s.baudrate, s.timeout = PORT, 115200, 2
    s.dtr = False  # avoid resetting the chip on open
    s.rts = False
    s.open()
    time.sleep(0.3)
    s.reset_input_buffer()
    return s


def readline(s: serial.Serial, timeout: float) -> str:
    end = time.time() + timeout
    while time.time() < end:
        raw = s.readline()
        if raw:
            line = raw.decode("utf-8", "replace").strip()
            if line.startswith("@@"):
                return line
    raise TimeoutError("no reply from device")


def command(s, cmd: str, until=("@@OK", "@@ERR", "@@PONG", "@@SD"), timeout=10.0) -> list[str]:
    s.write((cmd + "\n").encode())
    lines = []
    while True:
        line = readline(s, timeout)
        lines.append(line)
        print(line)
        if line.startswith(until):
            return lines


CHUNK = 16384


def _get_range(s, path: str, off: int, length: int) -> tuple[int, bytes]:
    s.reset_input_buffer()
    s.write(f"GET {path} {off} {length}\n".encode())
    head = readline(s, 10)
    if not head.startswith("@@FILE"):
        raise RuntimeError(head)
    _, name, total, roff, rlen = head.split(" ")
    rlen = int(rlen)
    s.timeout = 3
    data = bytearray()
    while len(data) < rlen:
        chunk = s.read(rlen - len(data))
        if not chunk:
            raise TimeoutError(f"stalled at {off + len(data)}")
        data += chunk
    tail = readline(s, 5)
    if (zlib.crc32(data) & 0xFFFFFFFF) != int(tail.split()[1], 16):
        raise IOError("chunk crc mismatch")
    return int(total), bytes(data)


def get(s, path: str, outdir: Path) -> Path:
    """Chunked download with per-chunk CRC and retries, then whole-file CRC check."""
    reply = command(s, f"CRC {path}", until=("@@OK", "@@ERR"))[-1]
    if reply.startswith("@@ERR"):
        raise RuntimeError(reply)
    _, _, want_crc, _, size = reply.split()
    size, data, retries = int(size), bytearray(), 0
    while len(data) < size:
        try:
            _, chunk = _get_range(s, path, len(data), min(CHUNK, size - len(data)))
            data += chunk
        except (TimeoutError, IOError) as e:
            retries += 1
            if retries > 80:
                raise
            print(f"retry at {len(data)}: {e}")
            s.close(); time.sleep(0.5); s.open(); time.sleep(0.3)
    ok = f"{zlib.crc32(data) & 0xFFFFFFFF:08x}" == want_crc
    outdir.mkdir(parents=True, exist_ok=True)
    dest = outdir / path.rsplit("/", 1)[-1]
    dest.write_bytes(data)
    print(f"saved {dest.name} ({size} bytes), crc {'ok' if ok else 'MISMATCH'}, retries {retries}")
    if not ok:
        sys.exit(2)
    return dest


def main(argv):
    if not argv:
        print(__doc__)
        return 1
    s = open_port()
    cmd = argv[0]
    if cmd == "ls":
        command(s, "LS", until=("@@OK", "@@ERR"))
    elif cmd == "info":
        command(s, "INFO")
    elif cmd == "bat":
        command(s, "BAT", until=("@@OK", "@@ERR"))
    elif cmd == "ping":
        command(s, "PING")
    elif cmd == "format":
        if input("Type YES to erase the SD card: ") != "YES":
            print("cancelled")
            return 1
        command(s, "FORMAT YES", timeout=120)
    elif cmd == "rec":
        command(s, f"REC {argv[1]} {argv[2]}", until=("@@OK", "@@ERR"), timeout=int(argv[1]) + 30)
    elif cmd == "time":
        t = time.localtime()
        command(s, f"TIME {t.tm_year} {t.tm_mon} {t.tm_mday} {t.tm_hour} {t.tm_min} {t.tm_sec} {(t.tm_wday + 1) % 7}")
    elif cmd == "recopus":
        command(s, f"RECOPUS {argv[1]}", until=("@@OK", "@@ERR"), timeout=int(argv[1]) + 30)
    elif cmd == "recstart":
        command(s, "RECSTART", until=("@@STARTED", "@@ERR"))
    elif cmd == "failafter":
        command(s, f"FAILAFTER {argv[1]}")
    elif cmd == "get":
        get(s, argv[1], Path(argv[2]))
    else:
        print(__doc__)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
