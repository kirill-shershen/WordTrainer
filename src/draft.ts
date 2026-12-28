import type { Draft } from './api'

export type DraftKey = keyof Draft

export const LABELS: Record<DraftKey, string> = {
  translations: 'Translation',
  transcription: 'Transcription',
  grammar: 'Grammar',
  examples: 'Examples',
  hint: 'Hint',
}
export const KEYS = Object.keys(LABELS) as DraftKey[]

export const isEmpty = (value: Draft[DraftKey]) =>
  typeof value === 'string' ? !value.trim() : !value.some((v) => (typeof v === 'string' ? v.trim() : v.text.trim()))

/** Fills empty fields from the draft. Filled fields stay the same; the dictionary card offers to replace them. */
export function merge<T extends Draft>(word: T, draft: Draft | null): T {
  if (!draft) return word
  const filled = Object.fromEntries(KEYS.filter((k) => isEmpty(word[k])).map((k) => [k, draft[k]]))
  return { ...word, ...filled }
}

/** Empty fields for which the draft has a value. */
export const additions = (word: Draft, draft: Draft | null) =>
  draft ? KEYS.filter((k) => isEmpty(word[k]) && !isEmpty(draft[k])) : []
