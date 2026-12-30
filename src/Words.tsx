import { ask } from '@tauri-apps/plugin-dialog'
import { useEffect, useState } from 'react'
import type { Batch } from './App'
import { api, type Deck, type Filter, type Word } from './api'
import { DeckForm } from './DeckForm'
import { languageName } from './languages'
import { attempt, words as countWords } from './ui'
import { WordEditor } from './WordEditor'

const PAGE = 100

export function Words(props: { decks: Deck[]; version: number; changed: () => void; batch: Batch }) {
  const { decks, version, changed, batch } = props
  const [deckId, setDeckId] = useState<number | null>(null)
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<Filter>('all')
  const [limit, setLimit] = useState(PAGE)
  const [list, setList] = useState<{ total: number; items: Word[] }>({ total: 0, items: [] })
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const [editing, setEditing] = useState<Word | 'new' | null>(null)
  const [deckForm, setDeckForm] = useState<Deck | 'new' | null>(null)
  const deck = decks.find((d) => d.id === deckId) ?? null

  useEffect(() => {
    setSelected(new Set())
    setLimit(PAGE)
  }, [deckId, query, filter])

  useEffect(() => {
    let current = true
    void attempt(async () => {
      const next = await api.listWords(deckId, query, filter, limit)
      if (current) setList(next)
    })
    return () => {
      current = false
    }
  }, [deckId, query, filter, limit, version])

  async function removeWords() {
    const ids = [...selected]
    const ok = await ask(`Delete ${countWords(ids.length)} and all their review history? Your statistics will go down.`, {
      title: 'Delete words',
      kind: 'warning',
      okLabel: 'Delete',
      cancelLabel: 'Cancel',
    })
    if (!ok) return
    await attempt(() => api.deleteWords(ids, false))
    setSelected(new Set())
    changed()
  }

  async function removeDeck(d: Deck) {
    const ok = await ask(`Delete the deck “${d.name}”, ${countWords(d.total)} and all their review history?`, {
      title: 'Delete deck',
      kind: 'warning',
      okLabel: 'Delete',
      cancelLabel: 'Cancel',
    })
    if (!ok) return
    await attempt(() => api.deleteDeck(d.id))
    setDeckId(null)
    changed()
  }

  async function fillSelected() {
    const ids = [...selected]
    const ok = await ask(`Send ${countWords(ids.length)} to AI? You pay for the requests from your API account.`, {
      title: 'Fill with AI',
      okLabel: 'Start',
      cancelLabel: 'Cancel',
    })
    if (!ok) return
    setSelected(new Set())
    batch.start(ids)
  }

  const toggle = (id: number) =>
    setSelected((s) => {
      const next = new Set(s)
      if (!next.delete(id)) next.add(id)
      return next
    })
  const allShown = list.items.length > 0 && list.items.every((w) => selected.has(w.id))

  return (
    <section className="page">
      <div className="toolbar">
        <h1>Dictionary</h1>
        <select
          aria-label="Deck"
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
        {deck && <button onClick={() => setDeckForm(deck)}>Deck settings</button>}
        {deck && <button onClick={() => removeDeck(deck)}>Delete deck</button>}
        <button onClick={() => setDeckForm('new')}>New deck</button>
        <span className="grow" />
        <button className="primary" disabled={decks.length === 0} onClick={() => setEditing('new')}>
          Add word
        </button>
      </div>
      {deck && (
        <p className="muted">
          {languageName(deck.learning_lang)} → {languageName(deck.native_lang)}
        </p>
      )}
      {decks.length === 0 ? (
        <div className="empty">
          <p>First create a deck: it sets the language you learn and your native language.</p>
          <button className="primary" onClick={() => setDeckForm('new')}>
            Create a deck
          </button>
        </div>
      ) : (
        <>
          <div className="toolbar">
            <input
              type="search"
              aria-label="Search"
              placeholder="Search by word or translation"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <select aria-label="Show" value={filter} onChange={(e) => setFilter(e.target.value as Filter)}>
              <option value="all">All words</option>
              <option value="drafts">With an AI draft</option>
              <option value="untranslated">Without a translation</option>
            </select>
            <span className="muted">{countWords(list.total)}</span>
            <span className="grow" />
            {selected.size > 0 && (
              <>
                <button disabled={batch.running} onClick={fillSelected}>
                  Fill with AI ({selected.size})
                </button>
                <button onClick={removeWords}>Delete ({selected.size})</button>
              </>
            )}
          </div>
          {list.items.length === 0 ? (
            <p className="empty">{query || filter !== 'all' ? 'Nothing found.' : 'No words yet.'}</p>
          ) : (
            <table className="words">
              <thead>
                <tr>
                  <th>
                    <input
                      type="checkbox"
                      aria-label="Select all shown words"
                      checked={allShown}
                      onChange={() => setSelected(allShown ? new Set() : new Set(list.items.map((w) => w.id)))}
                    />
                  </th>
                  <th>Word</th>
                  <th>Translation</th>
                  <th>Next review</th>
                </tr>
              </thead>
              <tbody>
                {list.items.map((w) => (
                  <tr key={w.id}>
                    <td>
                      <input
                        type="checkbox"
                        aria-label={`Select ${w.term}`}
                        checked={selected.has(w.id)}
                        onChange={() => toggle(w.id)}
                      />
                    </td>
                    <td>
                      <button
                        className="link"
                        dir="auto"
                        lang={decks.find((d) => d.id === w.deck_id)?.learning_lang}
                        onClick={() => setEditing(w)}
                      >
                        {w.term}
                      </button>
                      {w.ai_draft && <span className="tag">draft</span>}
                    </td>
                    <td dir="auto">{w.translations.join(', ') || <span className="muted">no translation</span>}</td>
                    <td className="muted">
                      {w.due_at ? new Date(w.due_at).toLocaleDateString('en-GB') : w.translations.length ? 'new' : '—'}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {list.items.length < list.total && (
            <button onClick={() => setLimit(limit + PAGE)}>Show more</button>
          )}
        </>
      )}
      {editing && (
        <WordEditor
          word={editing === 'new' ? null : editing}
          deckId={deckId ?? decks[0].id}
          decks={decks}
          onClose={() => {
            setEditing(null)
            changed()
          }}
        />
      )}
      {deckForm && (
        <DeckForm
          deck={deckForm === 'new' ? null : deckForm}
          onClose={() => setDeckForm(null)}
          onSaved={(id) => {
            setDeckForm(null)
            setDeckId(id)
            changed()
          }}
        />
      )}
    </section>
  )
}
