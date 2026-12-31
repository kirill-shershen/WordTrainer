//! Tray, menu, global shortcut, reminders.

use std::{thread, time::Duration};

use chrono::{Local, NaiveTime};
use serde::{Deserialize, Serialize};
use tauri::{
    image::Image,
    menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
    App, AppHandle, Emitter, Manager,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_notification::NotificationExt;

use crate::{
    db::{Settings, Word},
    error::{err, Error, Result},
    State,
};

struct DueItem(MenuItem<tauri::Wry>);

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Opens a page of the main window: "study" or "settings".
fn navigate(app: &AppHandle, page: &str) {
    show_main(app);
    let _ = app.emit_to("main", "navigate", page);
}

pub fn show_quick_add(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("quick-add") {
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit_to("quick-add", "opened", ());
    }
}

/// Shows one word in a separate window, like in training.
fn show_card(app: &AppHandle, id: i64) {
    if let Some(window) = app.get_webview_window("card") {
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit_to("card", "show-word", id);
    }
}

/// Hides a helper window: `quick-add` or `card`.
pub fn hide_window(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.hide();
    }
    // If the main window is closed, the focus returns to the previous app.
    #[cfg(target_os = "macos")]
    if let Some(main) = app.get_webview_window("main") {
        if !main.is_visible().unwrap_or(true) {
            let _ = app.hide();
        }
    }
}

pub fn setup(app: &App) -> Result<()> {
    let handle = app.handle();
    let due = MenuItem::with_id(app, "due", "", false, None::<&str>)?;
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &due,
            &PredefinedMenuItem::separator(app)?,
            &item("study", "Start training")?,
            &item("add", "Add word")?,
            &PredefinedMenuItem::separator(app)?,
            &item("open", "Open WordTrainer")?,
            &item("settings", "Settings")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quit")?,
        ],
    )?;
    app.manage(DueItem(due));
    TrayIconBuilder::with_id("tray")
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip("WordTrainer")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "study" => navigate(app, "study"),
            "settings" => navigate(app, "settings"),
            "add" => show_quick_add(app),
            "open" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    #[cfg(target_os = "macos")]
    app.set_menu(app_menu(handle)?)?;

    refresh_due(handle);
    let state = app.state::<State>();
    let shortcut = state.db().settings()?.shortcut;
    if let Err(e) = register(handle, &shortcut) {
        *state.shortcut_error.lock().unwrap() = Some(e.0);
    }

    #[cfg(target_os = "macos")]
    show_banners_in_foreground();
    handle_clicks(handle)?;
    #[cfg(target_os = "macos")]
    crate::service::start(handle);
    let handle = handle.clone();
    thread::spawn(move || loop {
        if let Err(e) = tick(&handle) {
            eprintln!("Background check: {}", e.0);
        }
        thread::sleep(Duration::from_secs(30));
    });
    Ok(())
}

/// On macOS, ⌘C and ⌘V do not work without the Edit menu.
#[cfg(target_os = "macos")]
fn app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                "WordTrainer",
                true,
                &[
                    &PredefinedMenuItem::about(app, Some("About WordTrainer"), Some(AboutMetadata::default()))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::hide(app, Some("Hide WordTrainer"))?,
                    &PredefinedMenuItem::hide_others(app, Some("Hide Others"))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::quit(app, Some("Quit WordTrainer"))?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &PredefinedMenuItem::undo(app, Some("Undo"))?,
                    &PredefinedMenuItem::redo(app, Some("Redo"))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::cut(app, Some("Cut"))?,
                    &PredefinedMenuItem::copy(app, Some("Copy"))?,
                    &PredefinedMenuItem::paste(app, Some("Paste"))?,
                    &PredefinedMenuItem::select_all(app, Some("Select All"))?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, Some("Minimize"))?,
                    &PredefinedMenuItem::close_window(app, Some("Close"))?,
                ],
            )?,
        ],
    )
}

pub fn refresh_due(app: &AppHandle) {
    let Ok(count) = app.state::<State>().db().due_count() else { return };
    let text = if count == 0 { "Nothing to review".into() } else { format!("To review: {count}") };
    let _ = app.state::<DueItem>().0.set_text(text);
}

fn register(app: &AppHandle, shortcut: &str) -> Result<()> {
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                show_quick_add(app);
            }
        })
        .map_err(|e| Error(format!("The shortcut is not available or another app uses it ({e}).")))
}

/// Turns on a new shortcut. If it is not available, brings back the old one.
pub fn change_shortcut(app: &AppHandle, old: &str, new: &str) -> Result<()> {
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all()?;
    if let Err(e) = register(app, new) {
        let _ = register(app, old);
        return Err(e);
    }
    Ok(())
}

