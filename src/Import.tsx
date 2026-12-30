import { open } from '@tauri-apps/plugin-dialog'
import { useEffect, useState } from 'react'
import { api, type Deck, type ImportResult, type Mapping, type NoteType, type WordPreview } from './api'
import { DeckForm } from './DeckForm'
import { attempt, words } from './ui'

const FIELDS = [
  ['term', 'Word'],
  ['translation', 'Translation'],
  ['transcription', 'Transcription'],
  ['example', 'Example'],
] as const

export function Import(props: { decks: Deck[]; changed: () => void }) {
  const { decks } = props
  const [path, setPath] = useState<string | null>(null)
  const [types, setTypes] = useState<NoteType[]>([])
  const [mappings, setMappings] = useState<Mapping[]>([])
  const [deckId, setDeckId] = useState<number | null>(null)
  const [preview, setPreview] = useState<WordPreview[]>([])
  const [result, setResult] = useState<ImportResult | null>(null)
  const [busy, setBusy] = useState(false)
  const [newDeck, setNewDeck] = useState(false)
  const [fileDeck, setFileDeck] = useState<string | null>(null)
  const target = deckId ?? decks[0]?.id
  const sameName = (name: string) => decks.find((d) => d.name.toLowerCase() === name.toLowerCase())
  const missingDeck = fileDeck && !sameName(fileDeck) ? fileDeck : null

  useEffect(() => {
    if (!path) return
    let current = true
    void attempt(async () => {
      const next = await api.previewApkg(path, mappings)
      if (current) setPreview(next)
    })
    return () => {
      current = false
    }
  }, [path, mappings])

  async function choose() {
    const file = await open({ filters: [{ name: 'Anki deck or text', extensions: ['apkg', 'txt'] }] })
    if (!file) return
    setBusy(true)
    const found = await attempt(() => api.inspectApkg(file))
    setBusy(false)
    if (!found) return
    setResult(null)
    setPreview([])
    setTypes(found.types)
    setFileDeck(found.deck)
    const existing = found.deck && sameName(found.deck)
    if (existing) setDeckId(existing.id)
    // Usually the first field is the word and the second is the translation. Types with one field have no translation.
    setMappings(
      found.types
        .filter((t) => t.fields.length > 1)
        .map((t) => ({ notetype_id: t.id, term: 0, translation: 1, transcription: null, example: null })),
    )
    setPath(file)
  }

  async function run() {
    if (!path || !target) return
    setBusy(true)
    const done = await attempt(() => api.importApkg(path, target, mappings))
    setBusy(false)
    if (!done) return
    setResult(done)
    setPath(null)
    props.changed()
  }

  const hasNotes = preview.some((w) => w.note)

  const change = (id: number, part: Partial<Mapping>) =>
    setMappings((all) => all.map((m) => (m.notetype_id === id ? { ...m, ...part } : m)))

  function toggle(type: NoteType, on: boolean) {
    setMappings((all) =>
      on
        ? [
            ...all,
            {
              notetype_id: type.id,
              term: 0,
              translation: Math.min(1, type.fields.length - 1),
              transcription: null,
              example: null,
            },
          ]
        : all.filter((m) => m.notetype_id !== type.id),
    )
  }

  return (
    <section className="page">
      <h1>Import</h1>
      <p className="muted">
        You can import Anki decks (.apkg) and text files in the Anki format (.txt). Only text is imported: no audio,
        images or progress.
      </p>
      <button className={path ? '' : 'primary'} disabled={busy} onClick={choose}>
        {path ? 'Choose another file' : 'Choose a file'}
      </button>

      {result && (
        <div className="banner" role="status">
          <b>Added: {words(result.added)}.</b>
          <ul>
            <li>Skipped duplicates: {result.duplicates}</li>
            <li>Skipped because you deleted them from the card: {result.ignored}</li>
            <li>Skipped without a word: {result.no_term}</li>
            <li>Skipped without a translation: {result.no_translation}</li>
          </ul>
        </div>
      )}

      {path && types.length === 0 && <p>There are no notes in the file.</p>}
      {path && types.length > 0 && (
        <>
          <p className="path">{path}</p>
          <div className="toolbar">
            <label className="inline">
              Deck{' '}
              <select
                disabled={decks.length === 0}
                value={target ?? ''}
                onChange={(e) => setDeckId(Number(e.target.value))}
              >
                {decks.length === 0 && <option value="">No decks</option>}
                {decks.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </select>
            </label>
            <button onClick={() => setNewDeck(true)}>{missingDeck ? `Create deck “${missingDeck}”` : 'New deck'}</button>
          </div>

          <h2>Which fields to import</h2>
          {types.map((t) => {
            const m = mappings.find((x) => x.notetype_id === t.id)
            return (
              <fieldset key={t.id}>
                <legend>
                  <label>
                    <input type="checkbox" checked={!!m} onChange={(e) => toggle(t, e.target.checked)} /> {t.name} (
                    {t.notes})
                  </label>
                </legend>
                {m && (
                  <div className="grid">
                    {FIELDS.map(([key, label]) => (
                      <label className="field" key={key}>
                        <span>{label}</span>
                        <select
                          value={m[key] ?? ''}
                          onChange={(e) =>
                            change(t.id, { [key]: e.target.value === '' ? null : Number(e.target.value) })
                          }
                        >
                          {(key === 'transcription' || key === 'example') && <option value="">Do not import</option>}
                          {t.fields.map((f, i) => (
                            <option key={i} value={i}>
                              {f}
                            </option>
                          ))}
                        </select>
                      </label>
                    ))}
                  </div>
                )}
              </fieldset>
            )
          })}

          <h2>How it will look</h2>
          {preview.length === 0 ? (
            <p className="muted">These fields do not give any words.</p>
          ) : (
            <table className="words">
              <thead>
                <tr>
                  <th>Word</th>
                  <th>Translation</th>
                  <th>Transcription</th>
                  <th>Example</th>
                  {hasNotes && <th>Note</th>}
                </tr>
              </thead>
              <tbody>
                {preview.map((w, i) => (
                  <tr key={i}>
                    <td dir="auto">{w.term}</td>
                    <td dir="auto">{w.translations.join(', ')}</td>
                    <td>{w.transcription}</td>
                    <td dir="auto">{w.example}</td>
                    {hasNotes && <td dir="auto">{w.note}</td>}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <button className="primary" disabled={busy || !target || preview.length === 0} onClick={run}>
            {busy ? 'Importing…' : 'Import words'}
          </button>
        </>
      )}
      {newDeck && (
        <DeckForm
          deck={null}
          name={missingDeck ?? undefined}
          onClose={() => setNewDeck(false)}
          onSaved={(id) => {
            setNewDeck(false)
            setDeckId(id)
            props.changed()
          }}
        />
      )}
    </section>
  )
}
