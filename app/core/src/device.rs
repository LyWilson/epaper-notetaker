//! The recorder's line protocol (`firmware/main/devctl.c`), over USB here or Bluetooth in `ble`.
//!
//! Replies start with `@@`. File bytes follow a `@@FILE` header directly, so all reads go
//! through one buffer.
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;

/// USB ids of the ESP32-S3's built-in USB serial port.
const ESP_VID: u16 = 0x303A;
const ESP_PID: u16 = 0x1001;
const CHUNK: usize = 16 * 1024;
const MAX_RETRIES: usize = 80;
pub const REC_DIR: &str = "/sdcard/rec";

pub trait Link: Read + Write + Send {}
impl<T: Read + Write + Send> Link for T {}
type Opener = Box<dyn FnMut() -> Result<Box<dyn Link>> + Send>;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RemoteFile {
    pub path: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Battery {
    pub mv: u32,
    pub pct: u8,
}

/// Answer to `STATUS`, which firmware 1.0 does not have.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FwStatus {
    pub version: String,
    /// File being written right now, if any.
    pub recording: Option<String>,
    /// It can be paired over Bluetooth.
    pub bluetooth: bool,
}

/// An unfinished copy. Kept so that a lost connection, or plugging the cable in, does not start it over.
pub struct Partial {
    path: String,
    crc: u32,
    size: usize,
    data: Vec<u8>,
}

pub struct Board {
    /// Connected over Bluetooth.
    pub wireless: bool,
    /// Asked between blocks; true ends the copy with `GiveWay` because there is a better connection.
    pub give_way: Option<Box<dyn FnMut() -> bool + Send>>,
    open: Opener,
    link: Box<dyn Link>,
    rx: Vec<u8>,
}

/// Ports that could be the recorder. Other ESP32-S3 boards share these ids, so callers still `ping`.
pub fn candidate_ports() -> Vec<String> {
    let mut names: Vec<String> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter(
            |p| matches!(&p.port_type, serialport::SerialPortType::UsbPort(u) if u.vid == ESP_VID && u.pid == ESP_PID),
        )
        .map(|p| p.port_name)
        // macOS lists every port twice; the cu.* one does not wait for a carrier.
        .filter(|n| !n.starts_with("/dev/tty."))
        .collect();
    names.sort();
    names
}

impl Board {
    pub fn open_port(name: &str) -> Result<Self> {
        let name = name.to_string();
        Self::with_opener(Box::new(move || {
            let port = serialport::new(&name, 115_200)
                .timeout(Duration::from_millis(100))
                .dtr_on_open(false) // DTR would reset the chip
                .open()
                .with_context(|| format!("cannot open {name}"))?;
            std::thread::sleep(Duration::from_millis(300));
            let _ = port.clear(serialport::ClearBuffer::Input);
            Ok(Box::new(port) as Box<dyn Link>)
        }))
    }

    pub fn with_opener(mut open: Opener) -> Result<Self> {
        let link = open()?;
        Ok(Self { wireless: false, give_way: None, open, link, rx: Vec::new() })
    }

    fn reopen(&mut self) -> Result<()> {
        // Windows refuses to open a port twice, so let go of the old handle first.
        self.link = Box::new(std::io::Cursor::new(Vec::new()));
        self.rx.clear();
        std::thread::sleep(Duration::from_millis(500));
        self.link = (self.open)()?;
        Ok(())
    }

    fn send(&mut self, cmd: &str) -> Result<()> {
        self.rx.clear();
        self.link.write_all(format!("{cmd}\n").as_bytes())?;
        self.link.flush()?;
        Ok(())
    }

