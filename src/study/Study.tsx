import { ask } from '@tauri-apps/plugin-dialog'
import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { api, type Deck, type Mode, type Rating, type Word } from '../api'
import { loadVoices, say, voicesFor, type Voice } from '../languages'
import { attempt, plural, rawInput, words } from '../ui'
import { merge } from '../draft'
import { AiFill } from './AiFill'
import { checkAnswer, type Check, type Mark } from './answer'
import { advance, type QueueItem } from './queue'
import { choices, type Choice } from './schedule'

export const MODES: Record<Mode, string> = { cards: 'Cards', typing: 'Typing', listening: 'Listening' }
const ABOUT: Record<Mode, string> = {
  cards: 'Recall the translation and rate yourself',
  typing: 'Type the word for a translation',
  listening: 'Type the word you hear',
}
const RATINGS: Record<Rating, string> = { 1: 'Forgot', 2: 'Hard', 3: 'Good', 4: 'Easy' }
const RESULTS: Record<Check['result'], { text: string; rating: Rating }> = {
  exact: { text: '✓ Correct', rating: 3 },
  typo: { text: '≈ Almost correct, there is a typo', rating: 2 },
  wrong: { text: '✗ Wrong', rating: 1 },
}

export function Study(props: { decks: Deck[]; version: number; changed: () => void; onAddWords: () => void }) {
  const { decks, version } = props
  const [deckId, setDeckId] = useState<number | null>(null)
  const [mode, setMode] = useState<Mode>('cards')
  const [ready, setReady] = useState<Word[]>([])
  const [voices, setVoices] = useState<Voice[] | null>(null)
  const [session, setSession] = useState<Word[] | null>(null)

  useEffect(() => {
    if (!session) void attempt(async () => setReady(await api.studyQueue(deckId)))
  }, [deckId, version, session])
  useEffect(() => {
    void attempt(async () => setVoices(await loadVoices()))
  }, [version])

  const chosen = decks.filter((d) => deckId === null || d.id === deckId)
  const silent = voices ? chosen.filter((d) => voicesFor(voices, d.learning_lang).length === 0) : []
  const available =
    mode === 'listening' ? ready.filter((w) => !silent.some((d) => d.id === w.deck_id)) : ready

  if (session) {
    return (
      <Session
        words={session}
        decks={decks}
        mode={mode}
        onFinish={() => {
          setSession(null)
          props.changed()
        }}
      />
    )
  }

  const due = available.filter((w) => w.fsrs_card).length
  return (
    <section className="page">
      <h1>Training</h1>
      {decks.length === 0 ? (
        <div className="empty">
          <p>There are no words yet. Create a deck and add words, or import an Anki deck.</p>
          <button className="primary" onClick={props.onAddWords}>
            Go to the dictionary
          </button>
        </div>
      ) : (
        <form
          className="narrow"
          onSubmit={(e) => {
            e.preventDefault()
            if (available.length) setSession(available)
          }}
        >
          <label className="field">
            <span>Deck</span>
            <select
              value={deckId ?? ''}
              onChange={(e) => setDeckId(e.target.value ? Number(e.target.value) : null)}
            >
              <option value="">All decks</option>
              {decks.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.name}
                </option>
              ))}
            </select>
          </label>
          <fieldset className="modes">
            <legend>Mode</legend>
            {(Object.keys(MODES) as Mode[]).map((m) => (
              <label key={m}>
                <input type="radio" name="mode" checked={mode === m} onChange={() => setMode(m)} />
                <span>
                  <b>{MODES[m]}</b>
                  <small>{ABOUT[m]}</small>
                </span>
              </label>
            ))}
          </fieldset>
          {mode === 'listening' && silent.length > 0 && (
            <p className="banner">
              There is no system voice for: {silent.map((d) => d.name).join(', ')}. On macOS you can download a voice in
              System Settings: Accessibility → Spoken Content → System voice. On Windows: Settings → Time &amp; language →
              Speech.
            </p>
          )}
          <p>
            {available.length === 0
              ? 'All done for today: there are no words for this training.'
              : `To review: ${due}, new: ${available.length - due}.`}
          </p>
          <button className="primary" disabled={available.length === 0}>
            Start
          </button>
        </form>
      )}
    </section>
  )
}

function Marks(props: { marks: Mark[]; lang?: string }) {
  return (
    <span dir="auto" lang={props.lang}>
      {props.marks.map((m, i) => (m.ok ? m.text : <mark key={i}>{m.text}</mark>))}
    </span>
  )
}

