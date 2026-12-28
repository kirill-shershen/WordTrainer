import { getVoices, speak, type Voice } from 'tauri-plugin-tts-api'
import { attempt } from './ui'

const CODES =
  'af am ar az be bg bn bs ca cs cy da de el en en-GB en-US es es-MX et eu fa fi fil fr fr-CA ga gl gu he hi hr hu hy id is it ja ka kk km kn ko ky la lo lt lv mk ml mn mr ms my nb ne nl pa pl pt-BR pt-PT ro ru sk sl sq sr sv sw ta te tg th tr tt uk ur uz vi yue zh-CN zh-TW'.split(' ')

const names = new Intl.DisplayNames('en', { type: 'language' })

export function languageName(code: string): string {
  try {
    return names.of(code) ?? code
  } catch {
    return code
  }
}

export const LANGUAGES = CODES.map((code) => ({ code, name: languageName(code) })).sort((a, b) =>
  a.name.localeCompare(b.name, 'en'),
)

/** Returns the BCP 47 code in its standard form, or null. */
export function parseLanguage(code: string): string | null {
  try {
    return Intl.getCanonicalLocales(code.trim())[0] ?? null
  } catch {
    return null
  }
}

const base = (code: string) => code.toLowerCase().split(/[-_]/)[0]

/** System voices are requested each time: the user could install a new one. */
export const loadVoices = () => getVoices()
export const voicesFor = (voices: Voice[], lang: string) => voices.filter((v) => base(v.language) === base(lang))
export type { Voice }

export const say = (text: string, deck: { learning_lang: string; voice_id: string | null }) =>
  attempt(() => speak({ text, language: deck.learning_lang, voiceId: deck.voice_id ?? undefined }))
