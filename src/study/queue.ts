import type { Word } from '../api'

/** `repeat`: the word was already forgotten in this training, so a new answer does not change the schedule. */
export type QueueItem = { word: Word; repeat: boolean }

/** Removes the first word; a forgotten one goes back to the end. */
export function advance(queue: QueueItem[], forgotten: boolean): QueueItem[] {
  const [first, ...rest] = queue
  return forgotten ? [...rest, { word: first.word, repeat: true }] : rest
}
