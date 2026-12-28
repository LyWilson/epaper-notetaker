//! The library: notes, transcripts, to-dos and courses, in one SQLite file.
use std::path::Path;

use anyhow::{Context, Result};
use chrono::NaiveDateTime;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::summarize::Summary;
use crate::transcribe::Segment;

const FMT: &str = "%Y-%m-%dT%H:%M:%S";

#[derive(Debug, Clone, Serialize)]
pub struct NoteRow {
    pub id: i64,
    pub file: String,
    pub started_at: NaiveDateTime,
    pub duration_s: f64,
    /// new -> transcribed -> done
    pub stage: String,
    pub error: Option<String>,
    pub title: String,
    pub course_id: Option<i64>,
    pub open_todos: i64,
    /// Moments where someone spoke but no words came out.
    pub gaps: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub id: i64,
    pub file: String,
    pub started_at: NaiveDateTime,
    pub duration_s: f64,
    pub stage: String,
    pub error: Option<String>,
    pub title: String,
    pub summary: String,
    pub key_points: Vec<String>,
    pub course_id: Option<i64>,
    pub made_with: Option<String>,
    pub segments: Vec<Segment>,
    pub todos: Vec<Todo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Todo {
    pub id: i64,
    pub text: String,
    pub done: bool,
    pub note_id: Option<i64>,
    pub note_title: Option<String>,
    pub note_date: Option<NaiveDateTime>,
    pub course_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Course {
    pub id: i64,
    pub name: String,
    pub notes: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub note_id: i64,
    pub title: String,
    pub started_at: NaiveDateTime,
    /// Where it was said; `None` when the match is in the title or summary.
    pub at: Option<f64>,
    /// Matches are wrapped in \u{2} and \u{3}.
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: i64,
    pub file: String,
    pub stage: String,
    pub attempts: i64,
}

pub struct Store {
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE courses (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE notes (
  id INTEGER PRIMARY KEY, file TEXT NOT NULL UNIQUE, remote_name TEXT NOT NULL, size INTEGER NOT NULL,
  started_at TEXT NOT NULL, duration_s REAL NOT NULL DEFAULT 0, stage TEXT NOT NULL DEFAULT 'new',
  error TEXT, attempts INTEGER NOT NULL DEFAULT 0, next_try INTEGER NOT NULL DEFAULT 0,
  title TEXT NOT NULL DEFAULT '', summary TEXT NOT NULL DEFAULT '', key_points TEXT NOT NULL DEFAULT '[]',
  made_with TEXT, md_file TEXT, md_crc INTEGER,
  course_id INTEGER REFERENCES courses(id) ON DELETE SET NULL);
CREATE INDEX notes_remote ON notes(remote_name, size);
CREATE TABLE deleted (remote_name TEXT NOT NULL, size INTEGER NOT NULL, PRIMARY KEY (remote_name, size));
CREATE TABLE segments (id INTEGER PRIMARY KEY, note_id INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  start REAL NOT NULL, end REAL NOT NULL, text TEXT NOT NULL);
CREATE INDEX segments_note ON segments(note_id, start);
CREATE TABLE todos (id INTEGER PRIMARY KEY, note_id INTEGER REFERENCES notes(id) ON DELETE CASCADE,
  text TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, by_hand INTEGER NOT NULL DEFAULT 0);
CREATE VIRTUAL TABLE said USING fts5(text, content='segments', content_rowid='id', tokenize='unicode61 remove_diacritics 2');
CREATE TRIGGER seg_add AFTER INSERT ON segments BEGIN INSERT INTO said(rowid, text) VALUES (new.id, new.text); END;
CREATE TRIGGER seg_del AFTER DELETE ON segments BEGIN INSERT INTO said(said, rowid, text) VALUES ('delete', old.id, old.text); END;
CREATE VIRTUAL TABLE written USING fts5(title, summary, key_points, content='notes', content_rowid='id', tokenize='unicode61 remove_diacritics 2');
CREATE TRIGGER note_add AFTER INSERT ON notes BEGIN INSERT INTO written(rowid, title, summary, key_points) VALUES (new.id, new.title, new.summary, new.key_points); END;
CREATE TRIGGER note_del AFTER DELETE ON notes BEGIN INSERT INTO written(written, rowid, title, summary, key_points) VALUES ('delete', old.id, old.title, old.summary, old.key_points); END;
CREATE TRIGGER note_upd AFTER UPDATE OF title, summary, key_points ON notes BEGIN
  INSERT INTO written(written, rowid, title, summary, key_points) VALUES ('delete', old.id, old.title, old.summary, old.key_points);
  INSERT INTO written(rowid, title, summary, key_points) VALUES (new.id, new.title, new.summary, new.key_points); END;
PRAGMA user_version = 1;
";

fn date(r: &Row, i: usize) -> rusqlite::Result<NaiveDateTime> {
    Ok(NaiveDateTime::parse_from_str(&r.get::<_, String>(i)?, FMT).unwrap_or_default())
}

impl Store {
    pub fn open(file: &Path) -> Result<Self> {
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        let db = Connection::open(file).with_context(|| format!("cannot open {}", file.display()))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA recursive_triggers = ON;")?;
        let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v == 0 {
            db.execute_batch(&format!("BEGIN;{SCHEMA}COMMIT;"))?;
        }
        Ok(Self { db })
    }

    /// The local copy of a recording that is still on the recorder.
    pub fn copy_of(&self, name: &str, size: u64) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT file FROM notes WHERE remote_name = ? AND size = ? ORDER BY id DESC",
                params![name, size as i64],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Copied, then deleted by the user: it must not come back.
    pub fn was_deleted(&self, name: &str, size: u64) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM deleted WHERE remote_name = ? AND size = ?)",
            params![name, size as i64],
            |r| r.get(0),
        )?)
    }

