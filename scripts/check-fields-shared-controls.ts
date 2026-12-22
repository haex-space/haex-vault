// Part of `pnpm check:fields`. Issue #1336 (UI-4), `DESIGN.md` §4: radios, check boxes and file
// choices use the shared controls (`ShadcnRadioGroup*`, `ShadcnCheckbox`, a `UiButton` in front of
// a hidden file input), not the browser's raw ones.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

/** The raw `<input>` elements of `file`'s template, by type. */
function rawInputs(file: string): string[] {
  const markup = readFileSync(file, 'utf8')
    .split('<template>')
    .slice(1)
    .join('')
  return [...markup.matchAll(/<input\b[^>]*?type="([a-z]+)"[^>]*>/g)]
    .filter((match) => !/class="hidden"/.test(match[0]))
    .map((match) => match[1] ?? '')
}

test('the agent browser prompt uses the shared radio group and check box', () => {
  assert.deepEqual(
    rawInputs('src/components/agentBrowser/PromptDialog.vue'),
    [],
  )
})

test('the key file of a storage is chosen with a button, not a visible file input', () => {
  assert.deepEqual(
    rawInputs('src/components/settings/storage/CredentialsFields.vue'),
    [],
  )
})
