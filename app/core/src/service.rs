//! Background work: watch for the recorder, copy recordings, transcribe, summarize.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use chrono::{Local, NaiveDateTime};
use serde::Serialize;

use crate::config::{write_atomic, Config, Speech, Summaries};
use crate::device::{self, Battery, Board, Busy, GiveWay, Partial, RemoteFile};
use crate::models::{self, Pack};
use crate::store::Store;
use crate::summarize::{self, LocalAi};
use crate::transcribe::{self, Sherpa};
use crate::{audio, ble, note};

const TICK: Duration = Duration::from_secs(3);
/// Firmware 1.0 cannot say whether it is recording, so its files must stop growing for this long first.
const SETTLE: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BoardState {
    pub connected: bool,
    pub port: Option<String>,
    /// Over Bluetooth rather than the cable.
    pub wireless: bool,
    /// The recorder's software supports Bluetooth.
    pub can_pair: bool,
    pub pairing: bool,
    /// This computer knows a recorder to look for over Bluetooth.
    pub paired: bool,
    /// Why Bluetooth does not work, for example because it is switched off.
    pub bluetooth_error: Option<String>,
    /// `None` while connected means firmware 1.0.
    pub firmware: Option<String>,
    pub battery: Option<Battery>,
    pub recording: bool,
    pub no_card: bool,
    pub waiting: Vec<Waiting>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Waiting {
    pub name: String,
    pub size: u64,
    pub imported: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Event {
    Board {
        board: BoardState,
    },
    /// Pairing ended, with a reason if it failed.
    Paired {
        error: Option<String>,
    },
    /// Something in the library changed.
    Library,
    Copying {
        name: String,
        done: u64,
        total: u64,
    },
    Working {
        id: i64,
        step: &'static str,
        progress: f32,
    },
    Idle,
    Pack {
        id: &'static str,
        done: u64,
        total: u64,
    },
    PackDone {
        id: &'static str,
        error: Option<String>,
    },
}

type Emit = Box<dyn Fn(Event) + Send + Sync>;
type Key = Box<dyn Fn() -> Option<String> + Send + Sync>;

pub struct Service {
    pub data_dir: PathBuf,
    cfg: Mutex<Config>,
    store: Mutex<Store>,
    board: Mutex<BoardState>,
    emit: Emit,
    claude_key: Key,
    work: (Mutex<bool>, Condvar),
    asked: Mutex<Vec<String>>,
    pair: AtomicBool,
    partial: Mutex<Option<Partial>>,
    packs: Mutex<HashMap<&'static str, Arc<AtomicBool>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Service {
    pub fn new(data_dir: PathBuf, default_notes: &Path, emit: Emit, claude_key: Key) -> Result<Arc<Self>> {
        let cfg = Config::load(&data_dir.join("config.json"), default_notes);
        std::fs::create_dir_all(cfg.notes_dir.join("audio"))
            .with_context(|| format!("cannot use {}", cfg.notes_dir.display()))?;
        let store = Store::open(&data_dir.join("library.db"))?;
        Ok(Arc::new(Self {
            data_dir,
            cfg: Mutex::new(cfg),
            store: Mutex::new(store),
            board: Mutex::default(),
            emit,
            claude_key,
            work: (Mutex::new(true), Condvar::new()),
            asked: Mutex::default(),
            pair: AtomicBool::new(false),
            partial: Mutex::default(),
            packs: Mutex::default(),
        }))
    }

    pub fn start(self: &Arc<Self>) {
        let s = self.clone();
        std::thread::spawn(move || s.watch_board());
        let s = self.clone();
        std::thread::spawn(move || s.work_loop());
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.store)
    }
    pub fn config(&self) -> Config {
        lock(&self.cfg).clone()
    }
    pub fn board(&self) -> BoardState {
        lock(&self.board).clone()
    }
    pub fn models_dir(&self) -> PathBuf {
        self.data_dir.join("models")
    }
    pub fn audio_dir(&self) -> PathBuf {
        self.config().notes_dir.join("audio")
    }

    pub fn set_config(&self, c: Config) -> Result<()> {
        std::fs::create_dir_all(c.notes_dir.join("audio"))
            .with_context(|| format!("cannot use {}", c.notes_dir.display()))?;
        c.save(&self.data_dir.join("config.json"))?;
        *lock(&self.cfg) = c;
        self.wake();
        Ok(())
    }

    /// Look for work now instead of at the next check.
    pub fn wake(&self) {
        *lock(&self.work.0) = true;
        self.work.1.notify_all();
    }

    fn changed(&self) {
        (self.emit)(Event::Library);
    }

    // ------------------------------------------------------------ recorder

    /// Copy this recording at the next occasion, even if automatic copying is off.
    pub fn ask_import(&self, name: String) {
        lock(&self.asked).push(name);
    }

    /// Pair over Bluetooth with the recorder that is plugged in, at the next occasion.
    pub fn ask_pair(&self) {
        self.pair.store(true, Ordering::Relaxed);
    }

    pub fn forget_bluetooth(&self) -> Result<()> {
        if let Some(id) = self.config().bluetooth {
            self.set_config(Config { bluetooth: None, ..self.config() })?;
            ble::forget(&id);
            let b = BoardState { bluetooth_error: None, ..self.board() };
            self.set_board(b);
        }
        Ok(())
    }

    fn pair(&self, b: &mut Board) {
        let st = self.board();
        self.set_board(BoardState { pairing: true, ..st.clone() });
        let r = b.allow_pairing().and_then(|()| ble::pair());
        let r = r.and_then(|id| self.set_config(Config { bluetooth: Some(id), ..self.config() }));
        self.set_board(BoardState { pairing: false, ..st });
        (self.emit)(Event::Paired { error: r.err().map(|e| format!("{e:#}")) });
    }

    fn set_board(&self, mut new: BoardState) {
        new.paired = self.config().bluetooth.is_some();
        let mut b = lock(&self.board);
        if *b != new {
            *b = new.clone();
            drop(b);
            (self.emit)(Event::Board { board: new });
        }
    }

    fn watch_board(&self) {
        // Ports that did not answer as a recorder, so that they do not keep Bluetooth from being used.
        let strangers: Arc<Mutex<HashSet<String>>> = Arc::default();
        let cable_in = {
            let strangers = strangers.clone();
            move || {
                let ports = device::candidate_ports();
                let mut s = lock(&strangers);
                s.retain(|p| ports.contains(p));
                ports.iter().any(|p| !s.contains(p))
            }
        };
        loop {
            let mut found = false;
            let mut error = None;
            for port in device::candidate_ports() {
                match Board::open_port(&port).and_then(|mut b| b.ping().map(|()| b)) {
                    Ok(b) => {
                        found = true;
                        lock(&strangers).remove(&port);
                        // Any failure here usually means it was unplugged: start over.
                        let e = self.serve_board(b, Some(port)).err();
                        self.set_board(BoardState { error: e.map(|e| format!("{e:#}")), ..Default::default() });
                    }
                    Err(e) => {
                        error = Some(format!("{e:#}"));
                        lock(&strangers).insert(port);
                    }
                }
            }
            let mut bluetooth_error = None;
            if let Some(id) = self.config().bluetooth.filter(|_| !found) {
                match ble::open(&id, &cable_in) {
                    Ok(Some(mut b)) => {
                        let (cable_in, mut last) = (cable_in.clone(), Instant::now());
                        b.give_way = Some(Box::new(move || {
                            last.elapsed() > Duration::from_secs(1) && {
                                last = Instant::now();
                                cable_in()
                            }
                        }));
                        // Walking away with the recorder is normal, so there is no error to show.
                        let _ = self.serve_board(b, None);
                    }
                    Ok(None) => {}
                    Err(e) => bluetooth_error = Some(format!("{e:#}")),
                }
            }
            if !found {
                self.set_board(BoardState { error, bluetooth_error, ..Default::default() });
            }
            std::thread::sleep(TICK);
        }
    }

    fn serve_board(&self, mut b: Board, port: Option<String>) -> Result<()> {
        // Recordings are named after the recorder's clock.
        b.set_clock(Local::now())?;
        let mut seen: HashMap<String, (u64, Instant)> = HashMap::new();
        loop {
            self.board_tick(&mut b, port.clone(), &mut seen)?;
            if !b.wireless && self.pair.swap(false, Ordering::Relaxed) {
                self.pair(&mut b);
            }
            if b.wireless && self.config().bluetooth.is_none() {
                return Ok(());
            }
            std::thread::sleep(TICK);
            if b.give_way.as_mut().is_some_and(|f| f()) {
                return Err(GiveWay.into());
            }
        }
    }

    fn board_tick(
        &self,
        b: &mut Board,
        port: Option<String>,
        seen: &mut HashMap<String, (u64, Instant)>,
    ) -> Result<()> {
        let status = b.status()?;
        let recording = status.as_ref().is_some_and(|s| s.recording.is_some());
        let mut st = BoardState {
            connected: true,
            port,
            wireless: b.wireless,
            can_pair: status.as_ref().is_some_and(|s| s.bluetooth),
            firmware: status.as_ref().map(|s| s.version.clone()),
            battery: Some(b.battery()?),
            recording,
            ..Default::default()
        };
        if recording {
            // Leave the card alone while it is being written to.
            st.waiting = self.board().waiting;
            self.set_board(st);
            return Ok(());
        }
        let files = match b.recordings() {
            Err(e) if e.is::<device::NoCard>() => {
                st.no_card = true;
                self.set_board(st);
                return Ok(());
            }
            r => r?,
        };
        for f in &files {
            let imported = {
                let s = self.store();
                s.copy_of(&f.name, f.size)?.is_some() || s.was_deleted(&f.name, f.size)?
            };
            st.waiting.push(Waiting { name: f.name.clone(), size: f.size, imported });
        }
        self.set_board(st);

        let auto = self.config().auto_import;
        for f in &files {
            let stable = match seen.get(&f.name) {
                Some((size, since)) if *size == f.size => status.is_some() || since.elapsed() >= SETTLE,
                _ => {
                    seen.insert(f.name.clone(), (f.size, Instant::now()));
                    status.is_some()
                }
            };
            let copy = self.store().copy_of(&f.name, f.size)?;
            let mut other = false;
            if let Some(copy) = copy {
                if status.is_none() {
                    continue;
                }
                // Copied earlier, but the recorder was never told. If it disagrees, this is another
                // recording with the same name and size, which happens when its clock was never set.
                let Ok(d) = std::fs::read(self.audio_dir().join(copy)) else { continue };
                match b.mark_sent(f, crc32fast::hash(&d)) {
                    Err(e) if e.is::<Busy>() => return Ok(()),
                    r => {
                        if r? {
                            continue;
                        }
                    }
                }
                other = true;
            }
            if !other && self.store().was_deleted(&f.name, f.size)? {
                continue;
            }
            let asked = lock(&self.asked).contains(&f.name);
            if stable && f.size > 0 && (auto || asked) {
                let crc = match self.import(b, f) {
                    Err(e) if e.is::<Busy>() => return Ok(()),
                    r => r?,
                };
                lock(&self.asked).retain(|n| *n != f.name);
                if status.is_some() {
                    match b.mark_sent(f, crc) {
                        Err(e) if e.is::<Busy>() => {} // told at the next check
                        r => drop(r?),
                    }
                }
                // Someone may have pressed record meanwhile: check again before the next file.
                return Ok(());
            }
        }
        Ok(())
    }

    fn import(&self, b: &mut Board, f: &RemoteFile) -> Result<u32> {
        let dir = self.audio_dir();
        let stem = f.name.trim_end_matches(".opus");
        let mut name = f.name.clone();
        let mut n = 2;
        while dir.join(&name).exists() || self.store().has_file(&name)? {
            name = format!("{stem}_{n}.opus");
            n += 1;
        }
        let dest = dir.join(&name);
        let crc = b.download(f, &dest, &mut lock(&self.partial), &mut |done, total| {
            (self.emit)(Event::Copying { name: f.name.clone(), done, total })
        })?;
        self.add_file(&dest, &name, &f.name, f.size)?;
        Ok(crc)
    }

    // ------------------------------------------------------------ library

    fn add_file(&self, path: &Path, name: &str, remote: &str, size: u64) -> Result<()> {
        let at = started_at(name).or_else(|| modified(path)).unwrap_or_else(|| Local::now().naive_local());
        let secs = audio::duration(path).unwrap_or(0.0);
        self.store().add(name, remote, size, at, secs)?;
        self.changed();
        self.wake();
        Ok(())
    }

    /// Pick up recordings put in the audio folder by hand or by the older Python tools.
    fn scan_folder(&self) -> Result<()> {
        for e in std::fs::read_dir(self.audio_dir())?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.to_ascii_lowercase().ends_with(".opus") || name.starts_with('.') || self.store().has_file(&name)? {
                continue;
            }
            let m = e.metadata()?;
            let quiet = m.modified()?.elapsed().is_ok_and(|d| d > Duration::from_secs(5));
            if m.is_file() && m.len() > 0 && quiet {
                self.add_file(&e.path(), &name, &name, m.len())?;
            }
        }
        Ok(())
    }

    /// Add a recording from anywhere on the computer; the original stays where it is.
    pub fn add_external(&self, path: &Path) -> Result<()> {
        audio::OpusFile::open(path)?;
        let name = path.file_name().context("not a file")?.to_string_lossy().into_owned();
        let dest = self.audio_dir().join(&name);
        if dest.exists() {
            bail!("{name} is already in your notes");
        }
        let part = dest.with_extension("part");
        let size = std::fs::copy(path, &part)?;
        std::fs::rename(&part, &dest)?;
        self.add_file(&dest, &name, &name, size)
    }

    /// Remove a note. Its audio and Markdown go to a `.trash` folder inside the notes folder.
    pub fn delete_note(&self, id: i64) -> Result<()> {
        let notes = self.config().notes_dir;
        let trash = notes.join(".trash");
        std::fs::create_dir_all(&trash)?;
        let (file, md) = {
            let s = self.store();
            (s.note(id)?.file, s.md(id)?)
        };
        for p in [Some(notes.join("audio").join(&file)), md.map(|(f, _)| notes.join(f))].into_iter().flatten() {
            if p.exists() {
                let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                std::fs::rename(&p, trash.join(format!("{}-{name}", now())))?;
            }
        }
        self.store().delete_note(id)?;
        self.changed();
        Ok(())
    }

    /// Write or refresh the Markdown copy. A copy the user edited is never overwritten.
    pub fn write_md(&self, id: i64) -> Result<()> {
        let cfg = self.config();
        let s = self.store();
        let n = s.note(id)?;
        if n.stage != "done" {
            return Ok(());
        }
        let text = note::markdown(&n, summarize::pick_lang(cfg.note_lang, &n.segments));
        let crc = crc32fast::hash(text.as_bytes());
        let ours =
            s.md(id)?.filter(|(f, c)| std::fs::read(cfg.notes_dir.join(f)).is_ok_and(|d| crc32fast::hash(&d) == *c));
        let want = note::file_name(n.started_at, &n.title, &|f| {
            cfg.notes_dir.join(f).exists() && ours.as_ref().is_none_or(|(o, _)| o != f)
        });
        write_atomic(&cfg.notes_dir.join(&want), text.as_bytes())?;
        if let Some((old, _)) = ours.filter(|(o, _)| *o != want) {
            let _ = std::fs::remove_file(cfg.notes_dir.join(old)); // same note under its new title
        }
        s.set_md(id, &want, crc)
    }

    // ------------------------------------------------------------ models

    pub fn packs(&self) -> Vec<models::PackInfo> {
        models::PACKS.iter().map(|p| p.info(&self.models_dir())).collect()
    }

    pub fn install(self: &Arc<Self>, id: &str) -> Result<()> {
        let pack: Pack = models::pack(id).context("unknown download")?;
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut p = lock(&self.packs);
            if p.contains_key(pack.id) {
                return Ok(());
            }
            p.insert(pack.id, stop.clone());
        }
        let s = self.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now() - TICK;
            let r = models::download(pack, &s.models_dir(), &mut |done, total| {
                if last.elapsed() > Duration::from_millis(250) || done == total {
                    last = Instant::now();
                    (s.emit)(Event::Pack { id: pack.id, done, total });
                }
                !stop.load(Ordering::Relaxed)
            });
            lock(&s.packs).remove(pack.id);
            let error = r.err().filter(|_| !stop.load(Ordering::Relaxed)).map(|e| format!("{e:#}"));
            (s.emit)(Event::PackDone { id: pack.id, error });
            s.wake();
        });
        Ok(())
    }

    pub fn stop_install(&self, id: &str) {
        if let Some(s) = lock(&self.packs).get(id) {
            s.store(true, Ordering::Relaxed);
        }
    }

    // ------------------------------------------------------------ queue

    fn work_loop(&self) {
        loop {
            {
                let (m, cv) = &self.work;
                let mut go = lock(m);
                if !*go {
                    go = cv.wait_timeout(go, Duration::from_secs(15)).unwrap_or_else(|e| e.into_inner()).0;
                }
                *go = false;
            }
            let _ = self.scan_folder();
            while self.work_once().unwrap_or(false) {}
        }
    }

    /// Do one step for one recording. False when there is nothing to do right now.
    pub fn work_once(&self) -> Result<bool> {
        let cfg = self.config();
        let speech = match cfg.speech {
            Speech::Parakeet => models::PARAKEET,
            Speech::Whisper => models::WHISPER,
        };
        let can_sum = match cfg.summaries {
            Summaries::Local => models::LOCAL_AI.installed(&self.models_dir()),
            Summaries::Claude => (self.claude_key)().is_some(),
            Summaries::ClaudeCode | Summaries::Off => true,
        };
        // Finish a started note before opening the next one.
        let mut job = if can_sum { self.store().next_job("transcribed", now())? } else { None };
        if job.is_none() && speech.installed(&self.models_dir()) {
            job = self.store().next_job("new", now())?;
        }
        let Some(job) = job else { return Ok(false) };
        let r = if job.stage == "new" {
            self.transcribe(job.id, &job.file, cfg.speech)
        } else {
            self.summarize(job.id, &cfg)
        };
        if let Err(e) = r {
            let wait = (600 * (job.attempts + 1)).min(6 * 3600);
            self.store().fail(job.id, &format!("{e:#}"), now() + wait)?;
        }
        (self.emit)(Event::Idle);
        self.changed();
        Ok(true)
    }

    fn transcribe(&self, id: i64, file: &str, speech: Speech) -> Result<()> {
        (self.emit)(Event::Working { id, step: "transcribing", progress: 0.0 });
        let m = self.models_dir();
        let mut engine = match speech {
            Speech::Parakeet => Sherpa::parakeet(&m.join("parakeet"))?,
            Speech::Whisper => Sherpa::whisper(&m.join("whisper"))?,
        };
        let (segs, secs) = transcribe::transcribe(
            &self.audio_dir().join(file),
            &m.join("vad/silero_vad.onnx"),
            &mut engine,
            &mut |p| {
                (self.emit)(Event::Working { id, step: "transcribing", progress: p });
                true
            },
        )?;
        self.store().save_transcript(id, &segs, secs)
    }

    fn summarize(&self, id: i64, cfg: &Config) -> Result<()> {
        let n = self.store().note(id)?;
        let lang = summarize::pick_lang(cfg.note_lang, &n.segments);
        let fr = lang == summarize::Lang::Fr;
        let mut made_with = None;
        let sum = if summarize::word_count(&n.segments) < summarize::MIN_WORDS {
            plain(
                &n.segments,
                if fr { "Enregistrement presque sans parole" } else { "Recording with almost no speech" },
            )
        } else {
            (self.emit)(Event::Working { id, step: "summarizing", progress: 0.0 });
            match cfg.summaries {
                Summaries::Off => plain(&n.segments, ""),
                Summaries::Local => {
                    made_with = Some("Ministral 3 3B");
                    LocalAi::start(&self.models_dir())?.summarize(&n.segments, lang, &mut |p| {
                        (self.emit)(Event::Working { id, step: "summarizing", progress: p })
                    })?
                }
                Summaries::Claude => {
                    made_with = Some(cfg.claude_model.as_str());
                    let key = (self.claude_key)().context("no Claude API key is saved")?;
                    summarize::with_claude(&key, &cfg.claude_model, &n.segments, lang)?
                }
                Summaries::ClaudeCode => {
                    made_with = Some("Claude Code");
                    summarize::with_claude_code(&n.segments, lang)?
                }
            }
        };
        self.store().save_summary(id, &sum, made_with)?;
        self.write_md(id)
    }
}

