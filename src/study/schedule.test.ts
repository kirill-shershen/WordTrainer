import { expect, test } from 'vitest'
import type { Word } from '../api'
import { advance, type QueueItem } from './queue'
import { choices } from './schedule'

test('new word: whole days, higher ratings give longer intervals', async () => {
  const c = await choices(null, new Date(2026, 0, 10, 15, 30))
  expect([c[1].days, c[2].days, c[3].days, c[4].days]).toEqual([1, 2, 3, 8])
  expect(new Date(c[3].dueAt)).toEqual(new Date(2026, 0, 13, 12))
})

test('an answer at 02:00 belongs to the previous study day', async () => {
  const c = await choices(null, new Date(2026, 0, 11, 2))
  expect(new Date(c[1].dueAt)).toEqual(new Date(2026, 0, 11, 12))
})

test('a card survives saving to JSON, and the interval grows', async () => {
  const first = await choices(null, new Date(2026, 0, 10, 23))
  const stored = JSON.parse(JSON.stringify(first[3].card))
  // In the morning: less than three full days between the answers, but three study days have passed.
  const second = await choices(stored, new Date(2026, 0, 13, 8))
  expect(second[3].days).toBe(14)
  expect(second[1].days).toBeGreaterThanOrEqual(1)
})

test('intervals are whole numbers even when the clocks change', async () => {
  let card: object | null = null
  let time = new Date(2026, 2, 1, 9)
  for (let i = 0; i < 6; i++) {
    const next: Awaited<ReturnType<typeof choices>> = await choices(card, time)
    expect(next[1].days).toBeGreaterThanOrEqual(1)
    card = JSON.parse(JSON.stringify(next[2].card))
    time = new Date(next[2].dueAt)
    expect(time.getHours()).toBe(12)
  }
})

test('a forgotten word goes back to the end until it is answered', () => {
  const item = (id: number): QueueItem => ({ word: { id } as Word, repeat: false })
  let q = advance([item(1), item(2)], true)
  expect(q.map((i) => [i.word.id, i.repeat])).toEqual([[2, false], [1, true]])
  q = advance(advance(q, false), true)
  expect(q.map((i) => i.word.id)).toEqual([1])
  expect(advance(q, false)).toEqual([])
})
