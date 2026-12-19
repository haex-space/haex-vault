// Run with `pnpm check:extensions`. Issue #1336 (UI-10), `DESIGN.md`: a line of the developer console
// says its level in words, not by its colour alone.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

test('an error or warning line of the developer console names its level', () => {
  const devConsole = readFileSync(
    'src/components/extensions/DevConsole.vue',
    'utf8',
  )
  assert.match(devConsole, /t\(`extensions\.dev\.level\.\$\{line\.level\}`\)/)
})
