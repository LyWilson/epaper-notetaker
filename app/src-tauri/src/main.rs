#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use epaper_core::config::Config;
use epaper_core::models::PackInfo;
use epaper_core::service::{BoardState, Service};
use epaper_core::store::{Course, Hit, Note, NoteRow, Todo};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

type Svc<'a> = State<'a, Arc<Service>>;
type Res<T> = Result<T, String>;

fn text(e: impl Into<anyhow::Error>) -> String {
    format!("{:#}", e.into())
}

// The key lives in the system's password store, never in a file of ours.
fn key_entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new("io.github.lywilson.epaper-notetaker", "claude-api-key")
}
fn read_key() -> Option<String> {
    key_entry().ok()?.get_password().ok().filter(|k| !k.is_empty())
}

#[derive(Serialize)]
struct Start {
    config: Config,
    system_lang: &'static str,
    board: BoardState,
    packs: Vec<PackInfo>,
    has_key: bool,
}

/// Commands touching the disk or the system run off the window's thread.
#[tauri::command(async)]
fn start(s: Svc) -> Start {
    let fr = sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("fr"));
    Start {
        config: s.config(),
        system_lang: if fr { "fr" } else { "en" },
        board: s.board(),
        packs: s.packs(),
        has_key: read_key().is_some(),
    }
}

#[tauri::command(async)]
fn notes(s: Svc, course: Option<i64>) -> Res<Vec<NoteRow>> {
    s.store().notes(course).map_err(text)
}
#[tauri::command(async)]
fn note(s: Svc, id: i64) -> Res<Note> {
    s.store().note(id).map_err(text)
}
#[tauri::command(async)]
fn search(s: Svc, query: String) -> Res<Vec<Hit>> {
    s.store().search(&query).map_err(text)
}
#[tauri::command(async)]
fn todos(s: Svc) -> Res<Vec<Todo>> {
    s.store().todos().map_err(text)
}
#[tauri::command(async)]
fn courses(s: Svc) -> Res<Vec<Course>> {
    s.store().courses().map_err(text)
}

/// A few minutes of sound as a WAV file.
#[tauri::command(async)]
fn audio(s: Svc, id: i64, from: f64, len: f64) -> Res<tauri::ipc::Response> {
    let file = s.store().note(id).map_err(text)?.file;
    let wav = epaper_core::audio::wav_slice(&s.audio_dir().join(file), from, len.min(600.0)).map_err(text)?;
    Ok(tauri::ipc::Response::new(wav))
}

#[tauri::command(async)]
fn set_title(s: Svc, id: i64, title: String) -> Res<()> {
    let title = title.trim();
    if title.is_empty() {
        return Ok(());
    }
    s.store().set_title(id, title).map_err(text)?;
    s.write_md(id).map_err(text)
}
#[tauri::command(async)]
fn set_course(s: Svc, id: i64, course: Option<i64>) -> Res<()> {
    s.store().set_course(id, course).map_err(text)
}
#[tauri::command(async)]
fn add_course(s: Svc, name: String) -> Res<i64> {
    s.store().add_course(name.trim()).map_err(text)
}
#[tauri::command(async)]
fn delete_course(s: Svc, id: i64) -> Res<()> {
    s.store().delete_course(id).map_err(text)
}

fn refresh(s: &Svc, note: Option<i64>) -> Res<()> {
    note.map_or(Ok(()), |id| s.write_md(id).map_err(text))
}
#[tauri::command(async)]
fn add_todo(s: Svc, note: Option<i64>, text: String) -> Res<()> {
    s.store().add_todo(note, text.trim()).map_err(self::text)?;
    refresh(&s, note)
}
#[tauri::command(async)]
fn set_todo(s: Svc, id: i64, done: bool) -> Res<()> {
    let note = s.store().set_todo(id, done).map_err(text)?;
    refresh(&s, note)
}
#[tauri::command(async)]
fn delete_todo(s: Svc, id: i64) -> Res<()> {
    let note = s.store().delete_todo(id).map_err(text)?;
    refresh(&s, note)
}

