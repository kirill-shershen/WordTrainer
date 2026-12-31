import { expect, test } from 'vitest'
import capabilities from '../src-tauri/capabilities/default.json?raw'
import settings from './Settings.tsx?raw'

// A link that is not allowed does nothing when the user clicks it.
test('the app can open the key page of each provider', () => {
  const links = [...settings.matchAll(/keys: '(https:[^']+)'/g)].map((m) => m[1])
  expect(links).toHaveLength(4)
  for (const link of links) expect(capabilities).toContain(`"${link}"`)
})
