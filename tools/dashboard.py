"""Local dashboard for the voice recorder: connection, battery, recordings, downloads.

  python tools/dashboard.py            then open http://localhost:8765

Talks to the board over USB (COM15) with the devctl protocol. Listens on 127.0.0.1 only.
Downloaded files go to recordings/ next to this tools/ folder.
"""
import json
import threading
import time
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlparse

import serial

import devctl

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "recordings"
HOST, PORT = "127.0.0.1", 8765

port_lock = threading.Lock()          # one user of COM15 at a time
state_lock = threading.Lock()
state = {"connected": False, "error": "", "battery": None, "files": [], "updated": 0}
jobs = {}                             # name -> {"done": bytes, "size": bytes, "status": "running|ok|error", "msg": str}


def quiet_command(s, cmd, until, timeout=10.0):
    s.write((cmd + "\n").encode())
    lines = []
    while True:
        line = devctl.readline(s, timeout)
        lines.append(line)
        if line.startswith(until):
            return lines


def poll_once():
    """Ask the board for battery and the recording list. Skipped while a download holds the port."""
    if not port_lock.acquire(blocking=False):
        return
    try:
        s = devctl.open_port()
        try:
            bat = quiet_command(s, "BAT", ("@@OK", "@@ERR"))[-1]
            ls = quiet_command(s, "LS /sdcard/rec", ("@@OK", "@@ERR"))
        finally:
            s.close()
        files = []
        for line in ls:
            parts = line.split()
            if len(parts) == 4 and parts[0] == "@@LS" and parts[1] == "F" and parts[2].endswith(".opus"):
                files.append({"path": parts[2], "name": parts[2].rsplit("/", 1)[-1], "size": int(parts[3])})
        battery = None
        if bat.startswith("@@OK bat"):
            p = bat.split()
            battery = {"mv": int(p[2]), "pct": int(p[4].rstrip("%"))}
        with state_lock:
            state.update(connected=True, error="", battery=battery, files=files, updated=time.time())
    except serial.SerialException as e:
        msg = "Board not found on USB" if "FileNotFound" in str(e) or "could not open" in str(e) else str(e)
        with state_lock:
            state.update(connected=False, error=msg, updated=time.time())
    except Exception as e:  # board present but not answering (booting, busy)
        with state_lock:
            state.update(connected=False, error=f"Board not answering ({e})", updated=time.time())
    finally:
        port_lock.release()


def poller():
    while True:
        poll_once()
        time.sleep(3)


def download(path, name, size):
    job = jobs[name]
    with port_lock:
        try:
            s = devctl.open_port()
            try:
                want_crc = quiet_command(s, f"CRC {path}", ("@@OK", "@@ERR"))[-1].split()[2]
                data, retries = bytearray(), 0
                while len(data) < size:
                    try:
                        _, chunk = devctl._get_range(s, path, len(data), min(devctl.CHUNK, size - len(data)))
                        data += chunk
                        job["done"] = len(data)
                    except (TimeoutError, IOError):
                        retries += 1
                        if retries > 80:
                            raise
                        s.close(); time.sleep(0.5); s.open(); time.sleep(0.3)
            finally:
                s.close()
            if f"{zlib.crc32(data) & 0xFFFFFFFF:08x}" != want_crc:
                raise IOError("checksum mismatch")
            OUT.mkdir(exist_ok=True)
            tmp = OUT / (name + ".part")
            tmp.write_bytes(data)
            tmp.replace(OUT / name)
            job.update(status="ok", msg=f"{retries} retries")
        except Exception as e:
            job.update(status="error", msg=str(e))


def snapshot():
    with state_lock:
        st = json.loads(json.dumps(state))
    for f in st["files"]:
        local = OUT / f["name"]
        job = jobs.get(f["name"])
        if job and job["status"] == "running":
            f["status"], f["progress"] = "downloading", job["done"] / max(job["size"], 1)
        elif local.exists() and local.stat().st_size == f["size"]:
            f["status"] = "downloaded"
        else:
            f["status"] = "ready"
            if job and job["status"] == "error":
                f["error"] = job["msg"]
    st["files"].sort(key=lambda f: f["name"], reverse=True)
    st["age"] = time.time() - st["updated"] if st["updated"] else None
    return st


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, code, body, ctype="application/json"):
        data = body if isinstance(body, bytes) else body.encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        u = urlparse(self.path)
        if u.path == "/":
            self.send(200, PAGE, "text/html; charset=utf-8")
        elif u.path == "/api/status":
            self.send(200, json.dumps(snapshot()))
        elif u.path.startswith("/audio/"):
            name = Path(unquote(u.path[len("/audio/"):])).name     # no directory traversal
            f = OUT / name
            if f.suffix == ".opus" and f.exists():
                self.send(200, f.read_bytes(), "audio/ogg")
            else:
                self.send(404, "not found", "text/plain")
        else:
            self.send(404, "not found", "text/plain")

    def do_POST(self):
        u = urlparse(self.path)
        if u.path != "/api/download":
            return self.send(404, "not found", "text/plain")
        name = parse_qs(u.query).get("name", [""])[0]
        f = next((x for x in snapshot()["files"] if x["name"] == name), None)
        if not f:
            return self.send(404, json.dumps({"error": "unknown file"}))
        if jobs.get(name, {}).get("status") == "running":
            return self.send(409, json.dumps({"error": "already downloading"}))
        jobs[name] = {"done": 0, "size": f["size"], "status": "running", "msg": ""}
        threading.Thread(target=download, args=(f["path"], name, f["size"]), daemon=True).start()
        self.send(202, json.dumps({"ok": True}))