/// `from`: "new" transcribes again, "transcribed" only redoes the summary.
#[tauri::command(async)]
fn retry(s: Svc, id: i64, from: Option<String>) -> Res<()> {
    let from = from.as_deref().filter(|f| ["new", "transcribed"].contains(f));
    s.store().retry(id, from).map_err(text)?;
    s.wake();
    Ok(())
}
#[tauri::command(async)]
fn delete_note(s: Svc, id: i64) -> Res<()> {
    s.delete_note(id).map_err(text)
}
#[tauri::command(async)]
fn import_recording(s: Svc, name: String) {
    s.ask_import(name);
}

#[tauri::command(async)]
fn pair_bluetooth(s: Svc) {
    s.ask_pair();
}
#[tauri::command(async)]
fn forget_bluetooth(s: Svc) -> Res<()> {
    s.forget_bluetooth().map_err(text)
}

#[tauri::command(async)]
fn set_config(s: Svc, config: Config) -> Res<()> {
    // The folder only changes through the system's folder picker, Bluetooth only by pairing.
    let now = s.config();
    let config = Config { notes_dir: now.notes_dir, bluetooth: now.bluetooth, ..config };
    s.set_config(config).map_err(text)?;
    Ok(())
}
#[tauri::command(async)]
fn pick_notes_dir(app: AppHandle, s: Svc) -> Res<Config> {
    if let Some(p) = app.dialog().file().set_directory(s.config().notes_dir).blocking_pick_folder() {
        let notes_dir = p.into_path().map_err(text)?;
        s.set_config(Config { notes_dir, ..s.config() }).map_err(text)?;
    }
    Ok(s.config())
}
#[tauri::command(async)]
fn add_file(app: AppHandle, s: Svc) -> Res<()> {
    for p in app.dialog().file().add_filter("Opus", &["opus"]).blocking_pick_files().unwrap_or_default() {
        s.add_external(&p.into_path().map_err(text)?).map_err(text)?;
    }
    Ok(())
}

#[tauri::command(async)]
fn set_key(s: Svc, key: String) -> Res<bool> {
    let e = key_entry().map_err(text)?;
    if key.trim().is_empty() {
        let _ = e.delete_credential();
    } else {
        e.set_password(key.trim()).map_err(text)?;
    }
    s.wake();
    Ok(read_key().is_some())
}

#[tauri::command(async)]
fn packs(s: Svc) -> Vec<PackInfo> {
    s.packs()
}
#[tauri::command(async)]
fn install(s: Svc, id: String) -> Res<()> {
    s.install(&id).map_err(text)
}
#[tauri::command(async)]
fn stop_install(s: Svc, id: String) {
    s.stop_install(&id)
}

/// Only these places can be opened, whatever the page asks for.
#[tauri::command(async)]
fn open(app: AppHandle, s: Svc, what: String, id: Option<i64>) -> Res<()> {
    let o = app.opener();
    match what.as_str() {
        "folder" => o.open_path(s.config().notes_dir.to_string_lossy(), None::<&str>),
        "markdown" => {
            let md = s.store().md(id.unwrap_or(-1)).map_err(text)?;
            let (file, _) = md.ok_or("this note has no Markdown file yet")?;
            o.open_path(s.config().notes_dir.join(file).to_string_lossy(), None::<&str>)
        }
        "firmware" => o.open_url("https://lywilson.github.io/epaper-notetaker/", None::<&str>),
        "claude-key" => o.open_url("https://platform.claude.com/settings/keys", None::<&str>),
        "project" => o.open_url("https://github.com/LyWilson/epaper-notetaker", None::<&str>),
        _ => return Err("unknown place".into()),
    }
    .map_err(text)
}

fn main() {
    tauri::Builder::default()
        // Two copies would fight over the recorder's port.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let h = app.handle().clone();
            let data = app.path().app_local_data_dir()?;
            let docs = app.path().document_dir().or_else(|_| app.path().home_dir())?;
            let s = Service::new(
                data,
                &docs.join("Notes vocales"),
                Box::new(move |e| {
                    let _ = h.emit("app", e);
                }),
                Box::new(read_key),
            )?;
            s.start();
            app.manage(s);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            start,
            notes,
            note,
            search,
            todos,
            courses,
            audio,
            set_title,
            set_course,
            add_course,
            delete_course,
            add_todo,
            set_todo,
            delete_todo,
            retry,
            delete_note,
            import_recording,
            pair_bluetooth,
            forget_bluetooth,
            set_config,
            pick_notes_dir,
            add_file,
            set_key,
            packs,
            install,
            stop_install,
            open
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
