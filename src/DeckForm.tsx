import { useEffect, useState, type FormEvent } from 'react'
import { api, type Deck } from './api'
import { LANGUAGES, languageName, loadVoices, parseLanguage, voicesFor, say, type Voice } from './languages'
import { Field, Modal, attempt, notify } from './ui'

const OTHER = 'other'

function LanguageSelect(props: { value: string; onChange: (code: string) => void }) {
  const listed = LANGUAGES.some((l) => l.code === props.value)
  const [custom, setCustom] = useState(false)
  return (
    <>
      <select
        value={custom ? OTHER : props.value}
        onChange={(e) => {
          setCustom(e.target.value === OTHER)
          props.onChange(e.target.value === OTHER ? '' : e.target.value)
        }}
      >
        <option value="" disabled>
          Choose a language
        </option>
        {!listed && props.value && !custom && <option value={props.value}>{languageName(props.value)}</option>}
        {LANGUAGES.map((l) => (
          <option key={l.code} value={l.code}>
            {l.name}
          </option>
        ))}
        <option value={OTHER}>Other language…</option>
      </select>
      {custom && (
        <input
          aria-label="Language code"
          placeholder="BCP 47 code, for example oc"
          value={props.value}
          onChange={(e) => props.onChange(e.target.value)}
        />
      )}
    </>
  )
}

export function DeckForm(props: { deck: Deck | null; name?: string; onClose: () => void; onSaved: (id: number) => void }) {
  const [name, setName] = useState(props.deck?.name ?? props.name ?? '')
  const [learning, setLearning] = useState(props.deck?.learning_lang ?? '')
  const [native, setNative] = useState(props.deck?.native_lang ?? 'ru')
  const [voiceId, setVoiceId] = useState(props.deck?.voice_id ?? null)
  const [voices, setVoices] = useState<Voice[]>([])
  useEffect(() => {
    void attempt(async () => setVoices(await loadVoices()))
  }, [])
  const available = learning ? voicesFor(voices, learning) : []

  async function submit(e: FormEvent) {
    e.preventDefault()
    const learning_lang = parseLanguage(learning)
    const native_lang = parseLanguage(native)
    if (!learning_lang || !native_lang) return notify('Choose both languages or enter a valid code.', true)
    const voice_id = available.some((v) => v.id === voiceId) ? voiceId : null
    const id = await attempt(() =>
      api.saveDeck({ id: props.deck?.id ?? null, name, learning_lang, native_lang, voice_id }),
    )
    if (id !== undefined) props.onSaved(id)
  }

  return (
    <Modal title={props.deck ? 'Deck settings' : 'New deck'} onClose={props.onClose}>
      <form onSubmit={submit}>
        <Field label="Name">
          <input autoFocus required value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
        <Field label="Language you learn">
          <LanguageSelect value={learning} onChange={setLearning} />
        </Field>
        <Field label="Native language">
          <LanguageSelect value={native} onChange={setNative} />
        </Field>
        {learning && (
          <Field
            label="Voice"
            hint={available.length === 0 && 'There is no system voice for this language, so listening will not be available.'}
          >
            <select
              disabled={available.length === 0}
              value={voiceId ?? ''}
              onChange={(e) => {
                const id = e.target.value || null
                setVoiceId(id)
                void say(name || languageName(learning), { learning_lang: learning, voice_id: id })
              }}
            >
              <option value="">Default</option>
              {available.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.name} ({v.language})
                </option>
              ))}
            </select>
          </Field>
        )}
        <footer>
          <button type="button" onClick={props.onClose}>
            Cancel
          </button>
          <button className="primary">Save</button>
        </footer>
      </form>
    </Modal>
  )
}
