import { ask } from '@tauri-apps/plugin-dialog'
import { useState, type FormEvent } from 'react'
import { api, type Deck, type Draft, type Word } from './api'
import { isEmpty, LABELS, merge, type DraftKey } from './draft'
import { say } from './languages'
import { Field, Modal, attempt, notify, rawInput } from './ui'

type Form = Draft & { deck_id: number; term: string; note: string; ai_context: string }

const asText = (value: Draft[DraftKey]) =>
  typeof value === 'string'
    ? value
    : value.map((v) => (typeof v === 'string' ? v : `${v.text} (${v.translation})`)).join('; ')

function toForm(word: Word): Form {
  const { deck_id, term, translations, transcription, grammar, examples, hint, note, ai_context } = word
  return { deck_id, term, translations, transcription, grammar, examples, hint, note, ai_context }
}

export function WordEditor(props: { word: Word | null; deckId: number; decks: Deck[]; onClose: () => void }) {
  const [word, setWord] = useState(props.word)
  const blank: Form = {
    deck_id: props.deckId,
    term: '',
    translations: [],
    transcription: '',
    grammar: '',
    examples: [],
    hint: '',
    note: '',
    ai_context: '',
  }
  const initial = props.word ? merge(toForm(props.word), props.word.ai_draft) : blank
  const [form, setForm] = useState(initial)
  const [clean, setClean] = useState(JSON.stringify(initial))
  const [busy, setBusy] = useState(false)
  const draft = word?.ai_draft ?? null
  const deck = props.decks.find((d) => d.id === form.deck_id)
  const set = <K extends keyof Form>(key: K, value: Form[K]) => setForm((f) => ({ ...f, [key]: value }))
  const learning = { lang: deck?.learning_lang, dir: 'auto' as const, ...rawInput }
  const native = { lang: deck?.native_lang, dir: 'auto' as const }

  function show(next: Word) {
    const merged = merge(toForm(next), next.ai_draft)
    setWord(next)
    setForm(merged)
    setClean(JSON.stringify(merged))
  }

  /** Saves the form. If it is a duplicate, opens the existing word. */
  async function save(clear_draft: boolean): Promise<number | undefined> {
    const examples = form.examples.filter((x) => x.text.trim())
    const saved = await attempt(() => api.saveWord({ ...form, examples, id: word?.id, clear_draft }))
    if (!saved) return
    if (saved.duplicate) {
      const existing = await attempt(() => api.getWord(saved.id))
      const open = await ask(`“${form.term}” is already in this deck. Open it? Your current changes are not saved.`, {
        title: 'This word already exists',
        okLabel: 'Open',
        cancelLabel: 'Stay',
      })
      if (open && existing) show(existing)
      return
    }
    return saved.id
  }

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (busy) return
    setBusy(true)
    const id = await save(true)
    setBusy(false)
    if (id !== undefined) props.onClose()
  }

  async function generate() {
    setBusy(true)
    const id = await save(false)
    if (id !== undefined) {
      const saved = await attempt(() => api.getWord(id))
      if (saved) show(saved)
      const next = await attempt(() => api.generateDraft(id))
      if (next) show(next)
    }
    setBusy(false)
  }

  async function reject() {
    if (!word) return
    await attempt(async () => {
      await api.rejectDraft(word.id)
      show(await api.getWord(word.id))
      notify('The draft was rejected.')
    })
  }

  async function close() {
    const dirty = JSON.stringify(form) !== clean
    if (busy) return
    if (
      dirty &&
      !(await ask('Your changes are not saved. Close without saving?', {
        title: 'Close the card',
        okLabel: 'Close',
        cancelLabel: 'Stay',
      }))
    )
      return
    props.onClose()
  }

  /** AI suggestion for a field that already has a different value. */
  function suggestion(key: DraftKey) {
    if (!draft || isEmpty(draft[key]) || asText(draft[key]) === asText(form[key])) return null
    return (
      <div className="suggestion">
        <span dir="auto">AI suggests: {asText(draft[key])}</span>
        <button
          type="button"
          aria-label={`Replace “${LABELS[key]}” with the AI version`}
          onClick={() => set(key, draft[key])}
        >
          Replace
        </button>
      </div>
    )
  }

  return (
    <Modal title={word ? 'Word' : 'New word'} onClose={close}>
      <form onSubmit={submit}>
        {draft && (
          <p className="banner">
            This is an AI draft: empty fields are already filled. Check them and save the word, or reject the draft.
          </p>
        )}
        <div className="row">
          <Field label="Word or phrase">
            <input
              autoFocus={!word}
              required
              {...learning}
              value={form.term}
              onChange={(e) => set('term', e.target.value)}
            />
          </Field>
          <button type="button" disabled={!form.term || !deck} onClick={() => deck && say(form.term, deck)}>
            Listen
          </button>
        </div>
        <div className="row">
          <Field label="Context for AI" hint="If the word has several meanings, for example: about a river">
            <input {...native} value={form.ai_context} onChange={(e) => set('ai_context', e.target.value)} />
          </Field>
          <button type="button" disabled={busy || !form.term.trim()} onClick={generate}>
            {busy ? 'Filling…' : 'Fill with AI'}
          </button>
        </div>
        <Field label="Translation" hint="Each translation on a new line">
          <textarea
            rows={3}
            {...native}
            value={form.translations.join('\n')}
            onChange={(e) => set('translations', e.target.value.split('\n'))}
          />
        </Field>
        {suggestion('translations')}
        <Field label="Transcription or reading">
          <input {...rawInput} value={form.transcription} onChange={(e) => set('transcription', e.target.value)} />
        </Field>
        {suggestion('transcription')}
        <Field label="Grammar">
          <input {...native} value={form.grammar} onChange={(e) => set('grammar', e.target.value)} />
        </Field>
        {suggestion('grammar')}
        <fieldset>
          <legend>Examples</legend>
          {form.examples.map((x, i) => {
            const change = (part: Partial<typeof x>) =>
              set('examples', form.examples.map((y, j) => (i === j ? { ...y, ...part } : y)))
            return (
              <div className="row" key={i}>
                <input
                  aria-label={`Example ${i + 1}`}
                  placeholder="Example"
                  {...learning}
                  value={x.text}
                  onChange={(e) => change({ text: e.target.value })}
                />
                <input
                  aria-label={`Translation of example ${i + 1}`}
                  placeholder="Translation"
                  {...native}
                  value={x.translation}
                  onChange={(e) => change({ translation: e.target.value })}
                />
                <button
                  type="button"
                  aria-label={`Delete example ${i + 1}`}
                  onClick={() => set('examples', form.examples.filter((_, j) => j !== i))}
                >
                  ×
                </button>
              </div>
            )
          })}
          <button type="button" onClick={() => set('examples', [...form.examples, { text: '', translation: '' }])}>
            Add example
          </button>
        </fieldset>
        {suggestion('examples')}
        <Field label="Memory hint">
          <textarea rows={2} {...native} value={form.hint} onChange={(e) => set('hint', e.target.value)} />
        </Field>
        {suggestion('hint')}
        <Field label="Note">
          <textarea rows={2} dir="auto" value={form.note} onChange={(e) => set('note', e.target.value)} />
        </Field>
        <Field label="Deck">
          <select value={form.deck_id} onChange={(e) => set('deck_id', Number(e.target.value))}>
            {props.decks.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name}
              </option>
            ))}
          </select>
        </Field>
        <footer>
          {draft && (
            <button type="button" className="start" disabled={busy} onClick={reject}>
              Reject draft
            </button>
          )}
          <button type="button" disabled={busy} onClick={close}>
            Cancel
          </button>
          <button className="primary" disabled={busy}>
            Save
          </button>
        </footer>
      </form>
    </Modal>
  )
}
