import { disable, enable, isEnabled } from '@tauri-apps/plugin-autostart'
import { ask, open, save } from '@tauri-apps/plugin-dialog'
import { useEffect, useState, type FormEvent, type KeyboardEvent } from 'react'
import { api, type Settings as Values, type SettingsView } from './api'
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
  const [hasKey, setHasKey] = useState<boolean | null>(null)
  const [key, setKey] = useState('')
  const [checking, setChecking] = useState(false)
  const [failures, setFailures] = useState(0)
  const [autostart, setAutostart] = useState(false)

  const load = () => attempt(async () => setView(await api.getSettings()))
  useEffect(() => {
    void load()
    void attempt(async () => setHasKey(await api.hasApiKey()))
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

  async function saveKey(e: FormEvent) {
    e.preventDefault()
    setChecking(true)
    await attempt(async () => {
      await api.setApiKey(key)
      setKey('')
      setHasKey(true)
      notify('The key was checked and saved.')
    })
    setChecking(false)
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
        {hasKey ? (
          <div className="toolbar">
            <span>The Anthropic API key is saved in the system password storage.</span>
            <button
              onClick={() =>
                attempt(async () => {
                  await api.deleteApiKey()
                  setHasKey(false)
                })
              }
            >
              Delete key
            </button>
          </div>
        ) : (
          <form onSubmit={saveKey}>
            <Field
              label="Anthropic API key"
              hint="You can create a key at platform.claude.com. AI gets the word, the context, the languages and the filled fields. Anthropic keeps request data for 30 days."
            >
              <input type="password" {...rawInput} required value={key} onChange={(e) => setKey(e.target.value)} />
            </Field>
            <button className="primary" disabled={checking}>
              {checking ? 'Checking…' : 'Check and save'}
            </button>
          </form>
        )}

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
