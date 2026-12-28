import { DefaultScheduler } from 'ts-fsrs'
import type { Rating } from '../api'

/**
 * The model is set explicitly: FSRS-7, the library default,
 * has different card fields and intervals shorter than a day.
 */
const scheduler = DefaultScheduler({ version: 'FSRS-6', desiredRetention: 0.9, enableShortTerm: false })

const DAY = 86_400_000
export type Choice = { card: object; dueAt: number; days: number }

/**
 * FSRS counts in whole study days, so it gets noon UTC of the study day instead of the answer time.
 * Otherwise an answer in the evening and a review the next morning would count as the same day.
 */
function toFsrsDay(time: Date): Date {
  const shifted = new Date(time)
  shifted.setHours(shifted.getHours() - 4)
  return new Date(Date.UTC(shifted.getFullYear(), shifted.getMonth(), shifted.getDate(), 12))
}

/** Noon of the same calendar day in local time. */
function toLocal(day: Date): number {
  return new Date(day.getUTCFullYear(), day.getUTCMonth(), day.getUTCDate(), 12).getTime()
}

type Card = ReturnType<Awaited<typeof scheduler>['newCard']>
type Stored = Omit<Card, 'dueAt' | 'lastReviewAt'> & { dueAt: string; lastReviewAt?: string | null }

/** The database stores the card as JSON, where dates become strings. */
function revive(card: Stored): Card {
  const lastReviewAt = card.lastReviewAt ? new Date(card.lastReviewAt) : card.lastReviewAt
  return { ...card, dueAt: new Date(card.dueAt), lastReviewAt } as Card
}

/** What happens to the word for each of the four ratings. */
export async function choices(card: object | null, time = new Date()): Promise<Record<Rating, Choice>> {
  const s = await scheduler
  const now = toFsrsDay(time)
  const current = card ? revive(card as Stored) : s.newCard({ now })
  const result = {} as Record<Rating, Choice>
  for (const { grade, card } of s.preview({ card: current, now })) {
    const due = new Date(card.dueAt)
    result[grade as Rating] = {
      card,
      dueAt: toLocal(due),
      days: Math.round((due.getTime() - now.getTime()) / DAY),
    }
  }
  return result
}
