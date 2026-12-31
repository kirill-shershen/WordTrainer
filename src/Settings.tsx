import { disable, enable, isEnabled } from '@tauri-apps/plugin-autostart'
import { ask, open, save } from '@tauri-apps/plugin-dialog'
import { useEffect, useState, type FormEvent, type KeyboardEvent } from 'react'
import { api, type Model, type Provider, type Settings as Values, type SettingsView } from './api'
import { attempt, Field, notify, rawInput } from './ui'

const MODIFIERS = ['Control', 'Alt', 'Shift', 'Super'] as const
const isMac = navigator.userAgent.includes('Mac')
const SYMBOLS: Record<string, string> = isMac
  ? { Control: '⌃', Alt: '⌥', Shift: '⇧', Super: '⌘' }
  : { Control: 'Ctrl + ', Alt: 'Alt + ', Shift: 'Shift + ', Super: 'Win + ' }

const shortcutText = (shortcut: string) =>
  shortcut
    .split('+')
    .map((part) => SYMBOLS[part] ?? part.replace(/^(Key|Digit)/, ''))
    .join('')

function readShortcut(e: KeyboardEvent): string | null {
  const pressed = { Control: e.ctrlKey, Alt: e.altKey, Shift: e.shiftKey, Super: e.metaKey }
  const modifiers = MODIFIERS.filter((m) => pressed[m])
  const isKey = /^(Key[A-Z]|Digit\d|F\d+|Space)$/.test(e.code)
  // Shift alone is not enough: the shortcut would catch normal typing.
  return isKey && modifiers.some((m) => m !== 'Shift') ? [...modifiers, e.code].join('+') : null
}

/** Interval between words: "1 h 6 min". */
function every(s: Values): string {
  const minutes = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5))
  const step = Math.max(1, Math.round((minutes(s.words_to) - minutes(s.words_from)) / s.words_per_day))
  const [h, m] = [Math.floor(step / 60), step % 60]
  return [h && `${h} h`, m && `${m} min`].filter(Boolean).join(' ')
}

export function Settings(props: { changed: () => void }) {
  const [view, setView] = useState<SettingsView | null>(null)
  const [failures, setFailures] = useState(0)
  const [autostart, setAutostart] = useState(false)

  const load = () => attempt(async () => setView(await api.getSettings()))
  useEffect(() => {
    void load()
    void attempt(async () => setAutostart(await isEnabled()))
  }, [])

  if (!view) return null
  const values = view.settings

  async function update(part: Partial<Values>) {
    const saved = await attempt(async () => {
      await api.saveSettings({ ...values, ...part })
      return true
    })
    // The fields are created again and show the saved values instead of the rejected ones.
    if (!saved) setFailures((n) => n + 1)
    await load()
  }

  async function backup() {
    const path = await save({
      defaultPath: `wordtrainer-${new Date().toLocaleDateString('sv')}.db`,
      filters: [{ name: 'WordTrainer backup', extensions: ['db'] }],
    })
    if (!path) return
    await attempt(async () => {
      await api.exportBackup(path)
      notify('The backup was saved.')
    })
  }

  async function restore() {
    const path = await open({
      defaultPath: view?.backups_dir,
      filters: [{ name: 'WordTrainer backup', extensions: ['db'] }],
    })
    if (!path) return
    const ok = await ask('All current data will be replaced with data from the backup. It will be saved to a separate file first.', {
      title: 'Restore data?',
      kind: 'warning',
      okLabel: 'Restore',
      cancelLabel: 'Cancel',
    })
    if (!ok) return
    await attempt(async () => {
      await api.restoreBackup(path)
      notify('The data was restored.')
    })
    await load()
    props.changed()
  }

  const timeField = (label: string, key: 'reminder_time' | 'words_from' | 'words_to', enabled: boolean) => (
    <Field label={label}>
      <input
        type="time"
        required
        disabled={!enabled}
        defaultValue={values[key]}
        onBlur={(e) => {
          const time = e.target.value
          if (time && time !== values[key]) void update({ [key]: time })
        }}
      />
    </Field>
  )

  return (
    <section className="page">
      <h1>Settings</h1>
      <div className="narrow" key={failures}>
        <h2>Training</h2>
        <Field label="New words a day">
          <input
            type="number"
            min={0}
            max={1000}
            defaultValue={values.new_per_day}
            onBlur={(e) => {
              const n = e.target.valueAsNumber
              if (Number.isInteger(n) && n !== values.new_per_day) void update({ new_per_day: n })
            }}
          />
        </Field>

        <h2>Reminders</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={values.reminder_enabled}
            onChange={(e) => update({ reminder_enabled: e.target.checked })}
          />
          Remind me to review once a day
        </label>
        {timeField('Time', 'reminder_time', values.reminder_enabled)}
        <label className="check">
          <input
            type="checkbox"
            checked={values.words_enabled}
            onChange={(e) => update({ words_enabled: e.target.checked })}
          />
          Show words from the dictionary during the day
        </label>
        <div className="grid">
          <Field label="Words a day">
            <input
              type="number"
              min={1}
              max={100}
              disabled={!values.words_enabled}
              defaultValue={values.words_per_day}
              onBlur={(e) => {
                const n = e.target.valueAsNumber
                if (Number.isInteger(n) && n !== values.words_per_day) void update({ words_per_day: n })
              }}
            />
          </Field>
          {timeField('From', 'words_from', values.words_enabled)}
          {timeField('To', 'words_to', values.words_enabled)}
        </div>
        <div className="toolbar">
          <button onClick={() => attempt(api.showSample)}>Show an example</button>
          <small className="muted">{values.words_enabled && `About every ${every(values)}`}</small>
        </div>
        <label className="check">
          <input
            type="checkbox"
            checked={autostart}
            onChange={(e) => {
              const on = e.target.checked
              void attempt(async () => {
                await (on ? enable() : disable())
                setAutostart(await isEnabled())
              })
            }}
          />
          Start when I log in
        </label>
        <p className="muted">
          Reminders come only when the app is running. You can close the window. If you do not see them,
          allow notifications for WordTrainer in the system settings. The word comes without a translation: try to recall
          it, then click the notification to check yourself.
        </p>

        <h2>Quick add</h2>
        <Field label="Shortcut" hint="Click the field and press a new shortcut">
          <input
            readOnly
            value={shortcutText(values.shortcut)}
            onKeyDown={(e) => {
              if (e.key === 'Tab') return
              e.preventDefault()
              const shortcut = readShortcut(e)
              if (shortcut) void update({ shortcut })
            }}
          />
        </Field>
        {view.shortcut_error && <p className="banner error">{view.shortcut_error}</p>}

        <h2>AI</h2>
        <AiSettings key={values.ai_provider} values={values} update={update} />

        <h2>Data</h2>
        <p className="muted">
          A backup is made every day, and the last seven are kept: <span className="path">{view.backups_dir}</span>
        </p>
        <div className="toolbar">
          <button onClick={backup}>Save a backup…</button>
          <button onClick={restore}>Restore from a backup…</button>
        </div>
      </div>
    </section>
  )
}

