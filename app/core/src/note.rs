//! The Markdown copy of a note, readable without the app.
use chrono::NaiveDateTime;

use crate::store::Note;
use crate::summarize::Lang;
use crate::transcribe::clock;

pub fn duration(s: f64) -> String {
    if s < 60.0 {
        return format!("{} s", s.round());
    }
    let m = (s / 60.0) as u64;
    if m >= 60 {
        format!("{}h{:02}", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

/// A name that is safe on Windows, macOS and Linux.
pub fn file_name(at: NaiveDateTime, title: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let ok: String = title.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    let short: String = ok.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
    let short = short.trim().trim_end_matches('.').trim();
    let base = format!("{} - {}", at.format("%Y-%m-%d %Hh%M"), if short.is_empty() { "Note" } else { short });
    let mut name = format!("{base}.md");
    let mut n = 2;
    while taken(&name) {
        name = format!("{base} ({n}).md");
        n += 1;
    }
    name
}

pub fn markdown(n: &Note, lang: Lang) -> String {
    let h = match lang {
        Lang::Fr => [
            "Résumé",
            "Points clés",
            "Actions à faire",
            "Transcription complète",
            "parole non transcrite",
            "Aucun résumé.",
        ],
        Lang::En => ["Summary", "Key points", "To-dos", "Full transcript", "speech not transcribed", "No summary."],
    };
    let mut o = format!("# {} — {} ({})\n\n", n.title, n.started_at.format("%Y-%m-%d %H:%M"), duration(n.duration_s));
    o += &format!("## {}\n\n{}\n\n", h[0], if n.summary.is_empty() { h[5] } else { &n.summary });
    o += &format!("## {}\n\n", h[1]);
    n.key_points.iter().for_each(|p| o += &format!("- {p}\n"));
    o += &format!("\n## {}\n\n", h[2]);
    n.todos.iter().for_each(|t| o += &format!("- [{}] {}\n", if t.done { "x" } else { " " }, t.text));
    o += &format!("\n## {}\n\n", h[3]);
    for s in &n.segments {
        let text = if s.text.is_empty() { format!("*({})*", h[4]) } else { s.text.clone() };
        o += &format!("[{}] {}\n", clock(s.start), text);
    }
    o + &format!("\n<sub>Audio : {}</sub>\n", n.file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_and_unique() {
        let at = NaiveDateTime::parse_from_str("20261214 140203", "%Y%m%d %H%M%S").unwrap();
        assert_eq!(file_name(at, "Réunion: budget/2027?", &|_| false), "2026-12-14 14h02 - Réunion budget2027.md");
        assert_eq!(file_name(at, "..", &|_| false), "2026-12-14 14h02 - Note.md");
        let taken = |n: &str| !n.contains("(2)");
        assert_eq!(file_name(at, "a", &taken), "2026-12-14 14h02 - a (2).md");
    }

    #[test]
    fn durations() {
        assert_eq!(
            (duration(754.0), duration(4320.0), duration(42.4)),
            ("12 min".into(), "1h12".into(), "42 s".into())
        );
    }
}