    pub fn has_file(&self, file: &str) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM notes WHERE file = ?)", [file], |r| r.get(0))?)
    }

    pub fn add(&self, file: &str, remote: &str, size: u64, at: NaiveDateTime, duration: f64) -> Result<i64> {
        self.db.execute(
            "INSERT INTO notes (file, remote_name, size, started_at, duration_s) VALUES (?,?,?,?,?)",
            params![file, remote, size as i64, at.format(FMT).to_string(), duration],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    /// Next piece of work that is due, newest recording first.
    pub fn next_job(&self, stage: &str, now: i64) -> Result<Option<Job>> {
        Ok(self
            .db
            .query_row(
                "SELECT id, file, stage, attempts FROM notes WHERE stage = ? AND next_try <= ? ORDER BY started_at DESC LIMIT 1",
                params![stage, now],
                |r| Ok(Job { id: r.get(0)?, file: r.get(1)?, stage: r.get(2)?, attempts: r.get(3)? }),
            )
            .optional()?)
    }

    pub fn fail(&self, id: i64, error: &str, next_try: i64) -> Result<()> {
        self.db.execute(
            "UPDATE notes SET error = ?, attempts = attempts + 1, next_try = ? WHERE id = ?",
            params![error, next_try, id],
        )?;
        Ok(())
    }

    /// Try again now. `stage` also sends the note back to an earlier step.
    pub fn retry(&self, id: i64, stage: Option<&str>) -> Result<()> {
        self.db.execute(
            "UPDATE notes SET error = NULL, attempts = 0, next_try = 0, stage = coalesce(?, stage) WHERE id = ?",
            params![stage, id],
        )?;
        Ok(())
    }

    pub fn save_transcript(&mut self, id: i64, segs: &[Segment], duration: f64) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM segments WHERE note_id = ?", [id])?;
        {
            let mut q = tx.prepare("INSERT INTO segments (note_id, start, end, text) VALUES (?,?,?,?)")?;
            for s in segs {
                q.execute(params![id, s.start, s.end, s.text])?;
            }
        }
        tx.execute(
            "UPDATE notes SET stage = 'transcribed', duration_s = ?, error = NULL, attempts = 0, next_try = 0 WHERE id = ?",
            params![duration, id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Store a summary. To-dos the user added or already ticked are kept.
    pub fn save_summary(&mut self, id: i64, s: &Summary, made_with: Option<&str>) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM todos WHERE note_id = ? AND done = 0 AND by_hand = 0", [id])?;
        for t in &s.todos {
            tx.execute(
                "INSERT INTO todos (note_id, text) SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM todos WHERE note_id = ?1 AND text = ?2)",
                params![id, t],
            )?;
        }
        tx.execute(
            "UPDATE notes SET stage = 'done', title = ?, summary = ?, key_points = ?, made_with = ?, error = NULL, attempts = 0, next_try = 0 WHERE id = ?",
            params![s.title, s.summary, serde_json::to_string(&s.key_points)?, made_with, id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn notes(&self, course: Option<i64>) -> Result<Vec<NoteRow>> {
        let mut q = self.db.prepare(
            "SELECT id, file, started_at, duration_s, stage, error, title, course_id,
               (SELECT count(*) FROM todos t WHERE t.note_id = n.id AND NOT t.done),
               (SELECT count(*) FROM segments s WHERE s.note_id = n.id AND s.text = '')
             FROM notes n WHERE ?1 IS NULL OR course_id = ?1 ORDER BY started_at DESC, id DESC",
        )?;
        let rows = q.query_map([course], |r| {
            Ok(NoteRow {
                id: r.get(0)?,
                file: r.get(1)?,
                started_at: date(r, 2)?,
                duration_s: r.get(3)?,
                stage: r.get(4)?,
                error: r.get(5)?,
                title: r.get(6)?,
                course_id: r.get(7)?,
                open_todos: r.get(8)?,
                gaps: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn segments(&self, id: i64) -> Result<Vec<Segment>> {
        let mut q = self.db.prepare("SELECT start, end, text FROM segments WHERE note_id = ? ORDER BY start")?;
        let r = q.query_map([id], |r| Ok(Segment { start: r.get(0)?, end: r.get(1)?, text: r.get(2)? }))?;
        Ok(r.collect::<rusqlite::Result<_>>()?)
    }

    pub fn note(&self, id: i64) -> Result<Note> {
        let mut n = self
            .db
            .query_row(
                "SELECT id, file, started_at, duration_s, stage, error, title, summary, key_points, course_id, made_with FROM notes WHERE id = ?",
                [id],
                |r| {
                    Ok(Note {
                        id: r.get(0)?, file: r.get(1)?, started_at: date(r, 2)?, duration_s: r.get(3)?, stage: r.get(4)?,
                        error: r.get(5)?, title: r.get(6)?, summary: r.get(7)?,
                        key_points: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
                        course_id: r.get(9)?, made_with: r.get(10)?, segments: vec![], todos: vec![],
                    })
                },
            )
            .optional()?
            .context("this note no longer exists")?;
        n.segments = self.segments(id)?;
        n.todos = self.todos_where("t.note_id = ?1", Some(id))?;
        Ok(n)
    }

    fn todos_where(&self, cond: &str, id: Option<i64>) -> Result<Vec<Todo>> {
        let mut q = self.db.prepare(&format!(
            "SELECT t.id, t.text, t.done, t.note_id, n.title, n.started_at, n.course_id FROM todos t LEFT JOIN notes n ON n.id = t.note_id
             WHERE {cond} ORDER BY t.done, n.started_at DESC, t.id"
        ))?;
        let r = q.query_map([id], |r| {
            Ok(Todo {
                id: r.get(0)?,
                text: r.get(1)?,
                done: r.get(2)?,
                note_id: r.get(3)?,
                note_title: r.get(4)?,
                note_date: r.get::<_, Option<String>>(5)?.and_then(|s| NaiveDateTime::parse_from_str(&s, FMT).ok()),
                course_id: r.get(6)?,
            })
        })?;
        Ok(r.collect::<rusqlite::Result<_>>()?)
    }

    pub fn todos(&self) -> Result<Vec<Todo>> {
        self.todos_where("?1 IS NULL", None)
    }

    pub fn add_todo(&self, note: Option<i64>, text: &str) -> Result<()> {
        self.db.execute("INSERT INTO todos (note_id, text, by_hand) VALUES (?, ?, 1)", params![note, text])?;
        Ok(())
    }
    /// Returns the note it belongs to.
    pub fn set_todo(&self, id: i64, done: bool) -> Result<Option<i64>> {
        self.db.execute("UPDATE todos SET done = ? WHERE id = ?", params![done, id])?;
        Ok(self.db.query_row("SELECT note_id FROM todos WHERE id = ?", [id], |r| r.get(0)).optional()?.flatten())
    }
    pub fn delete_todo(&self, id: i64) -> Result<Option<i64>> {
        let note =
            self.db.query_row("SELECT note_id FROM todos WHERE id = ?", [id], |r| r.get(0)).optional()?.flatten();
        self.db.execute("DELETE FROM todos WHERE id = ?", [id])?;
        Ok(note)
    }

    pub fn set_title(&self, id: i64, title: &str) -> Result<()> {
        self.db.execute("UPDATE notes SET title = ? WHERE id = ?", params![title, id])?;
        Ok(())
    }
    pub fn set_course(&self, id: i64, course: Option<i64>) -> Result<()> {
        self.db.execute("UPDATE notes SET course_id = ? WHERE id = ?", params![course, id])?;
        Ok(())
    }
    pub fn delete_note(&self, id: i64) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO deleted SELECT remote_name, size FROM notes WHERE id = ?", [id])?;
        self.db.execute("DELETE FROM notes WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn courses(&self) -> Result<Vec<Course>> {
        let mut q = self.db.prepare(
            "SELECT id, name, (SELECT count(*) FROM notes n WHERE n.course_id = c.id) FROM courses c ORDER BY name COLLATE NOCASE",
        )?;
        let r = q.query_map([], |r| Ok(Course { id: r.get(0)?, name: r.get(1)?, notes: r.get(2)? }))?;
        Ok(r.collect::<rusqlite::Result<_>>()?)
    }
    pub fn add_course(&self, name: &str) -> Result<i64> {
        self.db.execute("INSERT OR IGNORE INTO courses (name) VALUES (?)", [name])?;
        Ok(self.db.query_row("SELECT id FROM courses WHERE name = ?", [name], |r| r.get(0))?)
    }
    /// The course's notes are kept.
    pub fn delete_course(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM courses WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn md(&self, id: i64) -> Result<Option<(String, u32)>> {
        Ok(self.db.query_row("SELECT md_file, md_crc FROM notes WHERE id = ?", [id], |r| {
            Ok(r.get::<_, Option<String>>(0)?.zip(r.get::<_, Option<u32>>(1)?))
        })?)
    }
    pub fn set_md(&self, id: i64, file: &str, crc: u32) -> Result<()> {
        self.db.execute("UPDATE notes SET md_file = ?, md_crc = ? WHERE id = ?", params![file, crc, id])?;
        Ok(())
    }

    /// Every word must match; accents and capitals do not matter and the last letters may be missing.
    pub fn search(&self, query: &str) -> Result<Vec<Hit>> {
        let q = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| format!("\"{w}\"*"))
            .collect::<Vec<_>>()
            .join(" ");
        if q.is_empty() {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        for sql in [
            "SELECT n.id, n.title, n.started_at, NULL, snippet(written, -1, char(2), char(3), '…', 16)
             FROM written JOIN notes n ON n.id = written.rowid WHERE written MATCH ? ORDER BY rank LIMIT 30",
            "SELECT n.id, n.title, n.started_at, s.start, snippet(said, 0, char(2), char(3), '…', 24)
             FROM said JOIN segments s ON s.id = said.rowid JOIN notes n ON n.id = s.note_id
             WHERE said MATCH ? ORDER BY n.started_at DESC, s.start LIMIT 200",
        ] {
            let mut st = self.db.prepare(sql)?;
            let rows = st.query_map([&q], |r| {
                Ok(Hit {
                    note_id: r.get(0)?,
                    title: r.get(1)?,
                    started_at: date(r, 2)?,
                    at: r.get(3)?,
                    snippet: r.get(4)?,
                })
            })?;
            for h in rows {
                out.push(h?);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-12-14T14:02:03", FMT).unwrap()
    }
    fn seg(start: f64, t: &str) -> Segment {
        Segment { start, end: start + 2.0, text: t.into() }
    }
    fn filled() -> (tempfile::TempDir, Store, i64) {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(&d.path().join("l.db")).unwrap();
        let id = s.add("a.opus", "a.opus", 10, at(), 5.0).unwrap();
        s.save_transcript(
            id,
            &[seg(0.0, "Bonjour"), seg(75.0, "La photosynthèse transforme la lumière"), seg(80.0, "")],
            90.0,
        )
        .unwrap();
        s.save_summary(
            id,
            &Summary {
                title: "Biologie".into(),
                summary: "Cours".into(),
                key_points: vec!["k".into()],
                todos: vec!["Lire le chapitre 7".into(), "Quiz".into()],
            },
            Some("local"),
        )
        .unwrap();
        (d, s, id)
    }

    #[test]
    fn search_finds_the_moment_without_accents() {
        let (_d, s, id) = filled();
        let h = s.search("PHOTOSYNTHESE lumi").unwrap();
        assert_eq!((h.len(), h[0].note_id, h[0].at), (1, id, Some(75.0)));
        assert_eq!(s.search("biolo").unwrap()[0].at, None);
        assert!(s.search("\" OR *").unwrap().is_empty());
        assert!(s.search("  ").unwrap().is_empty());
    }

    #[test]
    fn a_new_summary_keeps_ticked_and_handmade_todos() {
        let (_d, mut s, id) = filled();
        let t = s.note(id).unwrap().todos;
        s.set_todo(t[0].id, true).unwrap();
        s.add_todo(Some(id), "à moi").unwrap();
        s.save_summary(
            id,
            &Summary {
                title: "T".into(),
                summary: "S".into(),
                key_points: vec![],
                todos: vec!["Lire le chapitre 7".into(), "Nouveau".into()],
            },
            None,
        )
        .unwrap();
        let mut left: Vec<_> = s.note(id).unwrap().todos.into_iter().map(|t| (t.text, t.done)).collect();
        left.sort();
        assert_eq!(left, [("Lire le chapitre 7".into(), true), ("Nouveau".into(), false), ("à moi".into(), false)]);
    }

    #[test]
    fn counts_gaps_and_cleans_up() {
        let (_d, s, id) = filled();
        let c = s.add_course("BIO101").unwrap();
        s.set_course(id, Some(c)).unwrap();
        let n = &s.notes(Some(c)).unwrap()[0];
        assert_eq!((n.gaps, n.open_todos), (1, 2));
        s.delete_course(c).unwrap();
        assert_eq!(s.notes(None).unwrap()[0].course_id, None);
        s.delete_note(id).unwrap();
        assert!(s.search("photosynthese").unwrap().is_empty() && s.todos().unwrap().is_empty());
    }

    #[test]
    fn reopening_keeps_everything() {
        let (d, s, _) = filled();
        drop(s);
        assert_eq!(Store::open(&d.path().join("l.db")).unwrap().notes(None).unwrap().len(), 1);
    }
}