    /// Pull whatever is available into the buffer; false when nothing came.
    fn fill(&mut self) -> Result<bool> {
        let mut b = [0u8; 4096];
        match self.link.read(&mut b) {
            Ok(0) => {
                std::thread::sleep(Duration::from_millis(5));
                Ok(false)
            }
            Ok(n) => {
                self.rx.extend_from_slice(&b[..n]);
                Ok(true)
            }
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Next `@@` line. Anything else (blank lines, boot noise) is skipped.
    fn line(&mut self, timeout: Duration) -> Result<String> {
        let end = Instant::now() + timeout;
        loop {
            while let Some(i) = self.rx.iter().position(|&c| c == b'\n') {
                let raw: Vec<u8> = self.rx.drain(..=i).collect();
                let s = String::from_utf8_lossy(&raw).trim().to_string();
                if s.starts_with("@@") {
                    return Ok(s);
                }
            }
            if Instant::now() >= end {
                bail!("no reply from the recorder");
            }
            self.fill()?;
        }
    }

    fn exact(&mut self, n: usize, stall: Duration) -> Result<Vec<u8>> {
        let mut last = Instant::now();
        while self.rx.len() < n {
            if self.fill()? {
                last = Instant::now();
            } else if last.elapsed() > stall {
                bail!("transfer stalled at {} of {n} bytes", self.rx.len());
            }
        }
        Ok(self.rx.drain(..n).collect())
    }

    /// Send a command and collect lines up to and including the final one.
    fn command(&mut self, cmd: &str, timeout: Duration) -> Result<Vec<String>> {
        self.send(cmd)?;
        let mut out = Vec::new();
        loop {
            let l = self.line(timeout)?;
            let done = ["@@OK", "@@ERR", "@@PONG", "@@SD"].iter().any(|p| l.starts_with(p));
            out.push(l);
            if done {
                return Ok(out);
            }
        }
    }

    fn ok(&mut self, cmd: &str, timeout: Duration) -> Result<String> {
        let last = self.command(cmd, timeout)?.pop().unwrap_or_default();
        if last == RECORDING {
            return Err(Busy.into());
        }
        if last.starts_with("@@ERR") {
            bail!("recorder: {}", last.trim_start_matches("@@ERR").trim());
        }
        Ok(last)
    }

    pub fn ping(&mut self) -> Result<()> {
        match self.command("PING", Duration::from_secs(2))?.last() {
            Some(l) if l == "@@PONG" => Ok(()),
            other => bail!("unexpected answer {other:?}"),
        }
    }

    pub fn battery(&mut self) -> Result<Battery> {
        let l = self.ok("BAT", Duration::from_secs(5))?; // @@OK bat 3987 mV 88%
        let p: Vec<&str> = l.split_whitespace().collect();
        let mv = p.get(2).and_then(|s| s.parse().ok());
        let pct = p.get(4).and_then(|s| s.trim_end_matches('%').parse().ok());
        match (mv, pct) {
            (Some(mv), Some(pct)) => Ok(Battery { mv, pct }),
            _ => bail!("bad battery answer: {l}"),
        }
    }

    /// `None` on firmware 1.0, which does not know the command.
    pub fn status(&mut self) -> Result<Option<FwStatus>> {
        let l = self.command("STATUS", Duration::from_secs(5))?.pop().unwrap_or_default();
        if l.starts_with("@@ERR") {
            return Ok(None);
        }
        let p: Vec<&str> = l.split_whitespace().collect(); // @@OK status 1.1.0 rec - ble
        match p[..] {
            [_, "status", version, "rec", rec, ref more @ ..] => Ok(Some(FwStatus {
                version: version.into(),
                recording: (rec != "-").then(|| rec.to_string()),
                bluetooth: more.contains(&"ble"),
            })),
            _ => bail!("bad status answer: {l}"),
        }
    }

    /// Recordings waiting on the card, oldest first. Copied ones were moved to /sdcard/sent.
    pub fn recordings(&mut self) -> Result<Vec<RemoteFile>> {
        self.send(&format!("LS {REC_DIR}"))?;
        let mut out = Vec::new();
        loop {
            let l = self.line(Duration::from_secs(10))?;
            if l.starts_with("@@OK") {
                break;
            }
            if l.starts_with("@@ERR sd mount") {
                return Err(NoCard.into());
            }
            // A new card has no folder yet: that is an "@@ERR cannot open", still followed by "@@OK".
            out.extend(parse_ls(&l));
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    pub fn set_clock(&mut self, t: chrono::DateTime<chrono::Local>) -> Result<()> {
        use chrono::{Datelike, Timelike};
        self.ok(
            &format!(
                "TIME {} {} {} {} {} {} {}",
                t.year(),
                t.month(),
                t.day(),
                t.hour(),
                t.minute(),
                t.second(),
                t.weekday().num_days_from_sunday()
            ),
            Duration::from_secs(5),
        )
        .map(drop)
    }

    /// Accept a new computer over Bluetooth for the next minute. Only works over the cable.
    pub fn allow_pairing(&mut self) -> Result<()> {
        self.ok("PAIR", Duration::from_secs(5)).map(drop)
    }

    fn crc(&mut self, path: &str) -> Result<(u32, u64)> {
        let l = self.ok(&format!("CRC {path}"), Duration::from_secs(60))?; // @@OK crc 1a2b3c4d size 123
        let p: Vec<&str> = l.split_whitespace().collect();
        let crc = p.get(2).and_then(|s| u32::from_str_radix(s, 16).ok());
        let size = p.get(4).and_then(|s| s.parse().ok());
        crc.zip(size).ok_or_else(|| anyhow!("bad checksum answer: {l}"))
    }

    fn range(&mut self, path: &str, off: usize, len: usize) -> Result<Vec<u8>> {
        self.send(&format!("GET {path} {off} {len}"))?;
        let head = self.line(Duration::from_secs(10))?;
        if head == RECORDING {
            return Err(Busy.into());
        }
        let p: Vec<&str> = head.split(' ').collect();
        if p[0] != "@@FILE" || p.len() != 5 {
            bail!("recorder: {head}");
        }
        let (roff, rlen): (usize, usize) = (p[3].parse()?, p[4].parse()?);
        if roff != off || rlen != len {
            bail!("recorder answered another range: {head}");
        }
        let data = self.exact(rlen, Duration::from_secs(3))?;
        let tail = self.line(Duration::from_secs(5))?;
        let want = tail.strip_prefix("@@END ").and_then(|s| u32::from_str_radix(s.trim(), 16).ok());
        if want != Some(crc32fast::hash(&data)) {
            bail!("damaged block at {off}");
        }
        Ok(data)
    }

    /// Copy a recording, checking every block and then the whole file. The file only appears
    /// under its final name once it is complete. Returns its checksum.
    ///
    /// `kept` holds what was received when a copy fails, and lets the next call continue from there.
    pub fn download(
        &mut self,
        f: &RemoteFile,
        dest: &Path,
        kept: &mut Option<Partial>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<u32> {
        let (crc, size) = self.crc(&f.path)?;
        let size = size as usize;
        let mut p = kept
            .take()
            .filter(|p| p.path == f.path && p.crc == crc && p.size == size)
            .unwrap_or_else(|| Partial { path: f.path.clone(), crc, size, data: Vec::with_capacity(size) });
        let again = match self.fetch(&mut p, progress).and_then(|()| self.crc(&f.path)) {
            Ok(again) => again,
            Err(e) => {
                *kept = Some(p);
                return Err(e);
            }
        };
        if crc32fast::hash(&p.data) != crc {
            bail!("the copy does not match the recorder's file");
        }
        // A recording still in progress would have grown since the first checksum.
        if again != (crc, size as u64) {
            bail!("the recording changed during the copy (still recording?)");
        }
        let part = dest.with_extension("part");
        std::fs::write(&part, &p.data)?;
        std::fs::rename(&part, dest)?;
        Ok(crc)
    }

    fn fetch(&mut self, p: &mut Partial, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        let mut retries = 0;
        while p.data.len() < p.size {
            if self.give_way.as_mut().is_some_and(|f| f()) {
                return Err(GiveWay.into());
            }
            let len = CHUNK.min(p.size - p.data.len());
            match self.range(&p.path, p.data.len(), len) {
                Ok(b) => {
                    p.data.extend_from_slice(&b);
                    progress(p.data.len() as u64, p.size as u64);
                }
                Err(e) if e.is::<Busy>() => return Err(e),
                Err(e) => {
                    retries += 1;
                    if retries > MAX_RETRIES {
                        return Err(e.context("too many failed attempts"));
                    }
                    self.reopen()?;
                }
            }
        }
        Ok(())
    }

    /// Tell the recorder we have the file, so it leaves the "à envoyer" count. It is moved, never deleted.
    /// False when the recorder's file is not the one we have.
    pub fn mark_sent(&mut self, f: &RemoteFile, crc: u32) -> Result<bool> {
        let l = self.command(&format!("SENT {} {crc:08x}", f.path), Duration::from_secs(60))?.pop().unwrap_or_default();
        if l.starts_with("@@ERR crc is") {
            return Ok(false);
        }
        if l == RECORDING {
            return Err(Busy.into());
        }
        if l.starts_with("@@ERR") {
            bail!("recorder: {}", l.trim_start_matches("@@ERR").trim());
        }
        Ok(true)
    }
}

fn parse_ls(l: &str) -> Option<RemoteFile> {
    let p: Vec<&str> = l.split_whitespace().collect();
    let [_, "F", path, size] = p[..] else { return None };
    let name = path.strip_prefix(REC_DIR)?.strip_prefix('/')?;
    if name.contains(['/', '\\', ':']) || name.starts_with('.') || !name.to_ascii_lowercase().ends_with(".opus") {
        return None;
    }
    Some(RemoteFile { path: path.into(), name: name.into(), size: size.parse().ok()? })
}

const RECORDING: &str = "@@ERR recording";

/// Over Bluetooth the recorder refuses to copy while it records. Try again later.
#[derive(Debug)]
pub struct Busy;
impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the recorder is recording")
    }
}
impl std::error::Error for Busy {}

/// The copy stopped because the cable was plugged in, which is faster.
#[derive(Debug)]
pub struct GiveWay;
impl std::fmt::Display for GiveWay {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("switching to the cable")
    }
}
impl std::error::Error for GiveWay {}

/// The recorder answers but has no usable memory card.
#[derive(Debug)]
pub struct NoCard;
impl std::fmt::Display for NoCard {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("no memory card in the recorder")
    }
}
impl std::error::Error for NoCard {}

#[cfg(test)]
pub mod fake {
    //! An in-memory recorder that speaks the firmware's protocol, faults included.
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    pub struct State {
        pub files: BTreeMap<String, Vec<u8>>,
        pub sent: Vec<String>,
        pub old_firmware: bool,
        pub recording: Option<String>,
        /// Damage this many GET answers before behaving.
        pub corrupt: usize,
        /// Cut this many GET answers short.
        pub stall: usize,
        /// Bytes appended to every file after each GET: a recording in progress.
        pub grow: bool,
        pub clock: Option<String>,
        pub new_card: bool,
        pub no_card: bool,
        /// Someone presses record after this many GETs.
        pub record_after: Option<usize>,
        pub gets: Vec<usize>,
    }