PAGE = """<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>Voice recorder</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  :root { --ok:#1a7f37; --warn:#9a6700; --bad:#cf222e; --line:#d0d7de; --muted:#57606a; }
  body { font: 15px/1.45 system-ui, sans-serif; max-width: 760px; margin: 32px auto; padding: 0 16px; color:#1f2328; }
  h1 { font-size: 20px; margin: 0 0 16px; }
  .bar { display:flex; gap:12px; flex-wrap:wrap; margin-bottom: 20px; }
  .pill { border:1px solid var(--line); border-radius: 8px; padding: 10px 14px; min-width: 150px; }
  .pill b { display:block; font-size: 16px; }
  .pill span { color: var(--muted); font-size: 13px; }
  .dot { display:inline-block; width:10px; height:10px; border-radius:50%; margin-right:6px; vertical-align: 1px; }
  table { width:100%; border-collapse: collapse; }
  td, th { text-align:left; padding: 10px 6px; border-bottom: 1px solid var(--line); vertical-align: middle; }
  th { font-size: 13px; color: var(--muted); font-weight: 600; }
  .tag { font-size: 12px; font-weight: 600; padding: 2px 8px; border-radius: 10px; white-space: nowrap; }
  .ready { background:#fff8c5; color: var(--warn); }
  .downloaded { background:#dafbe1; color: var(--ok); }
  .downloading { background:#ddf4ff; color:#0969da; }
  button { font: inherit; padding: 5px 12px; border-radius: 6px; border: 1px solid var(--line); background:#f6f8fa; cursor:pointer; }
  button:hover { background:#eef1f4; }
  progress { width: 110px; }
  audio { height: 32px; width: 220px; }
  .err { color: var(--bad); font-size: 13px; }
  .muted { color: var(--muted); }
</style></head><body>
<h1>Voice recorder</h1>
<div class="bar">
  <div class="pill"><span>Board</span><b id="conn">…</b></div>
  <div class="pill"><span>Battery</span><b id="bat">–</b></div>
  <div class="pill"><span>To download</span><b id="pending">–</b></div>
</div>
<p id="msg" class="muted"></p>
<table><thead><tr><th>Recording</th><th>Length</th><th>Status</th><th></th></tr></thead><tbody id="rows"></tbody></table>
<script>
const BITRATE_BYTES_PER_S = 20000 / 8;   // 20 kbps Opus: length estimated from size
function fmtName(n) {
  const m = n.match(/^(\\d{4})(\\d{2})(\\d{2})_(\\d{2})(\\d{2})(\\d{2})/);
  return m ? `${m[3]}/${m[2]}/${m[1]} ${m[4]}:${m[5]}` : n;
}
function fmtLen(bytes) {
  const s = Math.round(bytes / BITRATE_BYTES_PER_S);
  return s < 60 ? `~${s} s` : `~${Math.floor(s/60)} min ${String(s%60).padStart(2,'0')}`;
}
async function download(name) {
  await fetch('/api/download?name=' + encodeURIComponent(name), {method: 'POST'});
  refresh();
}
async function refresh() {
  let st;
  try { st = await (await fetch('/api/status')).json(); }
  catch { document.getElementById('conn').innerHTML = '<span class="dot" style="background:var(--bad)"></span>Dashboard stopped'; return; }
  const stale = st.age !== null && st.age > 15;
  const on = st.connected && !stale;
  document.getElementById('conn').innerHTML =
    `<span class="dot" style="background:${on ? 'var(--ok)' : 'var(--bad)'}"></span>${on ? 'Connected' : 'Not connected'}`;
  document.getElementById('msg').textContent = on ? '' : (st.error || 'Waiting for the board…') +
    (st.files.length ? ' — showing the last list seen.' : '');
  document.getElementById('bat').textContent = st.battery ? `${st.battery.pct}% (${(st.battery.mv/1000).toFixed(2)} V)` : '–';
  const pending = st.files.filter(f => f.status !== 'downloaded').length;
  document.getElementById('pending').textContent = st.files.length ? pending : '–';
  document.getElementById('rows').innerHTML = st.files.map(f => {
    let status, action = '';
    if (f.status === 'downloading') {
      status = `<span class="tag downloading">Downloading</span>`;
      action = `<progress max="1" value="${f.progress}"></progress>`;
    } else if (f.status === 'downloaded') {
      status = `<span class="tag downloaded">Downloaded</span>`;
      action = `<audio controls preload="none" src="/audio/${encodeURIComponent(f.name)}"></audio>`;
    } else {
      status = `<span class="tag ready">Ready to download</span>` + (f.error ? `<div class="err">Failed: ${f.error}</div>` : '');
      action = on ? `<button onclick="download('${f.name}')">Download</button>` : '';
    }
    return `<tr><td>${fmtName(f.name)}<div class="muted" style="font-size:12px">${f.name}</div></td>
            <td>${fmtLen(f.size)}</td><td>${status}</td><td>${action}</td></tr>`;
  }).join('') || '<tr><td colspan="4" class="muted">No recordings yet.</td></tr>';
}
refresh();
setInterval(refresh, 2000);
</script></body></html>"""


if __name__ == "__main__":
    import webbrowser
    url = f"http://localhost:{PORT}"
    import socket
    # On Windows a second server can bind the same port (SO_REUSEADDR), and two copies
    # would fight over COM15, so probe for a running one instead of relying on bind errors.
    with socket.socket() as probe:
        probe.settimeout(0.5)
        already = probe.connect_ex((HOST, PORT)) == 0
    if already:
        webbrowser.open(url)
        raise SystemExit(0)
    server = ThreadingHTTPServer((HOST, PORT), Handler)
    threading.Thread(target=poller, daemon=True).start()
    print(f"Dashboard on {url}  (close this window to stop)")
    webbrowser.open(url)
    server.serve_forever()
