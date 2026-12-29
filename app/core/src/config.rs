use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speech {
    Parakeet,
    Whisper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Summaries {
    /// Free model running on this computer.
    Local,
    /// Claude API with the user's own key.
    Claude,
    /// The `claude` command, already signed in.
    ClaudeCode,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoteLang {
    /// Whichever language was spoken most.
    Auto,
    Fr,
    En,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub notes_dir: PathBuf,
    /// "" follows the system language.
    pub ui_lang: String,
    pub note_lang: NoteLang,
    pub speech: Speech,
    pub summaries: Summaries,
    pub claude_model: String,
    pub auto_import: bool,
    pub welcomed: bool,
    /// The recorder paired over Bluetooth, as this system names it.
    pub bluetooth: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            notes_dir: PathBuf::new(),
            ui_lang: String::new(),
            note_lang: NoteLang::Auto,
            speech: Speech::Parakeet,
            summaries: Summaries::Local,
            claude_model: "claude-sonnet-5-6".into(),
            auto_import: true,
            welcomed: false,
            bluetooth: None,
        }
    }
}

impl Config {
    pub fn load(file: &Path, default_notes: &Path) -> Self {
        let mut c: Config =
            std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if c.notes_dir.as_os_str().is_empty() {
            c.notes_dir = default_notes.to_path_buf();
        }
        c
    }
    pub fn save(&self, file: &Path) -> Result<()> {
        write_atomic(file, serde_json::to_string_pretty(self)?.as_bytes())
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
