import { expect, test } from 'vitest'
import { checkAnswer, type Mark } from './answer'

const result = (expected: string, actual: string, lang = 'en') => checkAnswer(expected, actual, lang).result
const bad = (marks: Mark[]) => marks.filter((m) => !m.ok).map((m) => m.text).join('')

test('exact answer: case, spaces, Unicode form and apostrophe do not matter', () => {
  expect(result('To  go', ' to go ')).toBe('exact')
  expect(result('café', 'cafe\u0301', 'fr')).toBe('exact')
  expect(result("don't", 'don’t')).toBe('exact')
  expect(result('IŞIK', 'ışık', 'tr')).toBe('exact')
})

test('typos: the limit depends on the length', () => {
  expect(result('cat', 'cut')).toBe('wrong')
  expect(result('house', 'hous')).toBe('typo')
  expect(result('house', 'huose')).toBe('typo')
  expect(result('house', 'hoes')).toBe('wrong')
  expect(result('beautiful', 'beutifull')).toBe('typo')
  expect(result('house', '')).toBe('wrong')
  expect(result('cat', '')).toBe('wrong')
})

test('diacritics: always a typo, even in a short word', () => {
  expect(result('año', 'ano', 'es')).toBe('typo')
  expect(result('élève', 'eleve', 'fr')).toBe('typo')
})

test('Chinese characters, kana, Hindi: a wrong character in a short word changes the word', () => {
  expect(result('学校', '学生', 'ja')).toBe('wrong')
  expect(result('学校', '学校', 'ja')).toBe('exact')
  expect(result('が', 'か', 'ja')).toBe('wrong')
  expect(result('की', 'का', 'hi')).toBe('wrong')
})

test('Arabic: vowel marks are optional', () => {
  expect(result('كِتَاب', 'كتاب', 'ar')).toBe('exact')
  expect(result('كتاب', 'كتب', 'ar')).toBe('typo')
})

test('highlighting shows differences on both sides', () => {
  const missing = checkAnswer('house', 'huse', 'en')
  expect(bad(missing.expected)).toBe('o')
  expect(bad(missing.actual)).toBe('')
  const extra = checkAnswer('house', 'hoause', 'en')
  expect(bad(extra.expected)).toBe('')
  expect(bad(extra.actual)).toBe('a')
  const swap = checkAnswer('house', 'huose', 'en')
  expect(bad(swap.expected)).toBe('ou')
  expect(bad(checkAnswer('house', '', 'en').expected)).toBe('house')
})
