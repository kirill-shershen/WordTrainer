# WordTrainer: requirements

Date: 27 December 2026. Based on an interview with the product owner. Technical description: [architecture.md](architecture.md).

Status: v1 for macOS is ready. Things that are not tested yet are listed in [section 9 of the architecture](architecture.md#9-risks).

## 1. About the product

WordTrainer is a desktop app for learning foreign words. Words are imported from Anki or added one by one. AI adds translations, examples and hints, and a spaced repetition algorithm decides what to review and when.

The app is first made for personal use and later will be published for everyone. This is why v1 has no accounts, server or payments.

### Decisions from the interview

| Question | Decision |
|---|---|
| Platforms | v1 for macOS, then Windows. Phones, web and Linux are not planned |
| Technology | Tauri + TypeScript |
| Languages | Any, including Chinese characters and right-to-left writing |
| Word sources | Anki import (APKG and TXT, text only) and adding words with AI |
| AI features | Translation, examples, transcription and grammar, memory hints |
| AI access | The user's own API key |
| AI control | Data goes to the dictionary only after the user checks it |
| Training | Cards, typing, listening |
| Reviews | FSRS |
| Typing check | Typos are highlighted, and the rating can be changed |
| Sound | System voice |
| Storage | Local only |
| Extra | Statistics, reminders, quick add, tray menu |

## 2. Terms

- **Deck**: a group of words with one language pair (the language you learn and your native language).
- **Word**: an entry in a deck, a word or a phrase with translations and other fields.
- **Draft**: data from AI that the user has not accepted yet.
- **Review**: one rated answer that changes the schedule of a word.
- **Study day**: from 04:00 to 04:00 local time, so that training after midnight belongs to the previous day.

## 3. Requirements for v1

### 3.1. Dictionary

- **D1.** The user can create, rename and delete a deck. When creating a deck, the user chooses the language to learn and the native language.
- **D2.** Word fields: the word itself, one or more translations, transcription or reading, grammar, examples with translations, a hint and a note. The word and at least one translation are required.
- **D3.** The user can search, edit and delete words. Deleting a deck or words needs a confirmation that shows how many words will be deleted. One word can also be deleted from its card in training or in the notification window, also with a confirmation. In this case the word is also ignored: import skips it in all decks with the same language to learn. Adding the word by hand removes it from the ignore list. Deleting words in the dictionary list does not ignore them.
- **D4.** A deck cannot have two equal words. If the user tries to add a duplicate, the existing word opens.
- **D5.** Any field can be filled by hand: the app works without the internet and without an API key.

### 3.2. Import from Anki

- **I1.** The app accepts `.apkg` files in the old and new Anki formats, and `.txt` files in the Anki format (UTF-8).
- **I2.** The user chooses a deck and sets which Anki fields are the word, translation, transcription and example. This is set separately for each note type in the file.
- **I3.** Before the import, the user sees the first notes as they will look in the dictionary.
- **I4.** Only text is imported. HTML tags and media links are removed, and Anki progress is not imported.
- **I5.** Notes without a word or a translation are skipped, and so are duplicates and ignored words (D3). The result shows how many words were added and how many were skipped for each reason.
- **I6.** If there is an error, nothing is imported: the dictionary never gets half of a deck.
- **I7.** In a text file, the headers `#separator`, `#html`, `#deck`, `#notetype` and `#columns` are used. Other headers, including `#tags`, are skipped. The first line of the translation is split by commas and semicolons outside brackets, and the next lines go to the note. If the deck from `#deck` exists, it is selected automatically; if not, the app offers to create it.

### 3.3. AI

- **A1.** For a word and a language pair, AI fills translations, transcription, grammar, 2–3 examples with translations, and a hint.
- **A2.** The user can add context, for example "bank, about a river", to get the right meaning.
- **A3.** The result is saved as a draft. The user edits it and then accepts or rejects it. Fields that were filled before are not replaced unless the user chooses it. In training and in the word window, the "Fill with AI" button fills empty fields, and the data is saved after a confirmation.
- **A4.** For imported words, AI can fill several selected words at once. The app shows the number of words before the start, the process can be stopped, and ready drafts are kept.
- **A5.** The user chooses the AI provider in Settings: Anthropic, OpenAI, Google Gemini or OpenRouter. Each provider has its own API key and model. Settings has a link to the page where the user creates a key. The key is checked and kept in the system password storage, and the app does not show it after saving. The list of models comes from the provider. The app remembers the model of each provider.
- **A6.** If there is an error (no network, wrong key, limit reached), the app explains the reason and keeps the word.

### 3.4. Training

- **T1.** The user chooses one deck or all decks and one of the modes:

| Mode | Shown | Answer | First rating |
|---|---|---|---|
| Cards | Word | Recall the translation and open it | The user chooses |
| Typing | Translation | Type the word | From the check result |
| Listening | Sound | Type the word you hear | From the check result |

- **T2.** There are four ratings: "Forgot", "Hard", "Good" and "Easy". Each one shows the next interval.
- **T3.** The typing check ignores case and extra spaces:
  - exact answer: "Good";
  - a typo or a mistake in diacritics: "Hard", with the differences highlighted;
  - any other answer: "Forgot".
- **T4.** The user can change the suggested rating before the next word.
- **T5.** A word rated "Forgot" goes back to the end of the training until the user answers it. Repeated answers in the same training do not change the schedule.
- **T6.** Words to review come first, then new words. The default limit is 10 new words a day, and it can be changed in Settings. One training has no more than 200 words.
- **T7.** Each answer is saved at once. If training is interrupted, the results are not lost.
- **T8.** After the answer, all word fields and the sound button are available.
- **T9.** If there is no system voice for a language, listening is not available for the deck, and the app explains how to install a voice. The user can choose a voice for a language.
- **T10.** The whole training can be done with the keyboard.

### 3.5. System access

- **S1.** The tray icon (in the menu bar on macOS) shows a menu:
  - the number of words to review;
  - "Start training";
  - "Add word";
  - "Open WordTrainer";
  - "Settings";
  - "Quit".
- **S2.** When the main window is closed, the app stays in the tray. "Quit" in the tray or in the app menu closes it completely.
- **S3.** A global shortcut opens a small "Add word" window from any app. The shortcut can be changed. If it is already used, the app says so.
- **S4.** The "Add word" window has the word, the context and the deck (the last used one by default). Enter saves the word and starts AI, and the window stays open for the next word. Esc closes it. The draft can be opened at once or later.
- **S5.** Once a day, at the set time, a notification comes if there are words to review. Reminders can be turned off.
- **S6.** Start at login is turned on in Settings. Settings also say that reminders come only when the app is running.
- **S7.** During the day, notifications with a word and its transcription come. They do not show the translation, so that the user can recall it. The user can turn them on or off and set the number a day (10 by default, from 1 to 100) and the time (from 10:00 to 21:00 by default). Notifications are spread evenly over this time. Words to review today come first, then new words in random order. The daily limit of new words is only for training and does not affect notifications. A word scheduled for another day is not shown. If there are no new words and nothing to review today, notifications do not come. A word does not repeat during the day while there are others. Showing a word does not change its schedule. A click opens a small window with the card, like in training: the translation is visible at once, and there are ratings 1–4. A rating counts as a review.
- **S8.** On macOS, the menu of selected text in other apps has the item "Add to WordTrainer" (in the Services submenu if there are many services). It is visible only while the app is running.
  - The word goes to a special deck, "Saved words". The app creates it with the languages of the biggest deck. The user can rename it or change its languages.
  - AI fills the word as a draft, and a notification tells about the result. A click on it opens the word, so that the user can check the draft.
  - If a deck with the same language already has the word, it is not added again. A selection longer than 80 characters is not added.

### 3.6. Statistics

- **P1.** The number of reviews for each of the last 30 days.
- **P2.** The share of correct answers (everything except "Forgot") for 30 days, in total and for each mode.
- **P3.** Forecast: how many words to review on each of the next 14 days.
- **P4.** Filter by deck.

### 3.7. Data

- **B1.** All data is kept on the computer. Only AI requests go to the internet: the word, context, languages and the filled fields of the word.
- **B2.** The app makes a backup every day and keeps the last seven.
- **B3.** A backup can be saved to a chosen place and restored from a file. The current data is saved before restoring.
- **B4.** API keys are not included in backups.

### 3.8. Quality

- **Q1.** Everything except AI works without the internet.
- **Q2.** With 20,000 words, search and moving to the next word take no more than 100 ms.
- **Q3.** The "Add word" window appears no later than 300 ms after the shortcut is pressed.
- **Q4.** Right-to-left writing and system input methods for Chinese and Japanese are supported: Enter that confirms a character does not send the answer.
- **Q5.** The interface works with the keyboard and VoiceOver. Correct and wrong answers differ not only by color. Light and dark themes are supported.
- **Q6.** The interface language in v1 is English.

## 4. Not in v1

- Sync, accounts and a server.
- Mobile and web versions, Linux.
- Import of CSV, Excel, media and Anki progress, and export to Anki.
- Ready word decks and multiple-choice answers.
- Cloud voices and pronunciation check.
- Answer check with AI.

## 5. Stages

| Stage | Result | Ready when |
|---|---|---|
| 0. Risk check | Prototype: tray, shortcut, voice, reading APKG | The questions from [section 9 of the architecture](architecture.md#9-risks) are checked |
| 1. Base | Dictionary, cards, FSRS, backups | The user can train every day with words added by hand |
| 2. Import | Anki APKG | The owner's deck is imported with the correct result |
| 3. AI | Filling, drafts, key | A new word is added without typing the translation |
| 4. Training | Typing and listening | Latin letters, Chinese characters and right-to-left writing are checked |
| 5. System | Tray, quick add, reminders, statistics | All requirements from section 3 are done: this is v1 |
| 6. Windows | Build and test on Windows | The same scenarios work on Windows |
| 7. Release | Signing, updates, website, privacy policy | A new user can install the app without help |

## 6. How to know that v1 is successful

- The owner trains in the app at least 5 days a week for a month.
- Adding a word takes no more than 10 seconds, from the shortcut to saving.
- No words and no reviews are lost.

## 7. Open questions

Until there is a decision, the option in the second column is used.

| Question | Used now | When to decide |
|---|---|---|
| Which AI provider? | The user chooses; Anthropic by default | Decided |
| Which model? The strongest or a cheap one | The user chooses; Claude Opus 5.6 by default for Anthropic, no default for the others. See the cost comparison in [section 5 of the architecture](architecture.md#5-ai) | After comparing models on real words |
| One schedule for a word, or a separate one for each mode? It is easier to recognize a word than to write it | One schedule. The mode of each answer is saved, so the schedule can be split later | After a month of use |
| How to publish: free or paid, and where? | Not decided, it does not affect v1 | Before stage 7 |
| Is an own API key convenient for ordinary users? | Yes for v1. The alternative needs a server and payments | Before stage 7 |
| Are other interface languages needed? | English only | Before stage 7 |
