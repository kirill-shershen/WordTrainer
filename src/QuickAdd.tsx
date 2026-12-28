import { emit, listen } from '@tauri-apps/api/event'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { api, type Deck } from './api'
import { Field, rawInput } from './ui'

type Status = { id: number; term: string; text: string; busy: boolean }
const LAST_DECK = 'last-deck'

export function QuickAdd() {
  const [decks, setDecks] = useState<Deck[]>([])
  const [deckId, setDeckId] = useState(Number(localStorage.getItem(LAST_DECK)))
  const [term, setTerm] = useState('')
  const [context, setContext] = useState('')
  const [status, setStatus] = useState<Status | null>(null)
  const [error, setError] = useState('')
  const input = useRef<HTMLInputElement>(null)
  const deck = decks.find((d) => d.id === deckId) ?? decks[0]

  useEffect(() => {
    const load = () => {
      api.listDecks().then(setDecks, (e) => setError(String(e)))
      input.current?.focus()
    }
    load()
    const stop = listen('opened', load)
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.isComposing) void api.hideQuickAdd()
    }
    window.addEventListener('keydown', onKey)
    return () => {
      void stop.then((f) => f())
      window.removeEventListener('keydown', onKey)
    }
  }, [])

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (!deck) return
    setError('')
    try {
      const word = { deck_id: deck.id, term, ai_context: context }
      const { id, duplicate } = await api.saveWord(word)
      localStorage.setItem(LAST_DECK, String(deck.id))
      setTerm('')
      setContext('')
      input.current?.focus()
      if (duplicate) return setStatus({ id, term, text: 'is already in the deck.', busy: false })
      setStatus({ id, term, text: 'saved, AI is filling the card…', busy: true })
      void emit('changed')
      // While AI is working, the user can add the next word: its status is more important.
      const finish = (text: string) => {
        setStatus((s) => (s?.id === id ? { id, term, text, busy: false } : s))
        void emit('changed')
      }
      api.generateDraft(id).then(
        () => finish('filled, check the draft.'),
        (e) => finish(`saved without a translation. ${e}`),
      )
    } catch (e) {
      setError(String(e))
    }
  }

  return (
    <main className="quick">
      <form onSubmit={submit}>
        <Field label="Word or phrase">
          <input
            ref={input}
            autoFocus
            required
            dir="auto"
            lang={deck?.learning_lang}
            {...rawInput}
            value={term}
            onChange={(e) => setTerm(e.target.value)}
          />
        </Field>
        <Field label="Context (optional)">
          <input dir="auto" value={context} onChange={(e) => setContext(e.target.value)} />
        </Field>
        <Field label="Deck">
          <select value={deck?.id ?? ''} onChange={(e) => setDeckId(Number(e.target.value))}>
            {decks.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name}
              </option>
            ))}
          </select>
        </Field>
        <footer>
          <small className="start muted">Enter: add, Esc: close</small>
          <button className="primary" disabled={!deck}>
            Add
          </button>
        </footer>
      </form>
      <div role="status" aria-live="polite">
        {error && <p className="banner error">{error}</p>}
        {!deck && !error && <p>First create a deck in the main window.</p>}
        {status && (
          <p className="result">
            <span>
              <b dir="auto">{status.term}</b> {status.text}
            </span>
            {!status.busy && <button onClick={() => api.openWord(status.id)}>Open</button>}
          </p>
        )}
      </div>
    </main>
  )
}
