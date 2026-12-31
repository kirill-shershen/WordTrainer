# WordTrainer: architecture

Date: 27 December 2026. Requirements and their numbers (D1, T5 and so on): [requirements.md](requirements.md).

## 1. Overview

```mermaid
flowchart LR
  subgraph UI["Interface: TypeScript, WebView"]
    Main["Main window"]
    Quick["Quick add"]
    Card["Word window"]
    Logic["FSRS and answer check"]
  end
  subgraph Core["Core: Rust"]
    Cmd["Tauri commands"]
    Import["APKG and TXT import"]
    AI["AI client"]
    Sys["Tray, shortcut, reminders"]
  end
  Main --> Logic
  Main --> Cmd
  Quick --> Cmd
  Card --> Logic
  Card --> Cmd
  Cmd --> DB[("SQLite")]
  Cmd --> AI
  Cmd --> Import
  Import --> DB
  Sys --> DB
  AI --> Key["OS password storage"]
  AI --> API["AI API"]
  Cmd --> TTS["OS voice"]
```

The line between the parts:

- **Rust** owns the data, files, network and API key.
- **TypeScript** is responsible for the interface, the schedule and the answer check. It has no direct access to the database, network or key.

## 2. Technologies

| Task | Choice | Why |
|---|---|---|
| App shell | Tauri 2 | Decision from the interview; one codebase for macOS and Windows |
| Interface | React + Vite | A common choice that is enough for a few screens |
| Database | SQLite with `rusqlite` | The same library reads the database inside APKG; import is one transaction |
| Schedule | `ts-fsrs` 6, FSRS-6 model | A ready implementation (MIT) |
| Voice | `tauri-plugin-tts` | System voices: `AVSpeechSynthesizer` on macOS, WinRT on Windows |
| AI | Official Rust SDK `anthropic`; `reqwest` for the other providers | The SDK already uses `reqwest`. The key never gets to the WebView after saving, and the answer is parsed into types |
| API key | `keyring` | Keychain on macOS, Credential Manager on Windows |
| System | Official Tauri plugins: `global-shortcut`, `notification`, `autostart`, `single-instance`, `dialog`, `opener` | Ready solutions; the tray is a part of Tauri itself |

