//! Streaming reader for the recorder's Ogg Opus files (mono), giving 16 kHz samples.
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{bail, Context, Result};
use ogg::PacketReader;

pub const RATE: usize = 16_000;

/// Level that the loudest speech is raised to (-20 dB). Someone at 1 m from the recorder is at -50 dB: hard to hear, and the
/// pause detector and the speech engine then miss words.
const SPEECH_LEVEL: f32 = 0.1;
const MAX_GAIN: f32 = 63.0; // 36 dB

pub struct OpusFile {
    reader: PacketReader<BufReader<File>>,
    decoder: opus::Decoder,
    skip: usize,
    buf: Vec<f32>,
    gain: f32,
}

/// How much to raise a recording, the same from start to end. Listens to 200 to 400 moments of a long one, and does
/// not need to know its length, which a damaged file may have wrong.
fn auto_gain(path: &Path) -> Result<f32> {
    let mut f = OpusFile::open(path)?;
    let mut levels = Vec::new();
    let (mut at, mut next, mut every) = (0, 0, RATE);
    let (mut sum, mut n) = (0f32, 0);
    // The decoder needs a little sound before it is accurate.
    while let Some(b) = if at + RATE / 5 < next { f.skip_block() } else { f.next_block() } {
        at += b.len();
        if at > next {
            sum += b.iter().map(|x| x * x).sum::<f32>();
            n += b.len();
        }
        if n >= RATE * 2 / 5 {
            levels.push((sum / n as f32).sqrt());
            (sum, n) = (0.0, 0);
            if levels.len() == 400 {
                levels = levels.into_iter().step_by(2).collect();
                every *= 2;
            }
            next = levels.len() * every;
        }
    }
    if levels.is_empty() && n > 0 {
        levels.push((sum / n as f32).sqrt());
    }
    // The loud moments are the speech, also when most of the recording is silence. One louder moment may be a door.
    levels.sort_by(|a, b| b.total_cmp(a));
    let door = usize::from(levels.len() >= 5);
    let level = |i: usize| levels.get(i).map_or(1.0, |l| l.max(1e-6));
    let most = 0.5 / level(door); // a few words in a long silence stay clean
    Ok((SPEECH_LEVEL / level(door.max(levels.len() / 100))).min(most).clamp(1.0, MAX_GAIN))
}

/// Someone close to the recorder gets rounded off instead of crackling.
fn raise(x: f32, gain: f32) -> f32 {
    let y = x * gain;
    if gain == 1.0 || y.abs() <= 0.6 {
        return y;
    }
    (0.6 + 0.4 * ((y.abs() - 0.6) / 0.4).tanh()).copysign(y)
}

impl OpusFile {
    pub fn open(path: &Path) -> Result<Self> {
        let f = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        let mut reader = PacketReader::new(BufReader::new(f));
        let head = reader.read_packet()?.context("empty audio file")?;
        if head.data.len() < 19 || &head.data[..8] != b"OpusHead" {
            bail!("not an Opus recording");
        }
        if head.data[9] != 1 {
            bail!("only mono recordings are supported");
        }
        let pre_skip = u16::from_le_bytes([head.data[10], head.data[11]]) as usize; // at 48 kHz
        reader.read_packet()?.context("audio file has no content")?; // OpusTags
        Ok(Self {
            reader,
            decoder: opus::Decoder::new(RATE as u32, opus::Channels::Mono)?,
            skip: pre_skip / 3,
            buf: vec![0.0; RATE * 120 / 1000],
            gain: 1.0,
        })
    }

    /// The same, with quiet recordings made louder.
    pub fn open_louder(path: &Path) -> Result<Self> {
        let gain = auto_gain(path)?;
        Ok(Self { gain, ..Self::open(path)? })
    }

    /// Pass over a block without decoding it; the samples returned are silence of the right length.
    fn skip_block(&mut self) -> Option<Vec<f32>> {
        loop {
            let p = self.reader.read_packet().ok()??;
            let n = opus::packet::get_nb_samples(&p.data, RATE as u32).unwrap_or(320);
            let cut = self.skip.min(n);
            self.skip -= cut;
            if n > cut {
                return Some(vec![0.0; n - cut]);
            }
        }
    }

