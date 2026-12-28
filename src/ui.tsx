import { useEffect, useRef, useSyncExternalStore, type ReactNode } from 'react'

type Notice = { text: string; error: boolean } | null
let notice: Notice = null
let timer: ReturnType<typeof setTimeout>
const listeners = new Set<() => void>()

export function notify(text: string, error = false) {
  setNotice({ text, error })
  clearTimeout(timer)
  if (!error) timer = setTimeout(() => setNotice(null), 5000)
}

function setNotice(value: Notice) {
  notice = value
  listeners.forEach((l) => l())
}

/** Runs an action. If it fails, shows the error to the user and returns undefined. */
export async function attempt<T>(action: () => Promise<T>): Promise<T | undefined> {
  try {
    return await action()
  } catch (e) {
    notify(typeof e === 'string' ? e : String((e as Error)?.message ?? e), true)
  }
}

export function Notices() {
  const current = useSyncExternalStore(
    (l) => (listeners.add(l), () => listeners.delete(l)),
    () => notice,
  )
  return (
    <div className="notices" role="status" aria-live="polite">
      {current && (
        <div className={current.error ? 'notice error' : 'notice'}>
          <span>{current.text}</span>
          <button className="plain" aria-label="Close the message" onClick={() => setNotice(null)}>
            ×
          </button>
        </div>
      )}
    </div>
  )
}

/** Modal window. `onClose` is also called on Esc: it decides whether to close the window. */
export function Modal(props: { title: string; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    ref.current?.showModal()
  }, [])
  return (
    <dialog
      ref={ref}
      aria-label={props.title}
      onCancel={(e) => {
        e.preventDefault()
        props.onClose()
      }}
    >
      <header>
        <h2>{props.title}</h2>
        <button className="plain" aria-label="Close" onClick={props.onClose}>
          ×
        </button>
      </header>
      {props.children}
    </dialog>
  )
}

export function Field(props: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="field">
      <span>{props.label}</span>
      {props.children}
      {props.hint && <small>{props.hint}</small>}
    </label>
  )
}

/** Turns off macOS autocorrect: it would change answers and words. */
export const rawInput = { autoComplete: 'off', autoCorrect: 'off', autoCapitalize: 'off', spellCheck: false }

/** "1 word", "2 words". */
export const plural = (n: number, noun: string) => `${n.toLocaleString('en')} ${noun}${n === 1 ? '' : 's'}`
export const words = (n: number) => plural(n, 'word')
