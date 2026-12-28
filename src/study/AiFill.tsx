import { useState } from 'react'
import { api, type Word } from '../api'
import { additions, isEmpty, KEYS, LABELS, merge } from '../draft'
import { attempt, notify } from '../ui'

/** Fills empty card fields. The data goes to the dictionary only after the user confirms it. */
export function AiFill({ word, onChange }: { word: Word; onChange: (word: Word) => void }) {
  const [busy, setBusy] = useState(false)
  const added = additions(word, word.ai_draft)

  async function run(action: () => Promise<Word>) {
    setBusy(true)
    const next = await attempt(action)
    setBusy(false)
    if (next) onChange(next)
  }

  const generate = () =>
    run(async () => {
      const next = await api.generateDraft(word.id)
      if (additions(next, next.ai_draft).length === 0) notify('AI found nothing to add to the card.')
      return next
    })
  const save = () =>
    run(async () => {
      const { ai_draft, fsrs_card: _card, due_at: _due, ...fields } = word
      await api.saveWord({ ...merge(fields, ai_draft), clear_draft: true })
      return api.getWord(word.id)
    })
  const reject = () =>
    run(async () => {
      await api.rejectDraft(word.id)
      return api.getWord(word.id)
    })

  if (added.length > 0) {
    return (
      <div className="banner ai">
        <span>AI suggests: {added.map((k) => LABELS[k].toLowerCase()).join(', ')}. Check the data above.</span>
        <button disabled={busy} onClick={reject}>
          Reject
        </button>
        <button className="primary" disabled={busy} onClick={save}>
          Save
        </button>
      </div>
    )
  }
  if (!KEYS.some((k) => isEmpty(word[k]))) return null
  return (
    <button disabled={busy} onClick={generate}>
      {busy ? 'Filling…' : 'Fill with AI'}
    </button>
  )
}