    /// Next block of samples, `None` at the end. A file cut by a power loss ends where the data
    /// ends; a damaged packet becomes silence so later timestamps stay right.
    pub fn next_block(&mut self) -> Option<Vec<f32>> {
        loop {
            let p = self.reader.read_packet().ok()??;
            let n = match self.decoder.decode_float(&p.data, &mut self.buf, false) {
                Ok(n) => n,
                Err(_) => {
                    self.buf[..320].fill(0.0);
                    320
                }
            };
            let cut = self.skip.min(n);
            self.skip -= cut;
            if n > cut {
                return Some(self.buf[cut..n].iter().map(|x| raise(*x, self.gain)).collect());
            }
        }
    }
}

/// Part of a recording as a WAV file. Web engines disagree on jumping inside Ogg files; all of them can in WAV.
pub fn wav_slice(path: &Path, from_s: f64, len_s: f64) -> Result<Vec<u8>> {
    let from = (from_s.max(0.0) * RATE as f64) as usize;
    let to = from + (len_s.max(0.0) * RATE as f64) as usize;
    let mut f = OpusFile::open_louder(path)?;
    let warm_up = from.saturating_sub(RATE / 5); // the decoder needs a little sound before it is accurate
    let mut at = 0;
    let mut pcm: Vec<u8> = Vec::new();
    while at < to {
        let Some(b) = (if at < warm_up { f.skip_block() } else { f.next_block() }) else { break };
        let (a, z) = (from.saturating_sub(at).min(b.len()), (to - at).min(b.len()));
        pcm.extend(b[a.min(z)..z].iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
        at += b.len();
    }
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend(b"RIFF");
    out.extend((36 + pcm.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend((RATE as u32).to_le_bytes());
    out.extend((RATE as u32 * 2).to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend((pcm.len() as u32).to_le_bytes());
    out.extend(pcm);
    Ok(out)
}

/// Length in seconds, read from the page positions without decoding.
pub fn duration(path: &Path) -> Result<f64> {
    let mut r = PacketReader::new(BufReader::new(File::open(path)?));
    let head = r.read_packet()?.context("empty audio file")?;
    if head.data.len() < 19 || &head.data[..8] != b"OpusHead" {
        bail!("not an Opus recording");
    }
    let pre_skip = u16::from_le_bytes([head.data[10], head.data[11]]) as u64;
    let mut last = 0;
    while let Ok(Some(p)) = r.read_packet() {
        if p.absgp_page() != u64::MAX {
            last = p.absgp_page();
        }
    }
    Ok(last.saturating_sub(pre_skip) as f64 / 48_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../laptop/tests/fixtures/20261214_140203.opus")
    }
    fn count(p: &Path) -> usize {
        let mut f = OpusFile::open(p).unwrap();
        let mut n = 0;
        while let Some(b) = f.next_block() {
            n += b.len();
        }
        n
    }

    #[test]
    fn reads_a_board_recording() {
        let secs = count(&fixture()) as f64 / RATE as f64;
        assert!((secs - 30.95).abs() < 0.1, "{secs}");
        assert!((duration(&fixture()).unwrap() - secs).abs() < 0.1);
    }

    #[test]
    fn a_cut_file_keeps_what_was_written() {
        let d = std::fs::read(fixture()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cut.opus");
        std::fs::write(&p, &d[..d.len() / 2]).unwrap();
        let secs = count(&p) as f64 / RATE as f64;
        assert!(secs > 12.0 && secs < 17.0, "{secs}");
    }

    #[test]
    fn a_slice_is_the_same_sound_as_the_whole() {
        let samples =
            |w: &[u8]| -> Vec<i32> { w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32).collect() };
        let whole = samples(&wav_slice(&fixture(), 0.0, 99.0).unwrap());
        assert!((whole.len() as f64 / RATE as f64 - 30.95).abs() < 0.1);
        let part = samples(&wav_slice(&fixture(), 12.3, 2.0).unwrap());
        assert_eq!(part.len(), 2 * RATE);
        let from = (12.3 * RATE as f64) as usize;
        let (mut diff, mut loud) = (0f64, 0f64);
        for (a, b) in part.iter().zip(&whole[from..]) {
            diff += ((a - b) as f64).powi(2);
            loud += (*b as f64).powi(2);
        }
        assert!(loud > 0.0 && diff < loud * 0.01, "{diff} {loud}");
        assert_eq!(wav_slice(&fixture(), 500.0, 5.0).unwrap().len(), 44);
    }

    /// The board recording again, encoded by the same codec at another level.
    fn at_level(dir: &Path, change_db: f32, silence_s: usize) -> std::path::PathBuf {
        let mut pcm = vec![0f32; silence_s * RATE];
        let mut f = OpusFile::open(&fixture()).unwrap();
        while let Some(b) = f.next_block() {
            pcm.extend(b.iter().map(|x| x * 10f32.powf(change_db / 20.0)));
        }
        let p = dir.join(format!("{change_db}_{silence_s}.opus"));
        let mut w = ogg::PacketWriter::new(File::create(&p).unwrap());
        let mut head = b"OpusHead\x01\x01\0\0".to_vec();
        head.extend((RATE as u32).to_le_bytes());
        head.extend([0, 0, 0]);
        w.write_packet(head, 1, ogg::PacketWriteEndInfo::EndPage, 0).unwrap();
        w.write_packet(b"OpusTags\0\0\0\0\0\0\0\0".to_vec(), 1, ogg::PacketWriteEndInfo::EndPage, 0).unwrap();
        let mut e = opus::Encoder::new(RATE as u32, opus::Channels::Mono, opus::Application::Voip).unwrap();
        e.set_bitrate(opus::Bitrate::Bits(20_000)).unwrap();
        for (i, c) in pcm.as_chunks::<320>().0.iter().enumerate() {
            let end =
                if i % 50 == 49 { ogg::PacketWriteEndInfo::EndPage } else { ogg::PacketWriteEndInfo::NormalPacket };
            w.write_packet(e.encode_vec_float(c, 1500).unwrap(), 1, end, (i as u64 + 1) * 960).unwrap();
        }
        p
    }
    fn level_db(wav: &[u8]) -> f32 {
        let v: Vec<f32> = wav[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        10.0 * (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).log10()
    }

    #[test]
    fn quiet_recordings_become_loud_enough_and_loud_ones_stay() {
        let dir = tempfile::tempdir().unwrap();
        for change in [-15.0, -30.0] {
            let db = level_db(&wav_slice(&at_level(dir.path(), change, 0), 0.0, 99.0).unwrap());
            assert!((-30.0..-20.0).contains(&db), "{change}: {db}");
        }
        assert_eq!(auto_gain(&at_level(dir.path(), 6.0, 0)).unwrap(), 1.0);
        // Ten minutes of silence first: the speech still sets the volume.
        let (soon, late) = (at_level(dir.path(), -20.0, 0), at_level(dir.path(), -20.0, 600));
        let (soon, late) = (auto_gain(&soon).unwrap(), auto_gain(&late).unwrap());
        assert!(soon > 4.0 && (0.5..2.0).contains(&(late / soon)), "{soon} {late}");
    }

    #[test]
    fn a_loud_recording_with_little_speech_is_not_turned_up() {
        let dir = tempfile::tempdir().unwrap();
        let p = at_level(dir.path(), 6.0, 0);
        let d = std::fs::read(&p).unwrap();
        for part in [d.len() / 60, d.len() / 12] {
            let short = dir.path().join("short.opus");
            std::fs::write(&short, &d[..part]).unwrap();
            assert!(auto_gain(&short).unwrap() < 3.0, "{part} bytes");
        }
        // Half a minute of speech in 50 minutes.
        let long = auto_gain(&at_level(dir.path(), 6.0, 3000)).unwrap();
        assert!(long < 3.0, "{long}");
    }

    #[test]
    fn a_raised_voice_nearby_does_not_crackle() {
        for i in -100..=100 {
            let (a, b) = (raise(i as f32 / 100.0, 40.0), raise((i + 1) as f32 / 100.0, 40.0));
            assert!(a <= b && a.abs() <= 1.0);
        }
        assert_eq!(raise(0.9, 1.0), 0.9);
    }

    #[test]
    fn rejects_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.opus");
        std::fs::write(&p, b"hello").unwrap();
        assert!(OpusFile::open(&p).is_err());
    }
}