// `keys` is the page where the user creates a key. capabilities/default.json must allow each address.
const PROVIDERS: Record<Provider, { name: string; keys: string; privacy: string }> = {
  anthropic: {
    name: 'Anthropic',
    keys: 'https://platform.claude.com/settings/keys',
    privacy: 'Anthropic can keep request data for 30 days.',
  },
  openai: { name: 'OpenAI', keys: 'https://platform.openai.com/api-keys', privacy: '' },
  gemini: {
    name: 'Google Gemini',
    keys: 'https://aistudio.google.com/apikey',
    privacy: 'Some models have a free tier, but Google uses the data from free requests to improve its products.',
  },
  openrouter: {
    name: 'OpenRouter',
    keys: 'https://openrouter.ai/keys',
    privacy: 'It passes requests to other companies. Each model has its own data rules.',
  },
}

/** Provider, key and model. It is created again for each provider. */
function AiSettings({ values, update }: { values: Values; update: (part: Partial<Values>) => Promise<void> }) {
  const provider = values.ai_provider
  const { name, keys, privacy } = PROVIDERS[provider]
  const model = values.ai_models[provider] ?? ''
  const [hasKey, setHasKey] = useState<boolean | null>(null)
  const [key, setKey] = useState('')
  const [checking, setChecking] = useState(false)
  const [models, setModels] = useState<Model[] | null>(null)

  useEffect(() => {
    void attempt(async () => setHasKey(await api.hasApiKey(provider)))
  }, [provider])
  useEffect(() => {
    if (hasKey) void attempt(async () => setModels(await api.listModels(provider)))
  }, [provider, hasKey])

  async function saveKey(e: FormEvent) {
    e.preventDefault()
    setChecking(true)
    await attempt(async () => {
      await api.setApiKey(provider, key)
      setKey('')
      setHasKey(true)
      notify('The key was checked and saved.')
    })
    setChecking(false)
  }

  return (
    <>
      <Field label="Provider">
        <select
          value={provider}
          disabled={checking}
          onChange={(e) => update({ ai_provider: e.target.value as Provider })}
        >
          {Object.entries(PROVIDERS).map(([id, p]) => (
            <option key={id} value={id}>
              {p.name}
            </option>
          ))}
        </select>
      </Field>
      <p>
        <a href={keys} target="_blank" rel="noreferrer">
          Create an API key on the {name} website
        </a>
      </p>
      {hasKey === false && (
        <form onSubmit={saveKey}>
          <Field
            label={`${name} API key`}
            hint={`AI gets the word, the context, the languages and the filled fields. ${privacy}`}
          >
            <input type="password" {...rawInput} required value={key} onChange={(e) => setKey(e.target.value)} />
          </Field>
          <button className="primary" disabled={checking}>
            {checking ? 'Checking…' : 'Check and save'}
          </button>
        </form>
      )}
      {hasKey && (
        <>
          <Field label="Model" hint="The price depends on the model. You can see the prices on the website of the service.">
            <select
              value={model}
              onChange={(e) => update({ ai_models: { ...values.ai_models, [provider]: e.target.value } })}
            >
              {!model && (
                <option value="" disabled>
                  {models ? 'Choose a model' : 'Loading…'}
                </option>
              )}
              {/* The saved model stays visible while the list loads or if it is no longer there. */}
              {model && !models?.some((m) => m.id === model) && <option value={model}>{model}</option>}
              {models?.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                </option>
              ))}
            </select>
          </Field>
          <div className="toolbar">
            <span>The {name} API key is saved in the system password storage.</span>
            <button
              onClick={() =>
                attempt(async () => {
                  await api.deleteApiKey(provider)
                  setHasKey(false)
                  setModels(null)
                })
              }
            >
              Delete key
            </button>
          </div>
        </>
      )}
    </>
  )
}
