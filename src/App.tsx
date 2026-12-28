import { listen } from '@tauri-apps/api/event'
import { useCallback, useEffect, useRef, useState } from 'react'
import { api, type Deck, type Word } from './api'
import { Import } from './Import'
import { Settings } from './Settings'
import { Stats } from './Stats'
import { Study } from './study/Study'
import { attempt, notify, Notices, words } from './ui'
import { WordEditor } from './WordEditor'
import { Words } from './Words'

const PAGES = {
  study: 'Training',
  words: 'Dictionary',
  import: 'Import',
  stats: 'Statistics',
  settings: 'Settings',
}
type Page = keyof typeof PAGES

export type Batch = { running: boolean; start: (ids: number[]) => void }

/** After this many errors in a row, the problem is not the word but the key, the limit or the network. */
const MAX_FAILURES = 3

export function App() {
  const [page, setPage] = useState<Page>('study')
  const [decks, setDecks] = useState<Deck[] | null>(null)
  const [version, setVersion] = useState(0)
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null)
  const [opened, setOpened] = useState<Word | null>(null)
  const stop = useRef(false)
  const changed = useCallback(() => setVersion((v) => v + 1), [])

  useEffect(() => {
    void attempt(async () => setDecks(await api.listDecks()))
  }, [version])

  useEffect(() => {
    const subscriptions = [
      listen<Page>('navigate', (e) => setPage(e.payload)),
      listen('changed', changed),
      listen<number>('open-word', (e) => {
        changed()
        void attempt(async () => {
          const word = await api.getWord(e.payload)
          // We do not replace an open card: it may have unsaved changes.
          setOpened((current) => current ?? word)
        })
      }),
    ]
    // The study day could change while the window was in the background.
    window.addEventListener('focus', changed)
    return () => {
      subscriptions.forEach((s) => void s.then((f) => f()))
      window.removeEventListener('focus', changed)
    }
  }, [changed])

  async function startBatch(ids: number[]) {
    stop.current = false
    let done = 0
    let failures = 0
    let failed = 0
    let lastError = ''
    for (const [i, id] of ids.entries()) {
      if (stop.current || failures === MAX_FAILURES) break
      setProgress({ done: i, total: ids.length })
      try {
        await api.generateDraft(id)
        done++
        failures = 0
        changed()
      } catch (e) {
        failures++
        failed++
        lastError = String(e)
      }
    }
    setProgress(null)
    const text = `Drafts ready: ${done} of ${ids.length}. They are marked in the dictionary.`
    notify(failed ? `${text} Errors: ${failed}. ${lastError}` : text, failed > 0)
  }

  if (!decks) return <Notices />
  const due = decks.reduce((n, d) => n + d.due, 0)
  return (
    <div className="app">
      <nav aria-label="Pages">
        {(Object.keys(PAGES) as Page[]).map((p) => (
          <button key={p} aria-current={p === page ? 'page' : undefined} onClick={() => setPage(p)}>
            {PAGES[p]}
            {p === 'study' && due > 0 && (
              <span className="count" aria-label={`to review: ${words(due)}`}>
                {due}
              </span>
            )}
          </button>
        ))}
        <span className="grow" />
        {progress && (
          <div className="progress">
            <small>
              AI: {progress.done} of {progress.total}
            </small>
            <progress value={progress.done} max={progress.total} />
            <button onClick={() => (stop.current = true)}>Stop</button>
          </div>
        )}
      </nav>
      <main>
        {page === 'study' && (
          <Study decks={decks} version={version} changed={changed} onAddWords={() => setPage('words')} />
        )}
        {page === 'words' && (
          <Words
            decks={decks}
            version={version}
            changed={changed}
            batch={{ running: progress !== null, start: startBatch }}
          />
        )}
        {page === 'import' && <Import decks={decks} changed={changed} />}
        {page === 'stats' && <Stats decks={decks} version={version} />}
        {page === 'settings' && <Settings changed={changed} />}
      </main>
      {opened && (
        <WordEditor
          key={opened.id}
          word={opened}
          deckId={opened.deck_id}
          decks={decks}
          onClose={() => {
            setOpened(null)
            changed()
          }}
        />
      )}
      <Notices />
    </div>
  )
}
