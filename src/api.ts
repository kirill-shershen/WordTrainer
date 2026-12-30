import { invoke } from '@tauri-apps/api/core'

export type Example = { text: string; translation: string }

export type Draft = {
  translations: string[]
  transcription: string
  grammar: string
  examples: Example[]
  hint: string
}

export type Deck = {
  id: number
  name: string
  learning_lang: string
  native_lang: string
  voice_id: string | null
  total: number
  due: number
  new: number
  drafts: number
}

export type NewDeck = Pick<Deck, 'name' | 'learning_lang' | 'native_lang' | 'voice_id'> & { id: number | null }

export type Word = Draft & {
  id: number
  deck_id: number
  term: string
  note: string
  ai_context: string
  ai_draft: Draft | null
  fsrs_card: object | null
  due_at: number | null
}

export type WordInput = Partial<Draft> & {
  id?: number
  deck_id: number
  term: string
  note?: string
  ai_context?: string
  clear_draft?: boolean
}

export type Mode = 'cards' | 'typing' | 'listening'
export type Rating = 1 | 2 | 3 | 4
export type Filter = 'all' | 'drafts' | 'untranslated'

export type Review = {
  word_id: number
  mode: Mode
  answer: string | null
  suggested_rating: Rating | null
  rating: Rating
  fsrs_card: object
  due_at: number
}

export type DayCount = { date: string; count: number }
export type Stats = {
  history: DayCount[]
  modes: { mode: Mode; total: number; correct: number }[]
  forecast: DayCount[]
}

export type Settings = {
  new_per_day: number
  reminder_enabled: boolean
  reminder_time: string
  words_enabled: boolean
  words_per_day: number
  words_from: string
  words_to: string
  shortcut: string
  ai_provider: Provider
  ai_models: Partial<Record<Provider, string>>
}
export type Provider = 'anthropic' | 'openai' | 'gemini' | 'openrouter'
export type Model = { id: string; name: string }
export type SettingsView = { settings: Settings; shortcut_error: string | null; backups_dir: string }

export type NoteType = { id: number; name: string; fields: string[]; notes: number }
export type Mapping = {
  notetype_id: number
  term: number
  translation: number
  transcription: number | null
  example: number | null
}
export type WordPreview = { term: string; translations: string[]; transcription: string; example: string; note: string }
export type ImportResult = { added: number; duplicates: number; ignored: number; no_term: number; no_translation: number }

export const api = {
  listDecks: () => invoke<Deck[]>('list_decks'),
  saveDeck: (deck: NewDeck) => invoke<number>('save_deck', { deck }),
  deleteDeck: (id: number) => invoke<void>('delete_deck', { id }),
  listWords: (deckId: number | null, query: string, filter: Filter, limit: number, offset = 0) =>
    invoke<{ total: number; items: Word[] }>('list_words', { deckId, query, filter, limit, offset }),
  getWord: (id: number) => invoke<Word>('get_word', { id }),
  saveWord: (word: WordInput) => invoke<{ id: number; duplicate: boolean }>('save_word', { word }),
  /** `ignore`: import will also skip these words in the future. */
  deleteWords: (ids: number[], ignore: boolean) => invoke<void>('delete_words', { ids, ignore }),
  generateDraft: (id: number) => invoke<Word>('generate_draft', { id }),
  rejectDraft: (id: number) => invoke<void>('reject_draft', { id }),
  studyQueue: (deckId: number | null) => invoke<Word[]>('study_queue', { deckId }),
  saveReview: (review: Review) => invoke<void>('save_review', { review }),
  stats: (deckId: number | null) => invoke<Stats>('stats', { deckId }),
  getSettings: () => invoke<SettingsView>('get_settings'),
  saveSettings: (settings: Settings) => invoke<void>('save_settings', { settings }),
  showSample: () => invoke<void>('show_sample'),
  hasApiKey: (provider: Provider) => invoke<boolean>('has_api_key', { provider }),
  setApiKey: (provider: Provider, key: string) => invoke<void>('set_api_key', { provider, key }),
  deleteApiKey: (provider: Provider) => invoke<void>('delete_api_key', { provider }),
  listModels: (provider: Provider) => invoke<Model[]>('list_models', { provider }),
  inspectApkg: (path: string) => invoke<{ types: NoteType[]; deck: string | null }>('inspect_apkg', { path }),
  previewApkg: (path: string, mappings: Mapping[]) => invoke<WordPreview[]>('preview_apkg', { path, mappings }),
  importApkg: (path: string, deckId: number, mappings: Mapping[]) =>
    invoke<ImportResult>('import_apkg', { path, deckId, mappings }),
  exportBackup: (path: string) => invoke<void>('export_backup', { path }),
  restoreBackup: (path: string) => invoke<void>('restore_backup', { path }),
  openWord: (id: number) => invoke<void>('open_word', { id }),
  hideCard: () => invoke<void>('hide_card'),
  hideQuickAdd: () => invoke<void>('hide_quick_add'),
}
