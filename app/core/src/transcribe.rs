//! Local speech-to-text. Audio never leaves the computer.
//!
//! Recordings are always cut at pauses and each piece is transcribed on its own. Run over a whole
//! file, the engines we tested silently dropped speech after a change of language.
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig, OfflineWhisperModelConfig,
    SileroVadModelConfig, VadModelConfig, VoiceActivityDetector,
};

use crate::audio::{OpusFile, RATE};

const WINDOW: usize = 512;
const PAD: usize = RATE * 15 / 100;
const MAX_PIECE_S: f32 = 20.0;
/// Speech at least this long that yields no text is reported instead of vanishing.
const GAP_MIN_S: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    /// Empty when someone spoke but no words came out.
    pub text: String,
}

pub trait Engine {
    fn text(&mut self, samples: &[f32]) -> Result<String>;
}

pub struct Sherpa(OfflineRecognizer);

fn s(p: std::path::PathBuf) -> Option<String> {
    Some(p.to_string_lossy().into_owned())
}

/// Leave a core free so the computer stays usable.
fn threads() -> i32 {
    std::thread::available_parallelism().map_or(2, |n| (n.get() as i32 - 1).clamp(1, 6))
}

impl Sherpa {
    pub fn parakeet(dir: &Path) -> Result<Self> {
        let mut c = OfflineRecognizerConfig::default();
        c.model_config.transducer = OfflineTransducerModelConfig {
            encoder: s(dir.join("encoder.int8.onnx")),
            decoder: s(dir.join("decoder.int8.onnx")),
            joiner: s(dir.join("joiner.int8.onnx")),
        };
        c.model_config.tokens = s(dir.join("tokens.txt"));
        c.model_config.model_type = Some("nemo_transducer".into());
        Self::create(c)
    }

    pub fn whisper(dir: &Path) -> Result<Self> {
        let mut c = OfflineRecognizerConfig::default();
        c.model_config.whisper = OfflineWhisperModelConfig {
            encoder: s(dir.join("turbo-encoder.int8.onnx")),
            decoder: s(dir.join("turbo-decoder.int8.onnx")),
            language: Some(String::new()), // detected again for every piece
            task: Some("transcribe".into()),
            tail_paddings: -1,
            ..Default::default()
        };
        c.model_config.tokens = s(dir.join("turbo-tokens.txt"));
        Self::create(c)
    }

    fn create(mut c: OfflineRecognizerConfig) -> Result<Self> {
        c.model_config.num_threads = threads();
        OfflineRecognizer::create(&c).map(Self).context("cannot load the speech model")
    }
}

impl Engine for Sherpa {
    fn text(&mut self, samples: &[f32]) -> Result<String> {
        let st = self.0.create_stream();
        st.accept_waveform(RATE as i32, samples);
        // Whisper only: its default of 6 would cut off people who speak fast.
        st.set_option("max_tokens_per_second", "15");
        self.0.decode(&st);
        Ok(st.get_result().context("the speech engine gave no answer")?.text.trim().to_string())
    }
}

/// Transcribe a recording. `progress` gets 0.0..=1.0 and returns false to stop.
pub fn transcribe(
    audio: &Path,
    vad_model: &Path,
    engine: &mut dyn Engine,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<(Vec<Segment>, f64)> {
    let total = crate::audio::duration(audio)?.max(0.1);
    let mut file = OpusFile::open_louder(audio)?;
    let vad = VoiceActivityDetector::create(
        &VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: Some(vad_model.to_string_lossy().into_owned()),
                threshold: 0.5,
                min_silence_duration: 0.4,
                min_speech_duration: 0.2,
                window_size: WINDOW as i32,
                max_speech_duration: MAX_PIECE_S,
            },
            sample_rate: RATE as i32,
            num_threads: 1,
            ..Default::default()
        },
        60.0,
    )
    .context("cannot load the pause detector")?;

    // Recent audio, so each piece can be cut with a little margin around it.
    let mut recent: Vec<f32> = Vec::new();
    let mut base = 0usize; // index of recent[0] in the recording
    let mut fed = 0usize;
    let mut prev_end = 0usize; // margins must not reach into the piece before, or words repeat
    let mut out = Vec::new();

    loop {
        let block = file.next_block();
        let ended = block.is_none();
        recent.extend(block.unwrap_or_default());
        while base + recent.len() - fed >= WINDOW {
            let i = fed - base;
            vad.accept_waveform(&recent[i..i + WINDOW]);
            fed += WINDOW;
        }
        if ended {
            vad.flush();
        }
        while let Some(piece) = vad.front() {
            let (a, n) = (piece.start().max(0) as usize, piece.n().max(0) as usize);
            drop(piece);
            vad.pop();
            let from = a.saturating_sub(PAD).max(prev_end).max(base);
            // A piece cut for length continues straight into the next one: no margin there.
            let pad_end = if n as f32 >= (MAX_PIECE_S - 1.0) * RATE as f32 { 0 } else { PAD };
            let to = (a + n + pad_end).min(base + recent.len());
            prev_end = to;
            if to <= from {
                bail!("lost track of the audio at {} s", a / RATE);
            }
            let text = engine.text(&recent[from - base..to - base])?;
            let (start, end) = (a as f64 / RATE as f64, (a + n) as f64 / RATE as f64);
            if !text.is_empty() || end - start >= GAP_MIN_S {
                out.push(Segment { start, end, text });
            }
            if !progress((end / total).min(1.0) as f32) {
                bail!("stopped");
            }
        }
        if ended {
            break;
        }
        let keep = RATE * 60;
        if recent.len() > keep * 2 {
            let cut = recent.len() - keep;
            recent.drain(..cut);
            base += cut;
        }
    }
    progress(1.0);
    let secs = (base + recent.len()) as f64 / RATE as f64;
    Ok((out, secs))
}

pub fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}