/// A note without AI: titled with its first words.
fn plain(segs: &[transcribe::Segment], title: &str) -> summarize::Summary {
    let first: String =
        segs.iter().map(|s| s.text.as_str()).find(|t| !t.is_empty()).unwrap_or("").chars().take(57).collect();
    let title = if title.is_empty() { format!("{first}…") } else { title.to_string() };
    summarize::Summary { title, ..Default::default() }
}

/// `20261214_140203.opus` -> when it was recorded.
fn started_at(name: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(name.get(..15)?, "%Y%m%d_%H%M%S").ok()
}

fn modified(p: &Path) -> Option<NaiveDateTime> {
    let t: chrono::DateTime<Local> = std::fs::metadata(p).ok()?.modified().ok()?.into();
    Some(t.naive_local())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::fake;

    const NAME: &str = "20261214_140203.opus";

    fn fixture() -> Vec<u8> {
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../laptop/tests/fixtures").join(NAME)).unwrap()
    }
    fn service(d: &Path) -> Arc<Service> {
        Service::new(d.join("data"), &d.join("notes"), Box::new(|_| ()), Box::new(|| None)).unwrap()
    }
    fn recorder(old: bool) -> Arc<Mutex<fake::State>> {
        let mut s = fake::State { old_firmware: old, ..Default::default() };
        s.files.insert(format!("/sdcard/rec/{NAME}"), fixture());
        Arc::new(Mutex::new(s))
    }

    #[test]
    fn copies_once_and_clears_the_recorder() {
        let d = tempfile::tempdir().unwrap();
        let (s, st) = (service(d.path()), recorder(false));
        let mut b = fake::board(st.clone());
        let mut seen = HashMap::new();
        for _ in 0..3 {
            s.board_tick(&mut b, None, &mut seen).unwrap();
        }
        let notes = s.store().notes(None).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].started_at.to_string(), "2026-12-14 14:02:03");
        assert!((notes[0].duration_s - 30.9).abs() < 0.2);
        assert_eq!(std::fs::read(s.audio_dir().join(NAME)).unwrap(), fixture());
        assert_eq!(st.lock().unwrap().sent.len(), 1);
    }

    #[test]
    fn never_reads_the_card_while_recording() {
        let d = tempfile::tempdir().unwrap();
        let (s, st) = (service(d.path()), recorder(false));
        st.lock().unwrap().recording = Some("/sdcard/rec/x.opus".into());
        s.board_tick(&mut fake::board(st), None, &mut HashMap::new()).unwrap();
        assert!(s.board().recording && s.store().notes(None).unwrap().is_empty());
    }

    #[test]
    fn recording_during_a_wireless_copy_only_pauses_it() {
        let d = tempfile::tempdir().unwrap();
        let (s, st) = (service(d.path()), recorder(false));
        let mut b = fake::board(st.clone());
        b.wireless = true;
        st.lock().unwrap().record_after = Some(1);
        s.board_tick(&mut b, None, &mut HashMap::new()).unwrap();
        assert!(s.store().notes(None).unwrap().is_empty());
        assert!(s.board().wireless && s.board().can_pair && !s.board().paired);
        st.lock().unwrap().record_after = None;
        s.board_tick(&mut b, None, &mut HashMap::new()).unwrap();
        assert_eq!(std::fs::read(s.audio_dir().join(NAME)).unwrap(), fixture());
        let gets = st.lock().unwrap().gets.clone();
        assert!(gets.windows(2).all(|w| w[0] < w[1]), "no block is copied twice: {gets:?}");
    }

    #[test]
    fn old_firmware_waits_until_a_file_settles() {
        let d = tempfile::tempdir().unwrap();
        let (s, st) = (service(d.path()), recorder(true));
        let mut b = fake::board(st);
        let mut seen = HashMap::new();
        s.board_tick(&mut b, None, &mut seen).unwrap();
        assert!(s.store().notes(None).unwrap().is_empty());
        seen.values_mut().for_each(|v| v.1 -= SETTLE);
        s.board_tick(&mut b, None, &mut seen).unwrap();
        s.board_tick(&mut b, None, &mut seen).unwrap();
        assert_eq!(s.store().notes(None).unwrap().len(), 1);
        assert!(s.board().waiting[0].imported);
    }

    #[test]
    fn manual_mode_copies_only_what_was_asked() {
        let d = tempfile::tempdir().unwrap();
        let (s, st) = (service(d.path()), recorder(false));
        s.set_config(Config { auto_import: false, ..s.config() }).unwrap();
        let mut b = fake::board(st);
        s.board_tick(&mut b, None, &mut HashMap::new()).unwrap();
        assert!(s.store().notes(None).unwrap().is_empty());
        s.ask_import(NAME.into());
        s.board_tick(&mut b, None, &mut HashMap::new()).unwrap();
        assert_eq!(s.store().notes(None).unwrap().len(), 1);
    }

    #[test]
    fn a_deleted_note_does_not_come_back() {
        let d = tempfile::tempdir().unwrap();
        let (s, st) = (service(d.path()), recorder(true));
        let mut b = fake::board(st);
        let mut seen = HashMap::new();
        s.board_tick(&mut b, None, &mut seen).unwrap();
        seen.values_mut().for_each(|v| v.1 -= SETTLE);
        s.board_tick(&mut b, None, &mut seen).unwrap();
        let id = s.store().notes(None).unwrap()[0].id;
        s.delete_note(id).unwrap();
        s.board_tick(&mut b, None, &mut seen).unwrap();
        assert!(s.store().notes(None).unwrap().is_empty());
    }

    #[test]
    fn two_recordings_with_the_same_name_and_size_are_both_kept() {
        let d = tempfile::tempdir().unwrap();
        let (s, st) = (service(d.path()), recorder(false));
        let mut b = fake::board(st.clone());
        s.board_tick(&mut b, None, &mut HashMap::new()).unwrap();
        let mut second = fixture();
        let n = second.len();
        second[n - 1] ^= 1;
        st.lock().unwrap().files.insert(format!("/sdcard/rec/{NAME}"), second.clone());
        for _ in 0..2 {
            s.board_tick(&mut b, None, &mut HashMap::new()).unwrap();
        }
        assert_eq!(s.store().notes(None).unwrap().len(), 2);
        assert_eq!(std::fs::read(s.audio_dir().join("20261214_140203_2.opus")).unwrap(), second);
        assert!(st.lock().unwrap().files.is_empty());
    }

    #[test]
    fn a_hand_edited_note_is_never_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let s = service(d.path());
        let id = s.store().add(NAME, NAME, 1, started_at(NAME).unwrap(), 60.0).unwrap();
        s.store()
            .save_summary(
                id,
                &summarize::Summary { title: "Un".into(), summary: "S".into(), ..Default::default() },
                None,
            )
            .unwrap();
        s.write_md(id).unwrap();
        let notes = d.path().join("notes");
        let first = notes.join("2026-12-14 14h02 - Un.md");
        s.store().set_title(id, "Deux").unwrap();
        s.write_md(id).unwrap();
        assert!(!first.exists(), "untouched copy follows the new title");
        let second = notes.join("2026-12-14 14h02 - Deux.md");
        std::fs::write(&second, "mes ajouts").unwrap();
        s.write_md(id).unwrap();
        assert_eq!(std::fs::read_to_string(&second).unwrap(), "mes ajouts");
        assert!(notes.join("2026-12-14 14h02 - Deux (2).md").exists());
    }

    #[test]
    fn deleting_keeps_the_audio_in_the_trash() {
        let d = tempfile::tempdir().unwrap();
        let s = service(d.path());
        std::fs::write(d.path().join(NAME), fixture()).unwrap();
        s.add_external(&d.path().join(NAME)).unwrap();
        let id = s.store().notes(None).unwrap()[0].id;
        s.delete_note(id).unwrap();
        assert!(!s.audio_dir().join(NAME).exists());
        assert_eq!(std::fs::read_dir(d.path().join("notes/.trash")).unwrap().count(), 1);
    }

    #[test]
    fn waits_quietly_without_models() {
        let d = tempfile::tempdir().unwrap();
        let s = service(d.path());
        s.store().add(NAME, NAME, 1, started_at(NAME).unwrap(), 60.0).unwrap();
        assert!(!s.work_once().unwrap());
        assert_eq!(s.store().notes(None).unwrap()[0].error, None);
    }
}