/// The reminder comes once a day, at the set time or later if the computer was asleep.
fn reminder_is_due(settings: &Settings, now: NaiveTime, today: &str, last: Option<&str>) -> bool {
    settings.reminder_enabled
        && last != Some(today)
        && NaiveTime::parse_from_str(&settings.reminder_time, "%H:%M").is_ok_and(|t| now >= t)
}

fn tick(app: &AppHandle) -> Result<()> {
    refresh_due(app);
    app.state::<State>().db().daily_backup()?;
    daily_reminder(app)?;
    word_reminder(app)
}

fn daily_reminder(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    let db = state.db();
    let now = Local::now();
    let today = now.date_naive().to_string();
    if !reminder_is_due(&db.settings()?, now.time(), &today, db.get_value("last_reminder")?.as_deref()) {
        return Ok(());
    }
    let count = db.due_count()?;
    if count == 0 {
        return Ok(());
    }
    db.set_value("last_reminder", &today)?;
    drop(db);
    notify(app, DAILY, "Time to review your words", &format!("Words for today: {count}"))
}

/// Which words were already shown today, and in which interval the last one was.
#[derive(Serialize, Deserialize, Default)]
struct Shown {
    date: String,
    slot: i64,
    ids: Vec<i64>,
}

/// The display time is divided into equal intervals with one word in each. Intervals missed
/// while the computer was asleep do not add up. `None`: no words are shown now.
fn word_slot(s: &Settings, now: NaiveTime) -> Option<i64> {
    let from = NaiveTime::parse_from_str(&s.words_from, "%H:%M").ok()?;
    let to = NaiveTime::parse_from_str(&s.words_to, "%H:%M").ok()?;
    if !s.words_enabled || now < from || now >= to {
        return None;
    }
    Some((now - from).num_seconds() * s.words_per_day / (to - from).num_seconds())
}

fn word_reminder(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    let db = state.db();
    let now = Local::now();
    let Some(slot) = word_slot(&db.settings()?, now.time()) else { return Ok(()) };
    let date = now.date_naive().to_string();
    let mut shown = db
        .get_value("shown_words")?
        .and_then(|text| serde_json::from_str::<Shown>(&text).ok())
        .filter(|s| s.date == date)
        .unwrap_or(Shown { date, slot: -1, ids: vec![] });
    if shown.slot == slot {
        return Ok(());
    }
    let Some(word) = db.reminder_word(&shown.ids)? else { return Ok(()) };
    if shown.ids.contains(&word.id) {
        shown.ids.clear(); // All words were shown: start a new round.
    }
    shown.ids.push(word.id);
    shown.slot = slot;
    db.set_value("shown_words", &serde_json::to_string(&shown)?)?;
    drop(db);
    notify_word(app, &word)
}

/// Shows a word now, outside the schedule, to check how the notification looks.
pub fn show_sample(app: &AppHandle) -> Result<()> {
    let word = app.state::<State>().db().reminder_word(&[])?;
    match word {
        Some(word) => notify_word(app, &word),
        None => err("There are no new words and no words to review today, so there is nothing to show."),
    }
}

fn notify_word(app: &AppHandle, word: &Word) -> Result<()> {
    notify(app, word.id as i32, &word.term, &word_hint(word))
}

/// There must be no translation here: the word is shown so that the user can recall it.
fn word_hint(word: &Word) -> String {
    let ask = "Do you remember the translation? Click to check";
    if word.transcription.is_empty() {
        ask.into()
    } else {
        format!("{}\n{ask}", word.transcription)
    }
}

/// ID of the daily reminder. For word notifications it is the word ID.
const DAILY: i32 = 0;

fn notify(app: &AppHandle, id: i32, title: &str, body: &str) -> Result<()> {
    Ok(app.notification().builder().id(id).title(title).body(body).show()?)
}

/// macOS sends notifications of the active app straight to Notification Center if its delegate
/// does not answer "show". The delegate of the `mac-notification-sys` library has no such method,
/// so we add it ourselves, before the first notification.
#[cfg(target_os = "macos")]
fn show_banners_in_foreground() -> bool {
    use objc2::{
        ffi::class_addMethod,
        runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
        sel,
    };
    type Method = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) -> Bool;
    extern "C-unwind" fn present(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: *mut AnyObject) -> Bool {
        Bool::YES
    }
    let Some(class) = AnyClass::get(c"NotificationCenterDelegate") else {
        eprintln!("Notifications in the active window are not set up: the library has changed.");
        return false;
    };
    // SAFETY: the signature matches -userNotificationCenter:shouldPresentNotification:.
    unsafe {
        let imp = std::mem::transmute::<Method, Imp>(present);
        let selector = sel!(userNotificationCenter:shouldPresentNotification:);
        class_addMethod((class as *const AnyClass).cast_mut(), selector, imp, c"B@:@@".as_ptr()).as_bool()
    }
}

