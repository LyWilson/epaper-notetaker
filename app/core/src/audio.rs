//! Streaming reader for the recorder's Ogg Opus files (mono), giving 16 kHz samples.
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{bail, Context, Result};
use ogg::PacketReader;

pub const RATE: usize = 16_000;

pub struct OpusFile {
    reader: PacketReader<BufReader<File>>,
    decoder: opus::Decoder,
    skip: usize,
    buf: Vec<f32>,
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
        })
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
                return Some(self.buf[cut..n].to_vec());
            }
        }
    }
}

/// Part of a recording as a WAV file. Web engines disagree on jumping inside Ogg files; all of them can in WAV.
pub fn wav_slice(path: &Path, from_s: f64, len_s: f64) -> Result<Vec<u8>> {
    let from = (from_s.max(0.0) * RATE as f64) as usize;
    let to = from + (len_s.max(0.0) * RATE as f64) as usize;
    let mut f = OpusFile::open(path)?;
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

    #[test]
    fn rejects_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.opus");
        std::fs::write(&p, b"hello").unwrap();
        assert!(OpusFile::open(&p).is_err());
    }
}