    pub struct FakeLink {
        pub st: Arc<Mutex<State>>,
        out: Vec<u8>,
        inp: Vec<u8>,
    }

    pub fn board(st: Arc<Mutex<State>>) -> Board {
        Board::with_opener(Box::new(move || {
            Ok(Box::new(FakeLink { st: st.clone(), out: vec![], inp: vec![] }) as Box<dyn Link>)
        }))
        .unwrap()
    }

    impl Read for FakeLink {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.out.is_empty() {
                return Err(ErrorKind::TimedOut.into());
            }
            let n = b.len().min(self.out.len()).min(777); // odd sizes, like real USB
            b[..n].copy_from_slice(&self.out[..n]);
            self.out.drain(..n);
            Ok(n)
        }
    }

    impl Write for FakeLink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.inp.extend_from_slice(b);
            while let Some(i) = self.inp.iter().position(|&c| c == b'\n') {
                let l: Vec<u8> = self.inp.drain(..=i).collect();
                self.handle(String::from_utf8_lossy(&l).trim());
            }
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl FakeLink {
        fn say(&mut self, s: &str) {
            self.out.extend_from_slice(s.as_bytes());
            self.out.extend_from_slice(b"\n\n"); // the firmware ends each answer with an extra newline
        }
        fn handle(&mut self, l: &str) {
            let st = self.st.clone();
            let mut st = st.lock().unwrap();
            let p: Vec<&str> = l.split_whitespace().collect();
            match p[..] {
                ["PING"] => self.say("@@PONG"),
                ["BAT"] => self.say("@@OK bat 3987 mV 88%"),
                ["STATUS"] if !st.old_firmware => {
                    self.say(&format!("@@OK status 1.1.0 rec {} ble", st.recording.as_deref().unwrap_or("-")))
                }
                ["GET" | "CRC", ..] if st.record_after == Some(st.gets.len()) => self.say("@@ERR recording"),
                ["LS", _] if st.no_card => self.say("@@ERR sd mount failed"),
                ["LS", dir] if st.new_card => {
                    self.say(&format!("@@ERR cannot open {dir}"));
                    self.say("@@OK");
                }
                ["LS", _] => {
                    for (k, v) in &st.files {
                        self.say(&format!("@@LS F {k} {}", v.len()));
                    }
                    self.say("@@LS D /sdcard/rec/sent");
                    self.say("@@LS F /sdcard/rec/sent/20250101_000000.opus 12");
                    self.say("@@LS F /sdcard/rec/notes.txt 3");
                    self.say("@@OK");
                }
                ["CRC", path] => match st.files.get(path) {
                    Some(d) => self.say(&format!("@@OK crc {:08x} size {}", crc32fast::hash(d), d.len())),
                    None => self.say(&format!("@@ERR not found {path}")),
                },
                ["GET", path, off, len] => {
                    let (off, len): (usize, usize) = (off.parse().unwrap(), len.parse().unwrap());
                    st.gets.push(off);
                    let d = st.files[path].clone();
                    let mut b = d[off..(off + len).min(d.len())].to_vec();
                    let crc = crc32fast::hash(&b);
                    self.out.extend_from_slice(format!("@@FILE x {} {off} {}\n", d.len(), b.len()).as_bytes());
                    if st.stall > 0 {
                        st.stall -= 1;
                        self.out.extend_from_slice(&b[..b.len() / 2]);
                        return;
                    }
                    if st.corrupt > 0 {
                        st.corrupt -= 1;
                        b[0] ^= 0xFF;
                    }
                    self.out.extend_from_slice(&b);
                    self.say(&format!("\n@@END {crc:08x}"));
                    if st.grow {
                        st.files.get_mut(path).unwrap().extend_from_slice(b"more");
                    }
                }
                ["SENT", path, crc] if !st.old_firmware => {
                    let good = st.files.get(path).is_some_and(|d| format!("{:08x}", crc32fast::hash(d)) == crc);
                    if good {
                        st.files.remove(path);
                        st.sent.push(path.into());
                        self.say("@@OK sent");
                    } else {
                        self.say("@@ERR crc is 00000000");
                    }
                }
                ["TIME", ..] => {
                    st.clock = Some(l.into());
                    self.say("@@OK rtc 2026-12-28 10:00:00");
                }
                _ => self.say(&format!("@@ERR unknown command: {l}")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;
    use std::sync::{Arc, Mutex};

    /// Bytes that contain newlines and "@@", which must not confuse the line reader.
    fn tricky(n: usize) -> Vec<u8> {
        b"@@OK\n\x00\xffabc@@ERR\n".iter().cycle().take(n).copied().collect()
    }
    fn state(n: usize) -> Arc<Mutex<State>> {
        let mut s = State::default();
        s.files.insert("/sdcard/rec/20261214_140203.opus".into(), tricky(n));
        Arc::new(Mutex::new(s))
    }

    #[test]
    fn lists_only_waiting_recordings() {
        let mut b = board(state(10));
        b.ping().unwrap();
        let r = b.recordings().unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].name, "20261214_140203.opus");
        assert_eq!(b.battery().unwrap(), Battery { mv: 3987, pct: 88 });
    }

    #[test]
    fn download_survives_damage_and_stalls() {
        let st = state(40_000);
        st.lock().unwrap().corrupt = 1;
        st.lock().unwrap().stall = 1;
        let mut b = board(st.clone());
        let f = b.recordings().unwrap().remove(0);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(&f.name);
        let mut last = 0;
        let crc = b.download(&f, &dest, &mut None, &mut |d, _| last = d).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), tricky(40_000));
        assert_eq!(last, 40_000);
        assert!(b.mark_sent(&f, crc).unwrap());
        assert!(b.recordings().unwrap().is_empty());
        assert_eq!(st.lock().unwrap().sent.len(), 1);
    }

