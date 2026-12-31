# WordTrainer

A desktop app for learning foreign words. You import words from Anki or add them one by one, AI fills the cards, and the FSRS spaced repetition algorithm decides what to review and when. Your data stays on your computer.

The app works on macOS 12 and newer. A Windows version is planned. The interface is in English, and you can learn any language.

## Features

- **Dictionary.** Decks of words with translations, transcription, grammar, examples, hints and notes.
- **Import from Anki.** `.apkg` and `.txt` files. You choose the fields and see a preview. Duplicates and words that you deleted from their cards are skipped.
- **Training.** Cards, typing with highlighted typos, and listening with a system voice.
- **Words during the day.** Notifications show a word without its translation. You see new words and words to review today, but not the ones scheduled for another day. Click one to open the card, check yourself and rate how well you know the word. You can set how many notifications come and at what time.
- **AI.** Fills translations, examples and hints. Nothing goes to the dictionary until you confirm it.
- **Quick add.** Control+Option+W opens a small window from any app. You can change the shortcut.
- **Add from any app (macOS).** Select a word, right-click it and choose Services → Add to WordTrainer. The word goes to the "Saved words" deck, and AI prepares a translation for you to check. The menu item is there only while WordTrainer is running.
- **Statistics and backups.** Reviews and accuracy for 30 days, a forecast for 14 days, and daily backups.

## Installation

There are no ready builds yet, so you need to build the app from source. You need Node.js 22, [Rust](https://rustup.rs) 1.95 or newer, and the Xcode command line tools (`xcode-select --install`).

```bash
git clone https://github.com/kirill-shershen/WordTrainer.git
cd WordTrainer
npm install
npm run tauri build
```

The app is saved to `src-tauri/target/release/bundle/macos/WordTrainer.app`. Move it to Applications. The build is not signed, so macOS will block it on other computers.

### Setup

- **Notifications.** Allow them when macOS asks you the first time. By default they disappear after a few seconds. To keep them on the screen, open System Settings → Notifications → WordTrainer and choose the persistent style. Notifications come only while the app is running.
- **AI.** You need your own API key from Anthropic, OpenAI, Google Gemini or OpenRouter. In Settings, choose the provider, open the link to create a key, enter the key and choose a model. Keys are stored in the macOS Keychain. You pay the provider for the requests, see the [cost estimate](docs/architecture.md#cost) for Claude. Gemini and OpenRouter also have free models with limits. Everything else works without a key.

## Import from a text file

You can use a text export from Anki in UTF-8. This example uses tabs between columns:

```text
#separator:tab
#html:true
#deck:From a book
#notetype:Basic
house	Haus, Gebäude<br>a note about the word
```

The first line of the translation is split into variants by commas and semicolons. The other lines go to the note.

## Data

The dictionary and your progress are in `~/Library/Application Support/app.wordtrainer.desktop/`. Daily backups are in the `backups` folder there. Only AI requests go to the internet: the word, its context, the languages and the filled fields.

## Development

The interface uses React and TypeScript, the core is written in Rust, and the app runs on Tauri 2.

```bash
npm run tauri dev                          # run for development
npm test                                   # answer check, schedule, queue, AI drafts, links
npm run build                              # needed before the first cargo test
cd src-tauri
cargo test                                 # database, import, backups, AI requests
cargo test keychain -- --ignored           # uses the real Keychain
cargo test real_services -- --ignored      # sends a wrong key to the real AI services
APKG=/path/deck.apkg cargo test real_deck -- --ignored --nocapture   # your own deck
```

If `cargo` is not found, run `. "$HOME/.cargo/env"`.

- [Requirements](docs/requirements.md)
- [Architecture](docs/architecture.md)
