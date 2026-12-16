"""Print COM15 output for N seconds without resetting the chip (unless --reset)."""
import sys, time
import serial
secs = float(sys.argv[1]) if len(sys.argv) > 1 else 20
s = serial.Serial(); s.port, s.baudrate, s.timeout = "COM15", 115200, 0.5
s.dtr = False; s.rts = False
for _ in range(20):
    try:
        s.open(); break
    except serial.SerialException:
        time.sleep(0.5)
if "--reset" in sys.argv:   # USB-Serial-JTAG: RTS pulse resets the chip
    s.rts = True; time.sleep(0.1); s.rts = False
print(f"[open={s.is_open}]", flush=True)
end = time.time() + secs
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
while time.time() < end:
    b = s.read(4096)
    if b:
        sys.stdout.write(b.decode("utf-8", "replace")); sys.stdout.flush()