Why not `speechSynthesis` from the WebView: according to a [WebKit report](https://bugs.webkit.org/show_bug.cgi?id=290497), on macOS it does not show voices that the user downloaded in the system settings. This is critical for rare languages.

## 3. Data

The file `wordtrainer.db` is in the app data folder. WAL and `foreign_keys` are on. The schema version is stored in `PRAGMA user_version`. The current version is 2. Before a schema update, the app saves a copy to `backups/before-update-vN.db`.

```sql
CREATE TABLE decks (
  id            INTEGER PRIMARY KEY,
  name          TEXT NOT NULL UNIQUE,
  learning_lang TEXT NOT NULL,          -- BCP 47: en, ja, ar, pt-BR
  native_lang   TEXT NOT NULL,
  voice_id      TEXT                    -- NULL: default voice
);

CREATE TABLE words (
  id            INTEGER PRIMARY KEY,
  deck_id       INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  term          TEXT NOT NULL,
  term_key      TEXT NOT NULL,          -- normalized word, for finding duplicates
  translations  TEXT NOT NULL DEFAULT '[]',  -- JSON: ["Ufer", "Bank"]
  transcription TEXT NOT NULL DEFAULT '',
  grammar       TEXT NOT NULL DEFAULT '',
  examples      TEXT NOT NULL DEFAULT '[]',  -- JSON: [{"text", "translation"}]
  hint          TEXT NOT NULL DEFAULT '',
  note          TEXT NOT NULL DEFAULT '',
  ai_context    TEXT NOT NULL DEFAULT '',
  ai_draft      TEXT,                   -- JSON from AI; NULL: no draft
  fsrs_card     TEXT,                   -- JSON of the ts-fsrs card; NULL: new word
  due_at        INTEGER,                -- Unix, ms; copy of the due date from fsrs_card
  created_at    INTEGER NOT NULL,
  UNIQUE (deck_id, term_key)
);
CREATE INDEX words_due ON words (due_at);

CREATE TABLE reviews (
  id               INTEGER PRIMARY KEY,
  word_id          INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
  mode             TEXT NOT NULL CHECK (mode IN ('cards', 'typing', 'listening')),
  answer           TEXT,                -- typed text; NULL for cards
  suggested_rating INTEGER CHECK (suggested_rating BETWEEN 1 AND 4),
  rating           INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 4),
  reviewed_at      INTEGER NOT NULL
);
CREATE INDEX reviews_time ON reviews (reviewed_at);
CREATE INDEX reviews_word ON reviews (word_id, reviewed_at);

CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE ignored (                  -- since version 2: words that import skips
  lang     TEXT NOT NULL,               -- main language: en for en-US
  term_key TEXT NOT NULL,
  PRIMARY KEY (lang, term_key)
) WITHOUT ROWID;
```

Rules:

- Only Rust calculates `term_key`: Unicode NFC, lower case, trimmed ends, one space instead of several.
- A word without a translation (just added in the quick add window) is stored but does not go to training.
- Deleting a word also deletes its reviews, so the statistics of past days go down. The delete dialog warns about this.

### Backups

A backup is made with `VACUUM INTO`, so it is consistent even when the database is open. The daily backup is made at the first start of the day, or when the study day changes if the app was not closed. When restoring, the app checks `PRAGMA integrity_check` and the schema version. The current database is copied first and then replaced.

## 4. Training

### Schedule

```ts
const scheduler = await DefaultScheduler({
  version: 'FSRS-6',
  desiredRetention: 0.9,
  enableShortTerm: false,
})
```

- The model is set explicitly. By default `ts-fsrs` 6 uses FSRS-7, which has different card fields and intervals shorter than a day. Checked on version 6.0.1: with these settings FSRS-6 gives a new word 1, 2, 3 and 8 days for the four ratings, while FSRS-7 sets a review a few seconds after "Forgot".
- This is why the queue in memory repeats a forgotten word in the same training (T5), and only the first answer is saved to the database.
- FSRS gets noon of the study day instead of the answer time. Otherwise an answer in the evening and a review the next morning would count as one day, and clock changes would give fractional intervals.
- Dates inside `fsrs_card` must be turned into `Date` again after reading from JSON: the library does not accept strings.
- A word is due if `due_at` is before the end of the current study day.
- New words for today are words whose first review was on the current study day.

In one transaction, the `save_review` command adds a row to `reviews` and updates `fsrs_card` and `due_at`. The next word is shown only after it is saved.

### Answer check

The function `checkAnswer(expected, actual, lang)` returns `exact`, `typo` or `wrong` and a list of differences:

1. Both strings are changed to NFC and lower case, and extra spaces are removed.
2. The strings are equal: `exact`.
3. The strings differ only in Latin, Greek or Cyrillic diacritics: `typo`. In Hindi and Japanese such marks change the word, so there it is an ordinary mistake. Arabic and Hebrew vowel marks are optional.
4. The Damerau–Levenshtein distance is counted by graphemes (`Intl.Segmenter`). The limit depends on the word length: 0 for up to 3 graphemes, 1 for 4 to 7, 2 for 8 and more. Within the limit: `typo`, otherwise `wrong`.

The zero limit for short words is needed for Chinese characters: in a word of two characters, one wrong character means a different word. The answer is sent by a form, not by a key handler: Enter that confirms a character does not send the form. macOS autocorrect is off in input fields. `dir="auto"` sets the text direction.

## 5. AI

The provider and the model of each provider are in `settings`. Each provider has its own key in the system password storage. Settings has a link to the page where the user creates a key; the app can open only these four addresses.

| Provider | Requests | Key check | Models in the list |
|---|---|---|---|
| Anthropic | Official SDK | List of models | Those that support `effort` and answers by a schema |
| OpenAI | Chat Completions | List of models | Text models, chosen by name |
| Google Gemini | Chat Completions, compatible address | List of models | Text models, chosen by name |
| OpenRouter | Chat Completions | `GET /key`, because the list is public | Those that support `structured_outputs` |

The last three share one function, `ask_chat`. It sends a strict JSON schema and reads the answer into the same struct.

For Claude, Rust sends the request with `parse()`, which sets the answer schema and parses the answer into a struct:

```rust
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
struct WordDraft {
    translations: Vec<String>,   // from the most common meaning to the rarest
    transcription: String,       // IPA, pinyin, kana and so on
    grammar: String,             // part of speech, gender, irregular forms
    examples: Vec<Example>,      // 2–3 examples
    hint: String,                // association in the native language
}

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
struct Example { text: String, translation: String }
```

- The request has the word, context, languages and the filled fields. Words from other people's decks are sent as data, separately from the instructions.
- For Claude, the `effort` level is `low`, because the task is short. The other providers use their default settings.
- Several words are processed one by one, and each draft is saved at once. Stopping means that the next words are not sent.
- The Anthropic SDK repeats requests after temporary failures; for the other providers the user tries again. If the model refuses, or the answer is cut or does not match the schema, the user sees an error for this word and no draft is created.
- If a Claude model refuses, the server can switch to a fallback model (`fallbacks: "default"`, a beta feature that is sent only to the models that accept it). The same `parse()` reads the answer of the fallback model.
- The key, requests and answers are not written to logs.

### Cost

An estimate, not a measurement: 800 input and 800 output tokens for a word.

| Model | Input / output for 1M tokens | One word | 1000 words |
|---|---|---|---|
| Claude Opus 5.6 (`claude-opus-5-6`) | $4 / $20 | about $0.02 | about $19 |
| Claude Sonnet 5.6 (`claude-sonnet-5-6`) | $2 / $10 | about $0.01 | about $10 |
| Claude Haiku 5.5 (`claude-haiku-5-5`) | $0.10 / $0.50 | about $0.0005 | about $0.5 |

For single words the difference is small, but for big imported decks it matters. Claude Opus 5.6 is the default. The models still need to be compared on 30 words in the needed languages. Claude Opus 5.6 requires that Anthropic keeps request data for 30 days; this must be in the privacy policy before the app is published.

## 6. Import

An APKG file is a ZIP with an SQLite database. The database is chosen in this order:

| File in the archive | How to read | Field names |
|---|---|---|
| `collection.anki21b` | Unpack zstd | Tables `notetypes` and `fields` |
| `collection.anki21` | Directly | JSON in `col.models` |
| `collection.anki2` | Directly | JSON in `col.models` |

The order matters: in new packages, next to `anki21b` there can be a `collection.anki2` stub that says "update Anki".

1. The `inspect_apkg` command unpacks the database to a temporary folder and returns the note types, their fields and the deck name from a text file.
2. The user matches the fields, and `preview_apkg` returns the first words.
3. The `import_apkg` command reads `notes.flds` (separator `0x1F`), removes HTML, `[sound:…]` and cloze marks `{{c1::…}}`, and then adds the words in one transaction.
4. Temporary files are deleted.

Details:

- In the new schema, field names use their own comparison rule, `unicase`. It must be registered in `rusqlite` before the queries.
- The file is not trusted: only the database is taken from the archive, under a fixed name, and the unpacked size is limited to 1 GB.
- A `.txt` file is parsed with the `csv` library and put into an in-memory database with the same tables. So both formats share the field choice, preview and import. The size is limited to 100 MB.
- Anki code has the AGPL license. It can be studied, but it must not be copied into this project.

## 7. System

- **Windows.** `main`, `quick-add` and `card` (one word from a notification). The last two are created hidden at the start, so that they open fast (Q3).
- **Quick add.** The user types or pastes the word. The app does not read selected text from other apps by itself: on macOS this needs a permission to control the computer.
- **Services.** The menu item for selected text is described in `Info.plist` (`NSServices`), and `service.rs` gets the text. macOS shows such items even when the app is closed. So at the start the app shows its item and at the exit hides it, in the same setting that System Settings uses (`NSServicesStatus` of `pbs`). This setting is not documented; the public function `NSSetShowsServicesMenuItem` does nothing on macOS 26. After a crash the item stays visible, and a click on it starts the app.
- **Reminders.** A Rust thread compares the time with the settings every 30 seconds. The daily reminder comes once. If the computer was asleep at the set time, it comes after waking up on the same day.
- **Words during the day.** The display time is divided into equal intervals by the number of words, with one notification in each. The word is one to review today or a new one; unlike training, there is no daily limit of new words. The last interval and the words shown today are stored in `settings` under the key `shown_words`. So a restart does not cause repeats, and intervals missed during sleep do not add up.
- **Active window.** macOS does not show a banner of the active app if its delegate does not allow it. The notification library does not do this, so `system.rs` adds the needed method to the delegate at the start.
- **One instance.** A second launch opens the app that is already running.
- **Permissions.** Windows get only the Tauri permissions they need, and CSP blocks external scripts. Text from Anki and AI is shown as text, not as HTML.

## 8. Structure and tests

```text
src/                 interface: one file for each screen
  api.ts             core commands and types
  CardWindow.tsx     word window from a notification
  draft.ts           merges a word with an AI draft
  study/             training, FSRS, queue, answer check
src-tauri/src/
  db.rs              schema, queries, backups
  apkg.rs            import
  ai.rs              AI providers, models and keys
  service.rs         "Add to WordTrainer" in the menu of other apps (macOS)
  system.rs          tray, menu, shortcut, reminders
  day.rs             study day limits
  main.rs            Tauri commands
```

Automatic tests are needed where a mistake damages data or learning:

- answer check: typos, diacritics, Chinese characters, Arabic text;
- queue and schedule: repeating a forgotten word, the limit of new words, the day change at 04:00;
- import: three APKG formats, a text file, the stub, a damaged file;
- database: duplicates, ignored words, schema update, reviews, backup and restore;
- AI: parsing the answer and errors, and choosing suitable models, with a mock service.

The tray, shortcuts, voices and notifications are checked by hand on each OS.

## 9. Risks

Checked on macOS 26 during development:

| What | Result |
|---|---|
| Reading APKG | The old and new formats, made with the official Anki library 26.11, are read |
| Global shortcut | Opens the "Add word" window over ordinary windows |
| Voices | System voices for English, Japanese and Arabic are found |
| Rust SDK `anthropic` | Builds; parsing of answers and errors is checked with a mock service |
| Addresses of the four AI providers | All answer, and a wrong key is recognized (`real_services` test) |
| Reminders, backups, tray, one instance | Work in the built app |

Not checked yet:

| Risk | What to check | Plan B |
|---|---|---|
| Real AI requests | One word with each provider; 30 words in the needed languages with a manual check, model comparison | The user must check each draft (A3) |
| The owner's Anki deck | The `real_deck` command from the [README](../README.md) | Export in the format for old Anki versions |
| Sound quality and voices downloaded in macOS settings | The voice list in the deck settings | Direct use of `AVSpeechSynthesizer` |
| The "Add word" window over a full-screen app | The shortcut in full-screen mode | Adding from the tray |
| Click on a notification | It should open the word window or training. The banners themselves appear | Tray |
| Typing Chinese characters | Enter in Japanese and Chinese input methods | Check of `isComposing` |

## 10. Windows and release

On Windows, voices, the tray, input methods and the look in WebView2 need separate checks. For a release we need:

- signing and notarization for macOS, which needs the paid Apple Developer program;
- signing for Windows;
- automatic updates;
- a privacy policy.

This architecture has no sync. If it is needed, the tables will have to get global IDs and change times.