    #[test]
    fn refuses_a_recording_in_progress() {
        let st = state(1000);
        st.lock().unwrap().grow = true;
        let mut b = board(st);
        let f = b.recordings().unwrap().remove(0);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(&f.name);
        assert!(b.download(&f, &dest, &mut None, &mut |_, _| ()).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_copy_continues_where_it_stopped() {
        let st = state(40_000);
        let mut b = board(st.clone());
        let f = b.recordings().unwrap().remove(0);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(&f.name);
        let mut kept = None;

        // Record is pressed after the first block...
        st.lock().unwrap().record_after = Some(1);
        assert!(b.download(&f, &dest, &mut kept, &mut |_, _| ()).unwrap_err().is::<Busy>());
        st.lock().unwrap().record_after = None;
        // ...then the cable is plugged in after the second.
        let mut blocks = 0;
        b.give_way = Some(Box::new(move || {
            blocks += 1;
            blocks > 1
        }));
        assert!(b.download(&f, &dest, &mut kept, &mut |_, _| ()).unwrap_err().is::<GiveWay>());
        assert!(!dest.exists());

        board(st.clone()).download(&f, &dest, &mut kept, &mut |_, _| ()).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), tricky(40_000));
        assert_eq!(st.lock().unwrap().gets, [0, CHUNK, 2 * CHUNK]);
    }

