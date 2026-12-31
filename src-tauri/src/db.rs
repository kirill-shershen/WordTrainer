//! Schema, queries and backups.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{Days, Local, NaiveDate};
use rusqlite::{
    backup::Backup, functions::FunctionFlags, params, types::Type, Connection, OpenFlags,
    OptionalExtension, Row, Transaction,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::{
    ai::{Provider, CLAUDE},
    day::{day_end, day_of, day_start, now},
    error::{err, Result},
};

const SCHEMA_VERSION: i64 = 2;
const SCHEMA_V1: &str = "
CREATE TABLE decks (
  id            INTEGER PRIMARY KEY,
  name          TEXT NOT NULL UNIQUE,
  learning_lang TEXT NOT NULL,
  native_lang   TEXT NOT NULL,
  voice_id      TEXT
);
CREATE TABLE words (
  id            INTEGER PRIMARY KEY,
  deck_id       INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  term          TEXT NOT NULL,
  term_key      TEXT NOT NULL,
  translations  TEXT NOT NULL DEFAULT '[]',
  transcription TEXT NOT NULL DEFAULT '',
  grammar       TEXT NOT NULL DEFAULT '',
  examples      TEXT NOT NULL DEFAULT '[]',
  hint          TEXT NOT NULL DEFAULT '',
  note          TEXT NOT NULL DEFAULT '',
  ai_context    TEXT NOT NULL DEFAULT '',
  ai_draft      TEXT,
  fsrs_card     TEXT,
  due_at        INTEGER,
  created_at    INTEGER NOT NULL,
  UNIQUE (deck_id, term_key)
);
CREATE INDEX words_due ON words (due_at);
CREATE TABLE reviews (
  id               INTEGER PRIMARY KEY,
  word_id          INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
  mode             TEXT NOT NULL CHECK (mode IN ('cards', 'typing', 'listening')),
  answer           TEXT,
  suggested_rating INTEGER CHECK (suggested_rating BETWEEN 1 AND 4),
  rating           INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 4),
  reviewed_at      INTEGER NOT NULL
);
CREATE INDEX reviews_time ON reviews (reviewed_at);
CREATE INDEX reviews_word ON reviews (word_id, reviewed_at);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";
/// Words that import must skip. They belong to a language, not to a deck: import can create a new deck.
const SCHEMA_V2: &str = "
CREATE TABLE ignored (
  lang     TEXT NOT NULL,
  term_key TEXT NOT NULL,
  PRIMARY KEY (lang, term_key)
) WITHOUT ROWID;
";
/// Main language of a deck `d`: "en" for "en-US".
const DECK_LANG: &str = "lower(substr(d.learning_lang, 1, instr(d.learning_lang || '-', '-') - 1))";

/// How many words one training session can have.
const SESSION_LIMIT: i64 = 200;
const DAILY_BACKUPS: usize = 7;
/// The deck for words selected in other apps.
const SAVED_DECK: &str = "Saved words";
const MAX_SELECTED: usize = 80;

#[derive(Serialize, Deserialize, schemars::JsonSchema, Clone, Debug, PartialEq)]
pub struct Example {
    /// Sentence in the language the user learns
    pub text: String,
    /// Translation of the sentence into the native language
    pub translation: String,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema, Clone, Debug, PartialEq)]
pub struct WordDraft {
    /// Translations into the native language, from the most common meaning to the rarest
    pub translations: Vec<String>,
    /// Transcription or reading: IPA, pinyin, kana and so on
    pub transcription: String,
    /// Part of speech, gender, irregular forms; short, in the native language
    pub grammar: String,
    /// 2–3 short examples
    pub examples: Vec<Example>,
    /// Association that helps to remember the word, in the native language
    pub hint: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Deck {
    pub id: Option<i64>,
    pub name: String,
    pub learning_lang: String,
    pub native_lang: String,
    pub voice_id: Option<String>,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub due: i64,
    #[serde(default)]
    pub new: i64,
    #[serde(default)]
    pub drafts: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Word {
    pub id: i64,
    pub deck_id: i64,
    pub term: String,
    pub translations: Vec<String>,
    pub transcription: String,
    pub grammar: String,
    pub examples: Vec<Example>,
    pub hint: String,
    pub note: String,
    pub ai_context: String,
    pub ai_draft: Option<WordDraft>,
    pub fsrs_card: Option<Value>,
    pub due_at: Option<i64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct WordInput {
    pub id: Option<i64>,
    pub deck_id: i64,
    pub term: String,
    pub translations: Vec<String>,
    pub transcription: String,
    pub grammar: String,
    pub examples: Vec<Example>,
    pub hint: String,
    pub note: String,
    pub ai_context: String,
    /// The draft was reviewed: remove it when saving.
    pub clear_draft: bool,
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Imported {
    pub added: usize,
    pub duplicates: usize,
    pub ignored: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Saved {
    pub id: i64,
    /// The word is already in the deck; `id` points to it, and the changes are not saved.
    pub duplicate: bool,
}

#[derive(Serialize)]
pub struct WordList {
    pub total: i64,
    pub items: Vec<Word>,
}

#[derive(Deserialize)]
pub struct Review {
    pub word_id: i64,
    pub mode: String,
    pub answer: Option<String>,
    pub suggested_rating: Option<i64>,
    pub rating: i64,
    pub fsrs_card: Value,
    pub due_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub new_per_day: i64,
    pub reminder_enabled: bool,
    pub reminder_time: String,
    /// Word notifications during the day.
    pub words_enabled: bool,
    pub words_per_day: i64,
    pub words_from: String,
    pub words_to: String,
    pub shortcut: String,
    pub ai_provider: Provider,
    /// The chosen model of each provider, so that switching back keeps the choice.
    pub ai_models: BTreeMap<Provider, String>,
}

impl Settings {
    /// Empty if no model is chosen yet.
    pub fn ai_model(&self) -> &str {
        self.ai_models.get(&self.ai_provider).map_or("", String::as_str)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            new_per_day: 10,
            reminder_enabled: true,
            reminder_time: "19:00".into(),
            words_enabled: true,
            words_per_day: 10,
            words_from: "10:00".into(),
            words_to: "21:00".into(),
            shortcut: "Control+Alt+KeyW".into(),
            ai_provider: Provider::Anthropic,
            ai_models: BTreeMap::from([(Provider::Anthropic, CLAUDE.into())]),
        }
    }
}

#[derive(Serialize, Debug)]
pub struct DayCount {
    pub date: NaiveDate,
    pub count: i64,
}

#[derive(Serialize, Debug)]
pub struct ModeStats {
    pub mode: String,
    pub total: i64,
    pub correct: i64,
}

#[derive(Serialize, Debug)]
pub struct Stats {
    pub history: Vec<DayCount>,
    pub modes: Vec<ModeStats>,
    pub forecast: Vec<DayCount>,
}

/// Key for finding duplicates and for case-insensitive search.
pub fn normalize(text: &str) -> String {
    let text = text.nfc().collect::<String>().to_lowercase();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_list(items: &[String]) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for item in items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if !result.iter().any(|r| r == item) {
            result.push(item.into());
        }
    }
    result
}

fn json<T: DeserializeOwned>(row: &Row, column: &str) -> rusqlite::Result<T> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(e)))
}

