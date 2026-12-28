import { expect, test } from 'vitest'
import { additions, merge } from './draft'

const draft = { translations: ['Ufer'], transcription: 'bæŋk', grammar: '', examples: [], hint: 'x' }

test('a draft fills only empty fields', () => {
  const word = { translations: ['Bank'], transcription: ' ', grammar: '', examples: [], hint: '' }
  expect(additions(word, draft)).toEqual(['transcription', 'hint'])
  expect(merge(word, draft)).toEqual({ ...word, transcription: 'bæŋk', hint: 'x' })
  expect(additions(word, null)).toEqual([])
})
