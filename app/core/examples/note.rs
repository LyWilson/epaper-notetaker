//! Try the whole chain without the app:
//!   cargo run --release --example note -- <models dir> <recording.opus or text.txt> [parakeet|whisper] [summary]
use std::path::Path;
use std::time::Instant;

use epaper_core::{config::NoteLang, summarize, transcribe};

fn listen(models: &Path, a: &[String]) -> anyhow::Result<(Vec<transcribe::Segment>, f64)> {
    let mut e = match a.get(3).map(String::as_str) {
        Some("whisper") => transcribe::Sherpa::whisper(&models.join("whisper"))?,
        _ => transcribe::Sherpa::parakeet(&models.join("parakeet"))?,
    };
    transcribe::transcribe(Path::new(&a[2]), &models.join("vad/silero_vad.onnx"), &mut e, &mut |_| true)
}

/// One sentence per line, to try summaries without audio.
fn read_text(path: &str) -> anyhow::Result<Vec<transcribe::Segment>> {
    let lines = std::fs::read_to_string(path)?;
    let seg = |(i, l): (usize, &str)| transcribe::Segment {
        start: i as f64 * 8.0,
        end: i as f64 * 8.0 + 7.0,
        text: l.into(),
    };
    Ok(lines.lines().enumerate().map(seg).collect())
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let models = Path::new(&a[1]);
    let t = Instant::now();
    let (segs, secs) = if a[2].ends_with(".txt") { (read_text(&a[2])?, 0.0) } else { listen(models, &a)? };
    for s in &segs {
        println!("[{:6.2}-{:6.2}] {}", s.start, s.end, s.text);
    }
    eprintln!("--- {secs:.1} s of audio in {:.1} s", t.elapsed().as_secs_f32());
    if a.get(4).is_some() {
        let t = Instant::now();
        let ai = summarize::LocalAi::start(models)?;
        eprintln!("--- AI ready in {:.1} s", t.elapsed().as_secs_f32());
        let lang = summarize::pick_lang(NoteLang::Auto, &segs);
        println!("{}", serde_json::to_string_pretty(&ai.summarize(&segs, lang, &mut |_| ())?)?);
        eprintln!("--- summary in {:.1} s", t.elapsed().as_secs_f32());
    }
    Ok(())
}