fn json_opt<T: DeserializeOwned>(row: &Row, column: &str) -> rusqlite::Result<Option<T>> {
    match row.get::<_, Option<String>>(column)? {
        Some(_) => json(row, column).map(Some),
        None => Ok(None),
    }
}

fn read_word(row: &Row) -> rusqlite::Result<Word> {
    Ok(Word {
        id: row.get("id")?,
        deck_id: row.get("deck_id")?,
        term: row.get("term")?,
        translations: json(row, "translations")?,
        transcription: row.get("transcription")?,
        grammar: row.get("grammar")?,
        examples: json(row, "examples")?,
        hint: row.get("hint")?,
        note: row.get("note")?,
        ai_context: row.get("ai_context")?,
        ai_draft: json_opt(row, "ai_draft")?,
        fsrs_card: json_opt(row, "fsrs_card")?,
        due_at: row.get("due_at")?,
    })
}

fn insert_word(tx: &Transaction, w: &WordInput, created_at: i64) -> Result<Saved> {
    let key = normalize(&w.term);
    let inserted = tx
        .prepare_cached(
            "INSERT INTO words (deck_id, term, term_key, translations, transcription, grammar,
               examples, hint, note, ai_context, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (deck_id, term_key) DO NOTHING",
        )?
        .execute(params![
            w.deck_id,
            w.term.trim(),
            key,
            serde_json::to_string(&clean_list(&w.translations))?,
            w.transcription.trim(),
            w.grammar.trim(),
            serde_json::to_string(&w.examples)?,
            w.hint.trim(),
            w.note.trim(),
            w.ai_context.trim(),
            created_at
        ])?;
    if inserted == 1 {
        return Ok(Saved { id: tx.last_insert_rowid(), duplicate: false });
    }
    let id = tx.query_row(
        "SELECT id FROM words WHERE deck_id = ?1 AND term_key = ?2",
        params![w.deck_id, key],
        |r| r.get(0),
    )?;
    Ok(Saved { id, duplicate: true })
}

pub struct Db {
    conn: Connection,
    backups: PathBuf,
}

impl Db {
    pub fn open(dir: &Path) -> Result<Db> {
        let backups = dir.join("backups");
        fs::create_dir_all(&backups)?;
        let mut db = Db { conn: Connection::open(dir.join("wordtrainer.db"))?, backups };
        db.prepare()?;
        Ok(db)
    }

    /// Sets up the connection and updates the schema.
    fn prepare(&mut self) -> Result<()> {
        self.conn.pragma_update(None, "journal_mode", "WAL")?;
        self.conn.pragma_update(None, "foreign_keys", true)?;
        self.conn.create_scalar_function(
            "normalize",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(normalize(ctx.get_raw(0).as_str().unwrap_or(""))),
        )?;
        let version = user_version(&self.conn)?;
        if version > SCHEMA_VERSION {
            return err("The data was created by a newer version of WordTrainer. Update the app.");
        }
        if version == SCHEMA_VERSION {
            return Ok(());
        }
        // Restoring an old backup also gets here: keep the copy from the first update.
        let copy = self.backups.join(format!("before-update-v{SCHEMA_VERSION}.db"));
        if version > 0 && !copy.exists() {
            self.copy_to(&copy)?;
        }
        let tx = self.conn.transaction()?;
        if version < 1 {
            tx.execute_batch(SCHEMA_V1)?;
        }
        tx.execute_batch(SCHEMA_V2)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(())
    }

    // --- Decks ---