/// A click on a word opens its window, a click on the daily reminder opens training.
/// A word without a translation cannot be reviewed yet: it opens in the editor with its draft.
fn handle_clicks(app: &AppHandle) -> Result<()> {
    let handle = app.clone();
    app.notification().on_action(move |action| match action.notification().map(|n| n.id()) {
        Some(DAILY) | None => navigate(&handle, "study"),
        Some(id) => {
            let word = handle.state::<State>().db().get_word(id.into());
            if word.is_ok_and(|w| w.translations.is_empty()) {
                open_word(&handle, id.into());
            } else {
                show_card(&handle, id.into());
            }
        }
    })?;
    Ok(())
}

/// Saves a word that the user selected in another app and asks AI to fill it.
#[cfg(target_os = "macos")]
pub fn add_selected(app: &AppHandle, text: &str) {
    let added = app.state::<State>().db().add_selected(text);
    let show = |id: i64, title: &str, body: &str| {
        if let Err(e) = notify(app, id as i32, title, body) {
            eprintln!("Notification: {}", e.0);
        }
    };
    match added {
        Err(e) => show(DAILY.into(), "The word was not added", &e.0),
        Ok((word, deck, true)) => show(word.id, &word.term, &format!("Already in “{deck}”")),
        Ok((word, deck, false)) => {
            let _ = app.emit("changed", ());
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let filled = crate::fill_word(&app.state::<State>(), word.id).await;
                let _ = app.emit("changed", ());
                let body = match filled {
                    Ok(_) => format!("Added to “{deck}”. Click to check the translation from AI"),
                    Err(e) => format!("Added to “{deck}” without a translation. {}", e.0),
                };
                if let Err(e) = notify(&app, word.id as i32, &word.term, &body) {
                    eprintln!("Notification: {}", e.0);
                }
            });
        }
    }
}

pub fn open_word(app: &AppHandle, id: i64) {
    show_main(app);
    let _ = app.emit_to("main", "open-word", id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_comes_once_and_after_time() {
        let mut s = Settings::default(); // 19:00
        let at = |h| NaiveTime::from_hms_opt(h, 0, 0).unwrap();
        assert!(!reminder_is_due(&s, at(18), "d2", Some("d1")));
        assert!(reminder_is_due(&s, at(19), "d2", Some("d1")));
        assert!(reminder_is_due(&s, at(23), "d2", None));
        assert!(!reminder_is_due(&s, at(23), "d2", Some("d2")));
        s.reminder_enabled = false;
        assert!(!reminder_is_due(&s, at(23), "d2", None));
    }

    /// Fails if a new version of the library renames the delegate or adds this method itself.
    #[cfg(target_os = "macos")]
    #[test]
    fn banners_are_allowed_in_foreground() {
        use objc2::{msg_send, rc::Retained, runtime::{AnyClass, AnyObject}};
        assert!(show_banners_in_foreground());
        let class = AnyClass::get(c"NotificationCenterDelegate").unwrap();
        let none: *mut AnyObject = std::ptr::null_mut();
        let shown: bool = unsafe {
            let delegate: Retained<AnyObject> = msg_send![class, new];
            msg_send![&*delegate, userNotificationCenter: none, shouldPresentNotification: none]
        };
        assert!(shown);
    }

    #[test]
    fn notification_does_not_reveal_translation() {
        let word = Word {
            id: 1,
            deck_id: 1,
            term: "hatch".into(),
            translations: vec!["Luke".into()],
            transcription: "hætʃ".into(),
            grammar: String::new(),
            examples: vec![],
            hint: String::new(),
            note: String::new(),
            ai_context: String::new(),
            ai_draft: None,
            fsrs_card: None,
            due_at: None,
        };
        let hint = word_hint(&word);
        assert!(hint.contains("hætʃ") && !hint.contains("Luke"));
    }

    #[test]
    fn words_are_spread_evenly_over_the_day() {
        let mut s = Settings::default(); // 10 words, 10:00–21:00: one every 66 minutes
        let at = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();
        assert_eq!(word_slot(&s, at(9, 59)), None);
        assert_eq!(word_slot(&s, at(10, 0)), Some(0));
        assert_eq!(word_slot(&s, at(11, 5)), Some(0));
        assert_eq!(word_slot(&s, at(11, 6)), Some(1));
        assert_eq!(word_slot(&s, at(20, 59)), Some(9));
        assert_eq!(word_slot(&s, at(21, 0)), None);
        let slots: std::collections::BTreeSet<_> =
            (0..24 * 60).filter_map(|m| word_slot(&s, at(m / 60, m % 60))).collect();
        assert_eq!(slots.len(), 10);
        s.words_enabled = false;
        assert_eq!(word_slot(&s, at(12, 0)), None);
    }
}
