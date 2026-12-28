import { emit, listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'
import { api, type Deck, type Word } from './api'
import { Session } from './study/Study'
import { attempt, Notices } from './ui'

/** A separate window with one word. It opens after a click on a notification. */
export function CardWindow() {
  const [shown, setShown] = useState<{ word: Word; decks: Deck[]; key: number } | null>(null)

  useEffect(() => {
    const stop = listen<number>('show-word', (e) => {
      setShown(null)
      void attempt(async () => {
        const [word, decks] = await Promise.all([api.getWord(e.payload), api.listDecks()])
        // Each time the card starts from the beginning, even if it is the same word.
        setShown({ word, decks, key: Date.now() })
      })
    })
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') void api.hideCard()
    }
    window.addEventListener('keydown', onKey)
    return () => {
      void stop.then((f) => f())
      window.removeEventListener('keydown', onKey)
    }
  }, [])

  return (
    <main>
      {shown && (
        <Session
          key={shown.key}
          single
          words={[shown.word]}
          decks={shown.decks}
          mode="cards"
          onFinish={() => {
            void emit('changed')
            void api.hideCard()
          }}
        />
      )}
      <Notices />
    </main>
  )
}