    pub fn list_decks(&self) -> Result<Vec<Deck>> {
        let mut st = self.conn.prepare(
            "SELECT d.*, count(w.id) AS total,
               count(CASE WHEN w.translations <> '[]' AND w.due_at < ?1 THEN 1 END) AS due,
               count(CASE WHEN w.translations <> '[]' AND w.fsrs_card IS NULL THEN 1 END) AS new,
               count(w.ai_draft) AS drafts
             FROM decks d LEFT JOIN words w ON w.deck_id = d.id
             GROUP BY d.id ORDER BY normalize(d.name)",
        )?;
        let rows = st.query_map([day_end(day_of(now()))], |r| {
            Ok(Deck {
                id: r.get("id")?,
                name: r.get("name")?,
                learning_lang: r.get("learning_lang")?,
                native_lang: r.get("native_lang")?,
                voice_id: r.get("voice_id")?,
                total: r.get("total")?,
                due: r.get("due")?,
                new: r.get("new")?,
                drafts: r.get("drafts")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_deck(&self, d: &Deck) -> Result<i64> {
        let name = d.name.trim();
        if name.is_empty() || d.learning_lang.is_empty() || d.native_lang.is_empty() {
            return err("Enter the deck name and both languages.");
        }
        let taken: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM decks WHERE normalize(name) = normalize(?1) AND id IS NOT ?2",
                params![name, d.id],
                |r| r.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return err("A deck with this name already exists.");
        }
        match d.id {
            Some(id) => {
                self.conn.execute(
                    "UPDATE decks SET name = ?2, learning_lang = ?3, native_lang = ?4, voice_id = ?5
                     WHERE id = ?1",
                    params![id, name, d.learning_lang, d.native_lang, d.voice_id],
                )?;
                Ok(id)
            }
            None => {
                self.conn.execute(
                    "INSERT INTO decks (name, learning_lang, native_lang, voice_id)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![name, d.learning_lang, d.native_lang, d.voice_id],
                )?;
                Ok(self.conn.last_insert_rowid())
            }
        }
    }

    pub fn delete_deck(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM decks WHERE id = ?1", [id])?;
        // SQLite can give the same ID to the next deck.
        self.conn.execute("DELETE FROM settings WHERE key = 'saved_deck' AND value = CAST(?1 AS TEXT)", [id])?;
        Ok(())
    }

    pub fn deck_langs(&self, id: i64) -> Result<(String, String)> {
        Ok(self.conn.query_row(
            "SELECT learning_lang, native_lang FROM decks WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    // --- Words ---

    /// `filter`: "all", "drafts" or "untranslated".
    pub fn list_words(
        &self,
        deck_id: Option<i64>,
        query: &str,
        filter: &str,
        limit: i64,
        offset: i64,
    ) -> Result<WordList> {
        let condition = match filter {
            "drafts" => "AND ai_draft IS NOT NULL",
            "untranslated" => "AND translations = '[]'",
            _ => "",
        };
        let from = format!(
            "FROM words WHERE (?1 IS NULL OR deck_id = ?1) {condition}
             AND (?2 = '' OR instr(term_key, ?2) OR instr(normalize(translations), ?2))"
        );
        let query = normalize(query);
        let total = self.conn.query_row(
            &format!("SELECT count(*) {from}"),
            params![deck_id, query],
            |r| r.get(0),
        )?;
        let mut st = self
            .conn
            .prepare(&format!("SELECT * {from} ORDER BY id DESC LIMIT ?3 OFFSET ?4"))?;
        let items = st
            .query_map(params![deck_id, query, limit, offset], read_word)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(WordList { total, items })
    }

    pub fn get_word(&self, id: i64) -> Result<Word> {
        match self
            .conn
            .query_row("SELECT * FROM words WHERE id = ?1", [id], read_word)
            .optional()?
        {
            Some(word) => Ok(word),
            None => err("Word not found."),
        }
    }

    pub fn save_word(&mut self, w: &WordInput) -> Result<Saved> {
        if normalize(&w.term).is_empty() {
            return err("Enter a word.");
        }
        let tx = self.conn.transaction()?;
        let saved = match w.id {
            None => insert_word(&tx, w, now())?,
            Some(id) => {
                let key = normalize(&w.term);
                let other: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM words WHERE deck_id = ?1 AND term_key = ?2 AND id <> ?3",
                        params![w.deck_id, key, id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(id) = other {
                    return Ok(Saved { id, duplicate: true });
                }
                let changed = tx.execute(
                    "UPDATE words SET deck_id = ?2, term = ?3, term_key = ?4, translations = ?5,
                       transcription = ?6, grammar = ?7, examples = ?8, hint = ?9, note = ?10,
                       ai_context = ?11, ai_draft = CASE WHEN ?12 THEN NULL ELSE ai_draft END
                     WHERE id = ?1",
                    params![
                        id,
                        w.deck_id,
                        w.term.trim(),
                        key,
                        serde_json::to_string(&clean_list(&w.translations))?,
                        w.transcription.trim(),
                        w.grammar.trim(),
                        serde_json::to_string(&w.examples)?,
                        w.hint.trim(),
                        w.note.trim(),
                        w.ai_context.trim(),
                        w.clear_draft
                    ],
                )?;
                if changed == 0 {
                    return err("Word not found.");
                }
                Saved { id, duplicate: false }
            }
        };
        // The user added the word by hand, so it is wanted again.
        tx.execute(
            &format!(
                "DELETE FROM ignored WHERE term_key = ?2
                 AND lang = (SELECT {DECK_LANG} FROM decks d WHERE d.id = ?1)"
            ),
            params![w.deck_id, normalize(&w.term)],
        )?;
        tx.commit()?;
        Ok(saved)
    }

    /// Adds a word selected in another app to a special deck. If a deck with the same language already
    /// has the word, returns that one. The result: the word, its deck and if it was there before.
    pub fn add_selected(&mut self, text: &str) -> Result<(Word, String, bool)> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let term = text.trim_matches(|c: char| " .,;:!?…\"“”„«»()[]".contains(c));
        if term.is_empty() || term.chars().count() > MAX_SELECTED {
            return err("Select one word or a short phrase.");
        }
        let deck = self.saved_deck()?;
        let found: Option<i64> = self
            .conn
            .query_row(
                &format!(
                    "SELECT w.id FROM words w JOIN decks d ON d.id = w.deck_id
                     WHERE w.term_key = ?1 AND {DECK_LANG} = (SELECT {DECK_LANG} FROM decks d WHERE d.id = ?2)
                     ORDER BY d.id = ?2 DESC LIMIT 1"
                ),
                params![normalize(term), deck],
                |r| r.get(0),
            )
            .optional()?;
        let id = match found {
            Some(id) => id,
            None => self.save_word(&WordInput { deck_id: deck, term: term.into(), ..Default::default() })?.id,
        };
        let word = self.get_word(id)?;
        let name =
            self.conn.query_row("SELECT name FROM decks WHERE id = ?1", [word.deck_id], |r| r.get(0))?;
        Ok((word, name, found.is_some()))
    }

    /// The ID is remembered, so the user can rename the deck. A new deck takes the languages of the
    /// biggest one.
    fn saved_deck(&self) -> Result<i64> {
        let known: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM decks WHERE id = CAST(?1 AS INTEGER) OR normalize(name) = normalize(?2)
                 ORDER BY id = CAST(?1 AS INTEGER) DESC LIMIT 1",
                params![self.get_value("saved_deck")?.unwrap_or_default(), SAVED_DECK],
                |r| r.get(0),
            )
            .optional()?;
        let id = match known {
            Some(id) => id,
            None => {
                let created = self.conn.execute(
                    "INSERT INTO decks (name, learning_lang, native_lang, voice_id)
                     SELECT ?1, learning_lang, native_lang, voice_id FROM decks d
                     ORDER BY (SELECT count(*) FROM words WHERE deck_id = d.id) DESC LIMIT 1",
                    [SAVED_DECK],
                )?;
                if created == 0 {
                    return err("First create a deck in WordTrainer.");
                }
                self.conn.last_insert_rowid()
            }
        };
        self.set_value("saved_deck", &id.to_string())?;
        Ok(id)
    }

    /// `ignore`: import will also skip these words in the future.
    pub fn delete_words(&mut self, ids: &[i64], ignore: bool) -> Result<()> {
        let tx = self.conn.transaction()?;
        for id in ids {
            if ignore {
                tx.execute(
                    &format!(
                        "INSERT OR IGNORE INTO ignored (lang, term_key)
                         SELECT {DECK_LANG}, w.term_key FROM words w JOIN decks d ON d.id = w.deck_id
                         WHERE w.id = ?1"
                    ),
                    [id],
                )?;
            }
            tx.execute("DELETE FROM words WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Adds all words or none.
    pub fn import_words(&mut self, words: &[WordInput]) -> Result<Imported> {
        let created = now();
        let tx = self.conn.transaction()?;
        let mut result = Imported::default();
        let is_ignored = format!(
            "SELECT 1 FROM decks d JOIN ignored i ON i.lang = {DECK_LANG}
             WHERE d.id = ?1 AND i.term_key = ?2"
        );
        for word in words {
            if tx.prepare_cached(&is_ignored)?.exists(params![word.deck_id, normalize(&word.term)])? {
                result.ignored += 1;
            } else if insert_word(&tx, word, created)?.duplicate {
                result.duplicates += 1;
            } else {
                result.added += 1;
            }
        }
        tx.commit()?;
        Ok(result)
    }

    /// The word could be changed or deleted during the request: then the draft is not needed.
    pub fn set_draft(&self, word: &Word, draft: &WordDraft) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE words SET ai_draft = ?3 WHERE id = ?1 AND term = ?2",
            params![word.id, word.term, serde_json::to_string(draft)?],
        )?;
        if changed == 0 {
            return err("The word was changed or deleted while AI was preparing the answer.");
        }
        Ok(())
    }

    pub fn reject_draft(&self, id: i64) -> Result<()> {
        self.conn.execute("UPDATE words SET ai_draft = NULL WHERE id = ?1", [id])?;
        Ok(())
    }

    // --- Training ---

    pub fn due_count(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM words WHERE translations <> '[]' AND due_at < ?1",
            [day_end(day_of(now()))],
            |r| r.get(0),
        )?)
    }

    /// A word for a notification: first the words to review today, then any new word. The daily limit
    /// of new words is only for training. A word scheduled for another day is never shown.
    /// `shown`: words already shown today; they repeat only when there are no others.
    pub fn reminder_word(&self, shown: &[i64]) -> Result<Option<Word>> {
        let word = self
            .conn
            .query_row(
                "SELECT * FROM words WHERE translations <> '[]' AND (fsrs_card IS NULL OR due_at < ?2)
                 AND id NOT IN (SELECT value FROM json_each(?1))
                 ORDER BY fsrs_card IS NULL, random() LIMIT 1",
                params![serde_json::to_string(shown)?, day_end(day_of(now()))],
                read_word,
            )
            .optional()?;
        if word.is_none() && !shown.is_empty() {
            return self.reminder_word(&[]);
        }
        Ok(word)
    }

    pub fn study_queue(&self, deck_id: Option<i64>) -> Result<Vec<Word>> {
        let today = day_of(now());
        let mut words: Vec<Word> = self
            .conn
            .prepare(
                "SELECT * FROM words WHERE (?1 IS NULL OR deck_id = ?1)
                 AND translations <> '[]' AND due_at < ?2 ORDER BY due_at LIMIT ?3",
            )?
            .query_map(params![deck_id, day_end(today), SESSION_LIMIT], read_word)?
            .collect::<rusqlite::Result<_>>()?;

        let started_today: i64 = self.conn.query_row(
            "SELECT count(DISTINCT word_id) FROM reviews r WHERE reviewed_at >= ?1
             AND NOT EXISTS (SELECT 1 FROM reviews e WHERE e.word_id = r.word_id AND e.reviewed_at < ?1)",
            [day_start(today)],
            |r| r.get(0),
        )?;
        let new = (self.settings()?.new_per_day - started_today)
            .min(SESSION_LIMIT - words.len() as i64)
            .max(0);
        let mut st = self.conn.prepare(
            "SELECT * FROM words WHERE (?1 IS NULL OR deck_id = ?1)
             AND translations <> '[]' AND fsrs_card IS NULL ORDER BY id LIMIT ?2",
        )?;
        for word in st.query_map(params![deck_id, new], read_word)? {
            words.push(word?);
        }
        Ok(words)
    }

    pub fn save_review(&mut self, r: &Review) -> Result<()> {
        if !r.fsrs_card.is_object() {
            return err("Invalid word schedule.");
        }
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE words SET fsrs_card = ?2, due_at = ?3 WHERE id = ?1",
            params![r.word_id, r.fsrs_card.to_string(), r.due_at],
        )?;
        if changed == 0 {
            return err("Word not found.");
        }
        tx.execute(
            "INSERT INTO reviews (word_id, mode, answer, suggested_rating, rating, reviewed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![r.word_id, r.mode, r.answer, r.suggested_rating, r.rating, now()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn stats(&self, deck_id: Option<i64>) -> Result<Stats> {
        const HISTORY: u64 = 30;
        const FORECAST: u64 = 14;
        let today = day_of(now());
        let first = today - Days::new(HISTORY - 1);

        let mut history: BTreeMap<NaiveDate, i64> =
            (0..HISTORY).map(|i| (first + Days::new(i), 0)).collect();
        let mut modes: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        let mut st = self.conn.prepare(
            "SELECT r.reviewed_at, r.mode, r.rating FROM reviews r JOIN words w ON w.id = r.word_id
             WHERE r.reviewed_at >= ?1 AND (?2 IS NULL OR w.deck_id = ?2)",
        )?;
        let mut rows = st.query(params![day_start(first), deck_id])?;
        while let Some(row) = rows.next()? {
            if let Some(count) = history.get_mut(&day_of(row.get(0)?)) {
                *count += 1;
            }
            let mode = modes.entry(row.get(1)?).or_default();
            mode.0 += 1;
            mode.1 += (row.get::<_, i64>(2)? > 1) as i64;
        }

        let mut forecast: BTreeMap<NaiveDate, i64> =
            (0..FORECAST).map(|i| (today + Days::new(i), 0)).collect();
        let mut st = self.conn.prepare(
            "SELECT due_at FROM words WHERE translations <> '[]' AND due_at < ?1
             AND (?2 IS NULL OR deck_id = ?2)",
        )?;
        let mut rows = st.query(params![day_start(today + Days::new(FORECAST)), deck_id])?;
        while let Some(row) = rows.next()? {
            // Overdue words count as today.
            if let Some(count) = forecast.get_mut(&day_of(row.get(0)?).max(today)) {
                *count += 1;
            }
        }

        let list = |map: BTreeMap<NaiveDate, i64>| {
            map.into_iter().map(|(date, count)| DayCount { date, count }).collect()
        };
        Ok(Stats {
            history: list(history),
            modes: modes
                .into_iter()
                .map(|(mode, (total, correct))| ModeStats { mode, total, correct })
                .collect(),
            forecast: list(forecast),
        })
    }

    // --- Settings ---

    pub fn get_value(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_value(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    pub fn settings(&self) -> Result<Settings> {
        Ok(match self.get_value("settings")? {
            Some(text) => serde_json::from_str(&text)?,
            None => Settings::default(),
        })
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        if !(0..=1000).contains(&s.new_per_day) {
            return err("The number of new words must be from 0 to 1000.");
        }
        let time = |text: &str| chrono::NaiveTime::parse_from_str(text, "%H:%M");
        let (Ok(_), Ok(from), Ok(to)) =
            (time(&s.reminder_time), time(&s.words_from), time(&s.words_to))
        else {
            return err("Enter the reminder time as HH:MM.");
        };
        if !(1..=100).contains(&s.words_per_day) {
            return err("The number of word notifications must be from 1 to 100 a day.");
        }
        if from >= to {
            return err("The start time for showing words must be before the end time.");
        }
        self.set_value("settings", &serde_json::to_string(s)?)
    }

    // --- Backups ---

    pub fn backups_dir(&self) -> &Path {
        &self.backups
    }

    /// Writes to a temporary file nearby first, so that a failure does not damage the old backup.
    pub fn copy_to(&self, path: &Path) -> Result<()> {
        let mut temp = path.as_os_str().to_owned();
        temp.push(".part");
        let temp = PathBuf::from(temp);
        if temp.exists() {
            fs::remove_file(&temp)?;
        }
        self.conn.execute("VACUUM INTO ?1", [temp.to_string_lossy()])?;
        fs::rename(&temp, path)?;
        Ok(())
    }

    pub fn daily_backup(&self) -> Result<()> {
        let path = self.backups.join(format!("wordtrainer-{}.db", day_of(now())));
        if path.exists() {
            return Ok(());
        }
        self.copy_to(&path)?;
        let mut daily: Vec<PathBuf> = fs::read_dir(&self.backups)?
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                name.starts_with("wordtrainer-") && name.ends_with(".db")
            })
            .collect();
        daily.sort();
        for old in daily.iter().rev().skip(DAILY_BACKUPS) {
            fs::remove_file(old)?;
        }
        Ok(())
    }

    /// Replaces the data with the backup. The current data is saved before that.
    pub fn restore(&mut self, path: &Path) -> Result<()> {
        const BAD: &str = "The file is damaged or is not a WordTrainer backup.";
        let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let check = |sql: &str| source.query_row(sql, [], |r| r.get::<_, String>(0));
        if check("PRAGMA integrity_check").ok().as_deref() != Some("ok") {
            return err(BAD);
        }
        let version = user_version(&source)?;
        if version > SCHEMA_VERSION {
            return err("The backup was created by a newer version of WordTrainer. Update the app.");
        }
        let tables: i64 = source.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table'
             AND name IN ('decks', 'words', 'reviews', 'settings')",
            [],
            |r| r.get(0),
        )?;
        if version < 1 || tables != 4 {
            return err(BAD);
        }
        let stamp = Local::now().format("%Y-%m-%d-%H%M%S%3f");
        self.copy_to(&self.backups.join(format!("before-restore-{stamp}.db")))?;
        Backup::new(&source, &mut self.conn)?.run_to_completion(1000, Duration::ZERO, None)?;
        self.prepare()
    }
}

fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn open() -> (tempfile::TempDir, Db, i64) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let deck = db
            .save_deck(&Deck {
                id: None,
                name: "English".into(),
                learning_lang: "en".into(),
                native_lang: "ru".into(),
                voice_id: None,
                total: 0,
                due: 0,
                new: 0,
                drafts: 0,
            })
            .unwrap();
        (dir, db, deck)
    }

    fn word(deck_id: i64, term: &str) -> WordInput {
        WordInput {
            deck_id,
            term: term.into(),
            translations: vec!["Übung".into()],
            ..Default::default()
        }
    }

    fn review(word_id: i64, rating: i64, due_at: i64) -> Review {
        Review {
            word_id,
            mode: "typing".into(),
            answer: Some("x".into()),
            suggested_rating: Some(rating),
            rating,
            fsrs_card: serde_json::json!({"state": 2}),
            due_at,
        }
    }

    #[test]
    fn duplicates_are_found_regardless_of_case_and_unicode_form() {
        let (_d, mut db, deck) = open();
        let first = db.save_word(&word(deck, "Café  au lait")).unwrap();
        let again = db.save_word(&word(deck, " cafe\u{301} AU lait")).unwrap();
        assert_eq!(again, Saved { id: first.id, duplicate: true });
        let other = db.save_word(&word(deck, "tea")).unwrap();
        let renamed = WordInput { id: Some(other.id), ..word(deck, "CAFÉ au lait") };
        assert!(db.save_word(&renamed).unwrap().duplicate);
        assert_eq!(db.get_word(other.id).unwrap().term, "tea");
        assert!(db.save_word(&word(deck, "  ")).is_err());
    }

    #[test]
    fn import_skips_ignored_words() {
        let (_d, mut db, deck) = open();
        let new_deck = |name: &str, lang: &str| {
            db.save_deck(&Deck { id: None, name: name.into(), learning_lang: lang.into(), ..db.list_decks().unwrap().remove(0) })
                .unwrap()
        };
        let (us, german) = (new_deck("US", "en-US"), new_deck("German", "de"));
        let id = db.save_word(&word(deck, "Café")).unwrap().id;
        let plain = db.save_word(&word(deck, "tea")).unwrap().id;
        db.delete_words(&[id], true).unwrap();
        db.delete_words(&[plain], false).unwrap();

        let result = |added, duplicates, ignored| Imported { added, duplicates, ignored };
        let file = |deck| [word(deck, "CAFE\u{301}"), word(deck, "tea")];
        assert_eq!(db.import_words(&file(deck)).unwrap(), result(1, 0, 1));
        assert_eq!(db.import_words(&file(us)).unwrap(), result(1, 0, 1));
        assert_eq!(db.import_words(&file(german)).unwrap(), result(2, 0, 0));

        // A word added by hand is not ignored any more.
        assert!(!db.save_word(&word(deck, "café")).unwrap().duplicate);
        assert_eq!(db.import_words(&file(us)).unwrap(), result(1, 1, 0));
    }

    #[test]
    fn selected_words_go_to_special_deck() {
        let (_d, mut db, deck) = open();
        db.save_word(&word(deck, "house")).unwrap();
        let (added, name, existed) = db.add_selected(" “Ubiquitous,”\n").unwrap();
        assert_eq!((added.term.as_str(), name.as_str(), existed), ("Ubiquitous", SAVED_DECK, false));
        assert_eq!(db.deck_langs(added.deck_id).unwrap(), db.deck_langs(deck).unwrap());

        // The word is not added twice, even if it is in another deck.
        assert_eq!(db.add_selected("ubiquitous").unwrap().0.id, added.id);
        let (_, name, existed) = db.add_selected("House").unwrap();
        assert_eq!((name.as_str(), existed), ("English", true));

        // The deck can be renamed. After deleting it, a new one is created.
        db.conn.execute("UPDATE decks SET name = 'Web' WHERE id = ?1", [added.deck_id]).unwrap();
        assert_eq!(db.add_selected("take  off").unwrap().1, "Web");
        db.delete_deck(added.deck_id).unwrap();
        let other = Deck { id: None, name: "Other".into(), ..db.list_decks().unwrap().remove(0) };
        assert_eq!(db.save_deck(&other).unwrap(), added.deck_id);
        assert_eq!(db.add_selected("take off").unwrap().1, SAVED_DECK);

        assert!(db.add_selected(" … ").is_err() && db.add_selected(&"long ".repeat(30)).is_err());
        db.conn.execute("DELETE FROM decks", []).unwrap();
        assert!(db.add_selected("word").unwrap_err().0.contains("create a deck"));
    }

    #[test]
    fn updates_old_database_and_keeps_copy() {
        let dir = tempfile::tempdir().unwrap();
        let old = Connection::open(dir.path().join("wordtrainer.db")).unwrap();
        old.execute_batch(SCHEMA_V1).unwrap();
        old.execute_batch(
            "INSERT INTO decks VALUES (1, 'Old', 'en', 'ru', NULL);
             INSERT INTO words (deck_id, term, term_key, created_at) VALUES (1, 'house', 'house', 1);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(old);
        let mut db = Db::open(dir.path()).unwrap();
        assert_eq!(db.list_words(None, "", "all", 10, 0).unwrap().total, 1);
        let copy = db.backups.join("before-update-v2.db");
        assert_eq!(user_version(&Connection::open(&copy).unwrap()).unwrap(), 1);
        db.delete_words(&[1], true).unwrap();

        // A backup in the old format is updated too.
        db.restore(&copy).unwrap();
        assert_eq!(db.import_words(&[word(1, "house"), word(1, "tea")]).unwrap().added, 1);
        drop(db);
        Db::open(dir.path()).unwrap();
    }

    #[test]
    fn search_ignores_non_ascii_case() {
        let (_d, mut db, deck) = open();
        db.save_word(&word(deck, "house")).unwrap();
        assert_eq!(db.list_words(None, "ÜBU", "all", 10, 0).unwrap().total, 1);
        assert_eq!(db.list_words(Some(deck), "missing", "all", 10, 0).unwrap().total, 0);
    }

    #[test]
    fn queue_puts_due_first_and_limits_new_words() {
        let (_d, mut db, deck) = open();
        let ids: Vec<i64> = (0..20)
            .map(|i| db.save_word(&word(deck, &format!("w{i}"))).unwrap().id)
            .collect();
        db.save_word(&WordInput { translations: vec![], ..word(deck, "raw") }).unwrap();
        assert_eq!(db.study_queue(None).unwrap().len(), 10);

        // Three new words were started today: one is due, so 7 new words are left.
        db.save_review(&review(ids[0], 3, now() - 1)).unwrap();
        db.save_review(&review(ids[1], 3, day_end(day_of(now())))).unwrap();
        db.save_review(&review(ids[2], 1, day_end(day_of(now())))).unwrap();
        let queue = db.study_queue(Some(deck)).unwrap();
        assert_eq!(queue.len(), 8);
        assert_eq!(queue[0].id, ids[0]);
        assert_eq!(db.due_count().unwrap(), 1);

        // A word started yesterday does not use today's limit.
        db.conn
            .execute("UPDATE reviews SET reviewed_at = reviewed_at - 86400000 * 2", [])
            .unwrap();
        assert_eq!(db.study_queue(None).unwrap().len(), 11);
    }

    #[test]
    fn reminder_shows_due_and_new_words_but_not_later_ones() {
        let (_d, mut db, deck) = open();
        assert!(db.reminder_word(&[]).unwrap().is_none());
        let ids: Vec<i64> =
            ["new", "later", "due"].iter().map(|t| db.save_word(&word(deck, t)).unwrap().id).collect();
        db.save_word(&WordInput { translations: vec![], ..word(deck, "raw") }).unwrap();
        let in_three_days = now() + 86_400_000 * 3;
        db.save_review(&review(ids[1], 3, in_three_days)).unwrap();
        db.save_review(&review(ids[2], 3, now() - 1)).unwrap();
        let mut shown = Vec::new();
        for expected in ["due", "new"] {
            let w = db.reminder_word(&shown).unwrap().unwrap();
            assert_eq!(w.term, expected);
            shown.push(w.id);
        }
        // Everything was shown: a new round starts, still without "later".
        assert_eq!(db.reminder_word(&shown).unwrap().unwrap().term, "due");

        // The daily limit of new words does not stop notifications.
        db.save_settings(&Settings { new_per_day: 0, ..db.settings().unwrap() }).unwrap();
        assert_eq!(db.reminder_word(&[ids[2]]).unwrap().unwrap().term, "new");

        // All words are scheduled for later: nothing to show today.
        db.save_review(&review(ids[0], 3, in_three_days)).unwrap();
        db.save_review(&review(ids[2], 3, in_three_days)).unwrap();
        assert!(db.reminder_word(&shown).unwrap().is_none());
        assert!(db.reminder_word(&[]).unwrap().is_none());
    }

    #[test]
    fn settings_are_validated_and_old_ones_still_load() {
        let (_d, db, _) = open();
        db.set_value("settings", r#"{"new_per_day":5,"reminder_time":"08:00"}"#).unwrap();
        let s = db.settings().unwrap();
        assert_eq!((s.new_per_day, s.words_per_day), (5, 10));
        assert_eq!((s.ai_provider, s.ai_model()), (Provider::Anthropic, CLAUDE));
        db.save_settings(&Settings { ai_provider: Provider::OpenAi, ..s }).unwrap();
        let mut s = db.settings().unwrap();
        assert_eq!(s.ai_model(), "");
        s.ai_models.insert(Provider::OpenAi, "gpt".into());
        db.save_settings(&s).unwrap();
        assert_eq!(db.settings().unwrap(), s);
        assert!(db.get_value("settings").unwrap().unwrap().contains(r#""openai":"gpt""#));
        assert!(db.save_settings(&s).is_ok());
        assert!(db.save_settings(&Settings { words_per_day: 0, ..s.clone() }).is_err());
        assert!(db.save_settings(&Settings { words_from: "21:00".into(), ..s.clone() }).is_err());
        assert!(db.save_settings(&Settings { words_to: "".into(), ..s }).is_err());
    }

    #[test]
    fn failed_review_changes_nothing() {
        let (_d, mut db, deck) = open();
        let id = db.save_word(&word(deck, "house")).unwrap().id;
        assert!(db.save_review(&review(id, 9, 5)).is_err());
        assert_eq!(db.get_word(id).unwrap().due_at, None);
    }

    #[test]
    fn stats_count_reviews_accuracy_and_forecast() {
        let (_d, mut db, deck) = open();
        let a = db.save_word(&word(deck, "a")).unwrap().id;
        let b = db.save_word(&word(deck, "b")).unwrap().id;
        db.save_review(&review(a, 1, now() - 86_400_000 * 3)).unwrap();
        db.save_review(&review(b, 3, now() + 86_400_000 * 2)).unwrap();
        let s = db.stats(Some(deck)).unwrap();
        assert_eq!((s.history.len(), s.forecast.len()), (30, 14));
        assert_eq!(s.history[29].count, 2);
        assert_eq!((s.modes[0].total, s.modes[0].correct), (2, 1));
        assert_eq!((s.forecast[0].count, s.forecast[2].count), (1, 1));
        assert!(db.stats(Some(deck + 1)).unwrap().modes.is_empty());
    }

    #[test]
    fn draft_is_kept_until_decision() {
        let (_d, mut db, deck) = open();
        let id = db.save_word(&word(deck, "bank")).unwrap().id;
        let w = db.get_word(id).unwrap();
        let draft = WordDraft {
            translations: vec!["Ufer".into()],
            transcription: "bæŋk".into(),
            grammar: String::new(),
            examples: vec![],
            hint: String::new(),
        };
        db.set_draft(&w, &draft).unwrap();
        db.save_word(&WordInput { id: Some(id), ..word(deck, "bank") }).unwrap();
        assert_eq!(db.get_word(id).unwrap().ai_draft, Some(draft.clone()));
        db.save_word(&WordInput { id: Some(id), clear_draft: true, ..word(deck, "banks") }).unwrap();
        assert_eq!(db.get_word(id).unwrap().ai_draft, None);
        assert!(db.set_draft(&w, &draft).is_err(), "the word is different now");
    }

    #[test]
    fn deleting_deck_removes_words_and_reviews() {
        let (_d, mut db, deck) = open();
        let id = db.save_word(&word(deck, "a")).unwrap().id;
        db.save_review(&review(id, 3, 1)).unwrap();
        db.delete_deck(deck).unwrap();
        let left: i64 = db
            .conn
            .query_row("SELECT (SELECT count(*) FROM words) + (SELECT count(*) FROM reviews)", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn backup_and_restore() {
        let (dir, mut db, deck) = open();
        db.save_word(&word(deck, "saved")).unwrap();
        let copy = dir.path().join("köpie.db");
        db.copy_to(&copy).unwrap();
        db.copy_to(&copy).unwrap();
        db.save_word(&word(deck, "later")).unwrap();
        db.restore(&copy).unwrap();
        assert_eq!(db.list_words(None, "", "all", 10, 0).unwrap().total, 1);
        db.save_word(&word(deck, "works after restore")).unwrap();

        // The data from before the restore is available in a separate backup.
        let before = fs::read_dir(db.backups_dir()).unwrap().next().unwrap().unwrap().path();
        db.restore(&before).unwrap();
        assert_eq!(db.list_words(None, "later", "all", 10, 0).unwrap().total, 1);

        let bad = dir.path().join("bad.db");
        fs::write(&bad, "not a database").unwrap();
        assert!(db.restore(&bad).is_err());
        let foreign = dir.path().join("foreign.db");
        Connection::open(&foreign).unwrap().execute_batch("CREATE TABLE x (y)").unwrap();
        assert!(db.restore(&foreign).is_err());
        assert_eq!(db.list_words(None, "", "all", 10, 0).unwrap().total, 2);
    }

    #[test]
    fn keeps_seven_daily_backups() {
        let (_d, db, _) = open();
        for i in 1..=9 {
            fs::write(db.backups.join(format!("wordtrainer-2020-01-0{i}.db")), "").unwrap();
        }
        fs::write(db.backups.join("before-restore-x.db"), "").unwrap();
        db.daily_backup().unwrap();
        db.daily_backup().unwrap();
        assert_eq!(fs::read_dir(&db.backups).unwrap().count(), DAILY_BACKUPS + 1);
        assert!(!db.backups.join("wordtrainer-2020-01-03.db").exists());
    }

    /// Q2: 20,000 words, search and queue take no more than 100 ms (the debug build has a bigger limit).
    #[test]
    fn large_deck_is_fast() {
        let (_d, mut db, deck) = open();
        let words: Vec<_> = (0..20_000).map(|i| word(deck, &format!("word {i}"))).collect();
        assert_eq!(db.import_words(&words).unwrap().added, 20_000);
        assert_eq!(db.import_words(&words[..5]).unwrap().duplicates, 5);
        let limit = if cfg!(debug_assertions) { 1000 } else { 100 };
        for (name, run) in [
            ("search", Box::new(|| drop(db.list_words(None, "übung", "all", 100, 0).unwrap())) as Box<dyn Fn()>),
            ("queue", Box::new(|| drop(db.study_queue(None).unwrap()))),
        ] {
            let start = std::time::Instant::now();
            run();
            let ms = start.elapsed().as_millis();
            println!("{name}: {ms} ms");
            assert!(ms < limit, "{name}: {ms} ms");
        }
    }
}