/** `single`: one word from a notification. The translation is open at once, and training ends after the rating. */
export function Session(props: {
  words: Word[]
  decks: Deck[]
  mode: Mode
  single?: boolean
  onFinish: () => void
}) {
  const { mode, decks } = props
  const [queue, setQueue] = useState<QueueItem[]>(() => props.words.map((word) => ({ word, repeat: false })))
  const [answer, setAnswer] = useState('')
  const [check, setCheck] = useState<Check | null>(null)
  const [open, setOpen] = useState(false)
  const [intervals, setIntervals] = useState<Record<Rating, Choice> | null>(null)
  const [score, setScore] = useState({ total: 0, correct: 0 })
  const [saving, setSaving] = useState(false)
  /** Words that AI filled during this training. */
  const [updated, setUpdated] = useState<Record<number, Word>>({})
  const main = useRef<HTMLButtonElement>(null)
  const input = useRef<HTMLInputElement>(null)

  const item = queue[0]
  const word = item && (updated[item.word.id] ?? item.word)
  const deck = decks.find((d) => d.id === word?.deck_id)
  const suggested: Rating = check ? RESULTS[check.result].rating : 3

  // New word: reset the answer, play the sound, count the intervals.
  useEffect(() => {
    setAnswer('')
    setCheck(null)
    setOpen(!!props.single)
    setIntervals(null)
    if (!word) return
    let current = true
    void attempt(async () => {
      const next = await choices(word.fsrs_card)
      if (current) setIntervals(next)
    })
    if (mode === 'listening' && deck) void say(word.term, deck)
    input.current?.focus()
    return () => {
      current = false
    }
    // The queue item changes with each answer; everything else stays the same during training.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [item])

  // Focus is on the main button: the next Enter continues training.
  useEffect(() => {
    if (mode === 'cards' || open) main.current?.focus()
  }, [mode, open, item])

  function reveal(e?: FormEvent) {
    e?.preventDefault()
    if (!word || !deck || open) return
    if (mode !== 'cards') setCheck(checkAnswer(word.term, answer, deck.learning_lang))
    setOpen(true)
  }

  async function rate(rating: Rating) {
    if (!item || !open || saving) return
    if (!item.repeat) {
      const choice = intervals?.[rating]
      if (!choice) return
      setSaving(true)
      const saved = await attempt(async () => {
        await api.saveReview({
          word_id: word.id,
          mode,
          answer: mode === 'cards' ? null : answer,
          suggested_rating: check ? suggested : null,
          rating,
          fsrs_card: choice.card,
          due_at: choice.dueAt,
        })
        return true
      })
      setSaving(false)
      if (!saved) return // The word stays on the screen: the user can send the answer again.
      if (props.single) return props.onFinish()
      setScore((s) => ({ total: s.total + 1, correct: s.correct + (rating > 1 ? 1 : 0) }))
    }
    setQueue(advance(queue, rating === 1))
  }

  async function remove() {
    if (saving) return
    setSaving(true) // No rating is possible while the question is open.
    const removed = await attempt(async () => {
      const ok = await ask(`Delete “${word.term}” and its review history? Your statistics will go down. Import will skip this word from now on. To get it back, add it by hand.`, {
        title: 'Delete word',
        kind: 'warning',
        okLabel: 'Delete',
        cancelLabel: 'Cancel',
      })
      if (ok) await api.deleteWords([word.id], true)
      return ok
    })
    setSaving(false)
    if (!removed) return
    if (props.single) return props.onFinish()
    setQueue(queue.slice(1))
  }

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A word card can be open on top of training.
      if (document.querySelector('dialog[open]')) return
      if (!open || e.repeat || e.metaKey || e.ctrlKey || e.altKey) return
      const rating = Number(e.key)
      if (rating >= 1 && rating <= 4 && (!item?.repeat || rating === 1 || rating === 3)) void rate(rating as Rating)
      if (e.code === 'KeyS' && word && deck) void say(word.term, deck)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  if (!word || !deck) {
    const { total, correct } = score
    return (
      <section className="page study">
        <h1>Training finished</h1>
        <p>
          {words(total)}, {total ? Math.round((correct / total) * 100) : 0}% correct.
        </p>
        <button className="primary" autoFocus onClick={props.onFinish}>
          Done
        </button>
      </section>
    )
  }

  /** Holding Enter must not skip through words. */
  const noRepeat = (e: ReactKeyboardEvent) => e.repeat && e.preventDefault()
  const interval = (r: Rating) => intervals && plural(intervals[r].days, 'day')
  const ratings: Rating[] = item.repeat ? [1, 3] : [1, 2, 3, 4]
  const primary: Rating = item.repeat && suggested === 2 ? 3 : suggested

  return (
    <section className="page study">
      {!props.single && (
        <div className="toolbar">
          <span className="muted">
            Left: {queue.length}
            {item.repeat && ' · forgotten word again'}
          </span>
          <span className="grow" />
          <button onClick={props.onFinish}>Finish</button>
        </div>
      )}

      <div className="card">
        {mode === 'cards' && (
          <p className="term" dir="auto" lang={deck.learning_lang}>
            {word.term}
          </p>
        )}
        {mode === 'typing' && (
          <p className="term" dir="auto" lang={deck.native_lang}>
            {word.translations.join(', ')}
          </p>
        )}
        {mode === 'listening' && !open && (
          <button className="listen" onClick={() => say(word.term, deck)}>
            Listen again
          </button>
        )}

        {mode !== 'cards' && !open && (
          <form className="answer" onSubmit={reveal}>
            <input
              ref={input}
              autoFocus
              aria-label="Your answer"
              placeholder="Type the word"
              dir="auto"
              lang={deck.learning_lang}
              {...rawInput}
              value={answer}
              onChange={(e) => setAnswer(e.target.value)}
            />
            <button className="primary">Check</button>
          </form>
        )}
        {mode === 'cards' && !open && (
          <button ref={main} className="primary" onKeyDown={noRepeat} onClick={() => reveal()}>
            Show translation
          </button>
        )}

        {open && (
          <div aria-live="polite">
            {check && (
              <div className={`verdict ${check.result}`}>
                <b>{RESULTS[check.result].text}</b>
                {check.result !== 'exact' && (
                  <p>
                    Your answer: {answer.trim() ? <Marks marks={check.actual} lang={deck.learning_lang} /> : '—'}
                  </p>
                )}
                <p className="term">
                  <Marks marks={check.expected} lang={deck.learning_lang} />
                </p>
              </div>
            )}
            <Details word={merge(word, word.ai_draft)} deck={deck} translation={mode !== 'typing'} />
            <div className="actions">
              <button onClick={() => say(word.term, deck)}>Listen (S)</button>
              <AiFill key={word.id} word={word} onChange={(w) => setUpdated((all) => ({ ...all, [w.id]: w }))} />
              <button disabled={saving} onClick={remove}>
                Delete
              </button>
            </div>
          </div>
        )}
      </div>

      {open && (
        <div className="ratings" role="group" aria-label="Rating">
          {ratings.map((r) => (
            <button
              key={r}
              ref={r === primary ? main : undefined}
              className={r === primary ? 'primary' : ''}
              disabled={saving || !intervals}
              onKeyDown={noRepeat}
              onClick={() => rate(r)}
            >
              <b>
                {item.repeat && r === 3 ? 'Remember' : RATINGS[r]} <kbd>{r}</kbd>
              </b>
              <small>{item.repeat ? (r === 1 ? 'once more' : 'continue') : interval(r)}</small>
            </button>
          ))}
        </div>
      )}
    </section>
  )
}

function Details({ word, deck, translation }: { word: Word; deck: Deck; translation: boolean }) {
  return (
    <dl className="details">
      {translation && (
        <>
          <dt>Translation</dt>
          <dd dir="auto" lang={deck.native_lang}>
            {word.translations.join(', ')}
          </dd>
        </>
      )}
      {word.transcription && (
        <>
          <dt>Transcription</dt>
          <dd>{word.transcription}</dd>
        </>
      )}
      {word.grammar && (
        <>
          <dt>Grammar</dt>
          <dd dir="auto">{word.grammar}</dd>
        </>
      )}
      {word.examples.length > 0 && (
        <>
          <dt>Examples</dt>
          {word.examples.map((x, i) => (
            <dd key={i}>
              <div dir="auto" lang={deck.learning_lang}>
                {x.text}
              </div>
              {x.translation && (
                <div className="muted" dir="auto">
                  {x.translation}
                </div>
              )}
            </dd>
          ))}
        </>
      )}
      {word.hint && (
        <>
          <dt>Hint</dt>
          <dd dir="auto">{word.hint}</dd>
        </>
      )}
      {word.note && (
        <>
          <dt>Note</dt>
          <dd dir="auto">{word.note}</dd>
        </>
      )}
    </dl>
  )
}
