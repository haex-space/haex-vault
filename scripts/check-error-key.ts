// Part of `pnpm check:onboarding`: the text a failed vault creation shows. A taken name once
// showed the generic "open failed" because the PascalCase kind did not match the camelCase key.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { errorKey } from '../src/lib/onboarding/errorKey.ts'

function texts(locale: string): Record<string, unknown> {
  const path = new URL(`../src/i18n/locales/${locale}.json`, import.meta.url)
  return (
    JSON.parse(readFileSync(path, 'utf8')) as {
      errors: Record<string, unknown>
    }
  ).errors
}

test('a PascalCase kind of the backend becomes its camelCase text key', () => {
  assert.equal(errorKey({ kind: 'NameConflict', name: 'test' }), 'nameConflict')
  assert.equal(
    errorKey({ kind: 'WeakPassphrase', reason: 'x' }),
    'weakPassphrase',
  )
  assert.equal(errorKey({ kind: 'VaultAlreadyActive' }), 'vaultAlreadyActive')
})

test('an error without a usable kind falls back to the generic text', () => {
  assert.equal(errorKey(undefined), 'openFailed')
  assert.equal(errorKey(null), 'openFailed')
  assert.equal(errorKey('boom'), 'openFailed')
  assert.equal(errorKey(new Error('boom')), 'openFailed')
  assert.equal(errorKey({ kind: '' }), 'openFailed')
  assert.equal(errorKey({ kind: 42 }), 'openFailed')
})

test('every kind that creating a vault can refuse with has a text in both languages', () => {
  for (const kind of [
    'NameConflict',
    'InvalidName',
    'WeakPassphrase',
    'VaultAlreadyActive',
  ]) {
    for (const locale of ['de', 'en']) {
      const key = errorKey({ kind })
      assert.equal(
        typeof texts(locale)[key],
        'string',
        `errors.${key} is missing in ${locale}.json (kind ${kind})`,
      )
    }
  }
})
