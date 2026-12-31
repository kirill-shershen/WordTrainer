#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod apkg;
mod day;
mod db;
mod error;
#[cfg(target_os = "macos")]
mod service;
mod system;

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use serde::Serialize;
use tauri::{AppHandle, Manager, State as Shared, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use ai::Provider;
use db::{Db, Deck, Review, Saved, Settings, Stats, Word, WordInput, WordList};
use error::Result;

pub struct State {
    db: Mutex<Db>,
    shortcut_error: Mutex<Option<String>>,
}

impl State {
    pub fn db(&self) -> MutexGuard<'_, Db> {
        // An unfinished transaction rolls back by itself, so the database is usable even after a panic.
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[tauri::command]
fn list_decks(state: Shared<State>) -> Result<Vec<Deck>> {
    state.db().list_decks()
}

#[tauri::command]
fn save_deck(state: Shared<State>, deck: Deck) -> Result<i64> {
    state.db().save_deck(&deck)
}

#[tauri::command]
fn delete_deck(app: AppHandle, state: Shared<State>, id: i64) -> Result<()> {
    state.db().delete_deck(id)?;
    system::refresh_due(&app);
    Ok(())
}

#[tauri::command(async)]
fn list_words(
    state: Shared<State>,
    deck_id: Option<i64>,
    query: String,
    filter: String,
    limit: i64,
    offset: i64,
) -> Result<WordList> {
    state.db().list_words(deck_id, &query, &filter, limit, offset)
}

#[tauri::command]
fn get_word(state: Shared<State>, id: i64) -> Result<Word> {
    state.db().get_word(id)
}

#[tauri::command]
fn save_word(app: AppHandle, state: Shared<State>, word: WordInput) -> Result<Saved> {
    let saved = state.db().save_word(&word)?;
    system::refresh_due(&app);
    Ok(saved)
}

#[tauri::command]
fn delete_words(app: AppHandle, state: Shared<State>, ids: Vec<i64>, ignore: bool) -> Result<()> {
    state.db().delete_words(&ids, ignore)?;
    system::refresh_due(&app);
    Ok(())
}

#[tauri::command]
async fn generate_draft(state: Shared<'_, State>, id: i64) -> Result<Word> {
    fill_word(&state, id).await
}

pub async fn fill_word(state: &State, id: i64) -> Result<Word> {
    let (word, langs, settings) = {
        let db = state.db();
        let word = db.get_word(id)?;
        let langs = db.deck_langs(word.deck_id)?;
        (word, langs, db.settings()?)
    };
    let draft = ai::generate(&word, langs, settings.ai_provider, settings.ai_model()).await?;
    let db = state.db();
    db.set_draft(&word, &draft)?;
    db.get_word(id)
}

#[tauri::command]
fn reject_draft(state: Shared<State>, id: i64) -> Result<()> {
    state.db().reject_draft(id)
}

#[tauri::command(async)]
fn study_queue(state: Shared<State>, deck_id: Option<i64>) -> Result<Vec<Word>> {
    state.db().study_queue(deck_id)
}

#[tauri::command]
fn save_review(app: AppHandle, state: Shared<State>, review: Review) -> Result<()> {
    state.db().save_review(&review)?;
    system::refresh_due(&app);
    Ok(())
}

#[tauri::command(async)]
fn stats(state: Shared<State>, deck_id: Option<i64>) -> Result<Stats> {
    state.db().stats(deck_id)
}

#[derive(Serialize)]
struct SettingsView {
    settings: Settings,
    shortcut_error: Option<String>,
    backups_dir: PathBuf,
}

#[tauri::command]
fn get_settings(state: Shared<State>) -> Result<SettingsView> {
    let db = state.db();
    Ok(SettingsView {
        settings: db.settings()?,
        shortcut_error: state.shortcut_error.lock().unwrap().clone(),
        backups_dir: db.backups_dir().into(),
    })
}

#[tauri::command]
fn save_settings(app: AppHandle, state: Shared<State>, settings: Settings) -> Result<()> {
    let old = state.db().settings()?;
    if old.shortcut != settings.shortcut {
        system::change_shortcut(&app, &old.shortcut, &settings.shortcut)?;
        *state.shortcut_error.lock().unwrap() = None;
    }
    let db = state.db();
    // If the new time has already passed today, the first reminder comes tomorrow.
    let now = chrono::Local::now();
    if (old.reminder_time != settings.reminder_time || !old.reminder_enabled)
        && now.format("%H:%M").to_string() > settings.reminder_time
    {
        db.set_value("last_reminder", &now.date_naive().to_string())?;
    }
    db.save_settings(&settings)
}

#[tauri::command]
fn show_sample(app: AppHandle) -> Result<()> {
    system::show_sample(&app)
}

#[tauri::command(async)]
fn has_api_key(provider: Provider) -> Result<bool> {
    ai::has_key(provider)
}

#[tauri::command]
async fn set_api_key(provider: Provider, key: String) -> Result<()> {
    ai::set_key(provider, &key).await
}

#[tauri::command(async)]
fn delete_api_key(provider: Provider) -> Result<()> {
    ai::delete_key(provider)
}

#[tauri::command]
async fn list_models(provider: Provider) -> Result<Vec<ai::Model>> {
    ai::models(provider).await
}

#[tauri::command(async)]
fn inspect_apkg(path: PathBuf) -> Result<Inspected> {
    let package = apkg::Package::open(&path)?;
    Ok(Inspected { types: package.note_types()?, deck: package.deck })
}

#[tauri::command(async)]
fn preview_apkg(path: PathBuf, mappings: Vec<apkg::Mapping>) -> Result<Vec<WordPreview>> {
    let package = apkg::Package::open(&path)?;
    let mut result = Vec::new();
    for mapping in mappings {
        for w in package.convert(0, &[mapping], 5)?.words {
            result.push(WordPreview {
                term: w.term,
                translations: w.translations,
                transcription: w.transcription,
                note: w.note,
                example: w.examples.into_iter().next().map(|e| e.text).unwrap_or_default(),
            });
        }
    }
    Ok(result)
}

#[derive(Serialize)]
struct Inspected {
    types: Vec<apkg::NoteType>,
    deck: Option<String>,
}

#[derive(Serialize)]
struct WordPreview {
    term: String,
    translations: Vec<String>,
    transcription: String,
    example: String,
    note: String,
}

#[derive(Serialize)]
struct ImportResult {
    #[serde(flatten)]
    words: db::Imported,
    no_term: usize,
    no_translation: usize,
}

#[tauri::command(async)]
fn import_apkg(
    state: Shared<State>,
    path: PathBuf,
    deck_id: i64,
    mappings: Vec<apkg::Mapping>,
) -> Result<ImportResult> {
    let c = apkg::Package::open(&path)?.convert(deck_id, &mappings, usize::MAX)?;
    let words = state.db().import_words(&c.words)?;
    Ok(ImportResult { words, no_term: c.no_term, no_translation: c.no_translation })
}

#[tauri::command(async)]
fn export_backup(state: Shared<State>, path: PathBuf) -> Result<()> {
    state.db().copy_to(&path)
}

#[tauri::command(async)]
fn restore_backup(app: AppHandle, state: Shared<State>, path: PathBuf) -> Result<()> {
    let old = state.db().settings()?;
    let new = {
        let mut db = state.db();
        db.restore(&path)?;
        db.settings()?
    };
    let result = system::change_shortcut(&app, &old.shortcut, &new.shortcut);
    *state.shortcut_error.lock().unwrap() = result.err().map(|e| e.0);
    system::refresh_due(&app);
    Ok(())
}

#[tauri::command]
fn open_word(app: AppHandle, id: i64) {
    system::hide_window(&app, "quick-add");
    system::open_word(&app, id);
}

#[tauri::command]
fn hide_card(app: AppHandle) {
    system::hide_window(&app, "card");
}

#[tauri::command]
fn hide_quick_add(app: AppHandle) {
    system::hide_window(&app, "quick-add");
}

fn main() {
    tauri::Builder::default()
        // Must be the first: a second launch opens the app that is already running.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| system::show_main(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_tts::init())
        .setup(|app| {
            let open = || -> Result<()> {
                let db = Db::open(&app.path().app_data_dir()?)?;
                app.manage(State { db: Mutex::new(db), shortcut_error: Mutex::new(None) });
                system::setup(app)
            };
            open().map_err(|e| e.0.into())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the app in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_decks,
            save_deck,
            delete_deck,
            list_words,
            get_word,
            save_word,
            delete_words,
            generate_draft,
            reject_draft,
            study_queue,
            save_review,
            stats,
            get_settings,
            save_settings,
            show_sample,
            has_api_key,
            set_api_key,
            delete_api_key,
            list_models,
            inspect_apkg,
            preview_apkg,
            import_apkg,
            export_backup,
            restore_backup,
            open_word,
            hide_card,
            hide_quick_add
        ])
        .build(tauri::generate_context!())
        .expect("failed to start WordTrainer")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            match _event {
                tauri::RunEvent::Reopen { .. } => system::show_main(_app),
                tauri::RunEvent::Exit => service::stop(),
                _ => {}
            }
        });
}
