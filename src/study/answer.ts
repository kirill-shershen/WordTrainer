/** Part of an answer for highlighting: `ok: false` means an extra, missing or wrong character. */
export type Mark = { text: string; ok: boolean }
export type Check = { result: 'exact' | 'typo' | 'wrong'; expected: Mark[]; actual: Mark[] }

const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' })

/** Vowel marks are usually not written in Arabic and Hebrew, so it is not a mistake to skip them. */
const OPTIONAL_MARKS = /[\u0591-\u05BD\u05BF\u05C1\u05C2\u05C4\u05C5\u05C7\u064B-\u0652\u0670]/g
/** Only Latin, Greek and Cyrillic diacritics: in Hindi and Japanese such marks change the word. */
const DIACRITICS = /[\u0300-\u036f]/g

function split(text: string): string[] {
  const clean = text.normalize('NFC').replace(/[’‘ʼ]/g, "'").trim().replace(/\s+/g, ' ')
  return Array.from(segmenter.segment(clean), (s) => s.segment)
}

function tolerance(length: number): number {
  return length <= 3 ? 0 : length <= 7 ? 1 : 2
}

/** Compares the answer with the expected word: Damerau–Levenshtein distance by graphemes. */
export function checkAnswer(expected: string, actual: string, lang: string): Check {
  const key = (g: string) => g.replace(OPTIONAL_MARKS, '').toLocaleLowerCase(lang)
  const a = split(expected)
  const b = split(actual)
  const ka = a.map(key)
  const kb = b.map(key)

  const d: number[][] = a.concat('').map((_, i) => b.concat('').map((_, j) => (i === 0 ? j : j === 0 ? i : 0)))
  const swapped = (i: number, j: number) =>
    i > 1 && j > 1 && ka[i - 1] === kb[j - 2] && ka[i - 2] === kb[j - 1] && ka[i - 1] !== kb[j - 1]
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      const change = ka[i - 1] === kb[j - 1] ? 0 : 1
      d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + change)
      if (swapped(i, j)) d[i][j] = Math.min(d[i][j], d[i - 2][j - 2] + 1)
    }
  }

  // Backward pass: which characters matched.
  const marksA: Mark[] = a.map((text) => ({ text, ok: false }))
  const marksB: Mark[] = b.map((text) => ({ text, ok: false }))
  let [i, j] = [a.length, b.length]
  while (i > 0 && j > 0) {
    if (ka[i - 1] === kb[j - 1] && d[i][j] === d[i - 1][j - 1]) {
      marksA[--i].ok = true
      marksB[--j].ok = true
    } else if (swapped(i, j) && d[i][j] === d[i - 2][j - 2] + 1) {
      i -= 2
      j -= 2
    } else if (d[i][j] === d[i - 1][j - 1] + 1) {
      i--
      j--
    } else if (d[i][j] === d[i - 1][j] + 1) i--
    else j--
  }

  const plain = (keys: string[]) => keys.join('').normalize('NFD').replace(DIACRITICS, '')
  const distance = d[a.length][b.length]
  const result =
    distance === 0
      ? 'exact'
      : plain(ka) === plain(kb) || distance <= tolerance(a.length)
        ? 'typo'
        : 'wrong'
  return { result, expected: marksA, actual: marksB }
}