    #[test]
    fn recording_right_after_the_last_block_keeps_the_copy() {
        let st = state(40_000);
        let mut b = board(st.clone());
        let f = b.recordings().unwrap().remove(0);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(&f.name);
        let mut kept = None;
        st.lock().unwrap().record_after = Some(3); // all blocks are here, only the last check is missing
        assert!(b.download(&f, &dest, &mut kept, &mut |_, _| ()).unwrap_err().is::<Busy>());
        assert!(!dest.exists());
        st.lock().unwrap().record_after = None;
        b.download(&f, &dest, &mut kept, &mut |_, _| ()).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), tricky(40_000));
        assert_eq!(st.lock().unwrap().gets, [0, CHUNK, 2 * CHUNK]);
    }

    #[test]
    fn a_kept_part_of_another_file_is_not_used() {
        let st = state(40_000);
        let mut b = board(st.clone());
        let f = b.recordings().unwrap().remove(0);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(&f.name);
        let mut kept = None;
        st.lock().unwrap().record_after = Some(1);
        b.download(&f, &dest, &mut kept, &mut |_, _| ()).unwrap_err();
        let other = vec![7u8; 40_000]; // same name and size
        {
            let mut s = st.lock().unwrap();
            s.record_after = None;
            s.files.insert(f.path.clone(), other.clone());
        }
        b.download(&f, &dest, &mut kept, &mut |_, _| ()).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), other);
    }

    #[test]
    fn a_new_card_is_empty_and_the_next_answer_is_not_mixed_up() {
        let st = Arc::new(Mutex::new(fake::State { new_card: true, ..Default::default() }));
        let mut b = fake::board(st.clone());
        assert!(b.recordings().unwrap().is_empty());
        assert_eq!(b.battery().unwrap().pct, 88);
        st.lock().unwrap().no_card = true;
        assert!(b.recordings().unwrap_err().is::<NoCard>());
        b.ping().unwrap();
    }

    #[test]
    fn old_firmware_has_no_status() {
        let st = state(10);
        st.lock().unwrap().old_firmware = true;
        assert_eq!(board(st.clone()).status().unwrap(), None);
        st.lock().unwrap().old_firmware = false;
        st.lock().unwrap().recording = Some("/sdcard/rec/a.opus".into());
        let s = board(st).status().unwrap().unwrap();
        assert_eq!((s.version.as_str(), s.recording.as_deref()), ("1.1.0", Some("/sdcard/rec/a.opus")));
    }

    #[test]
    fn hostile_names_are_ignored() {
        assert!(parse_ls("@@LS F /sdcard/rec/..\\evil.opus 5").is_none());
        assert!(parse_ls("@@LS F /sdcard/rec/sub/a.opus 5").is_none());
        assert!(parse_ls("@@LS F /sdcard/other.opus 5").is_none());
    }
}
