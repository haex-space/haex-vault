// `pnpm check:provider-search` (spec 121 US5, US6): what the "Add provider" row offers, and the
// provider views as hits of the settings search and as locations an agent can open.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { addChoices } from '../src/lib/providers/addChoices.ts'
import {
  PROVIDER_LOCATION_ID,
  providerSearchEntries,
} from '../src/lib/providers/searchEntries.ts'
import { locationFor, locationPath } from '../src/lib/settings/registry.ts'
import { searchSettings } from '../src/lib/settings/search.ts'

const VENDORS = ['claude', 'codex', 'abacusai']

function germanT(): (key: string) => string {
  const tree: unknown = JSON.parse(
    readFileSync(
      new URL('../src/i18n/locales/de.json', import.meta.url),
      'utf8',
    ),
  )
  return (key) => {
    let node: unknown = tree
    for (const part of key.split('.')) {
      node = (node as Record<string, unknown> | undefined)?.[part]
    }
    if (typeof node !== 'string') throw new Error(`missing de key ${key}`)
    return node
  }
}

const t = germanT()
const extras = providerSearchEntries({
  vendors: VENDORS.map((key) => ({
    key,
    title: { claude: 'Claude Code', codex: 'Codex', abacusai: 'Abacus AI' }[
      key
    ]!,
    keywords: t(`settings.providers.search.vendor.${key}`),
  })),
  endpoints: [{ id: 'id-1', name: 'Schulserver' }],
  endpointKeywords: t('settings.providers.search.endpoint'),
})

test('"Add provider" offers the vendors that are not connected, then the endpoint (FR-025)', () => {
  assert.deepEqual(
    addChoices({ vendors: VENDORS, connected: (v) => v === 'codex' }),
    [
      { kind: 'vendor', vendor: 'claude' },
      { kind: 'vendor', vendor: 'abacusai' },
      { kind: 'endpoint' },
    ],
  )
})

test('with every vendor connected, or none listed, only the endpoint is offered', () => {
  assert.deepEqual(addChoices({ vendors: VENDORS, connected: () => true }), [
    { kind: 'endpoint' },
  ])
  assert.deepEqual(addChoices({ vendors: [], connected: () => false }), [
    { kind: 'endpoint' },
  ])
})

test('the search finds a provider by its name and opens its view (US6)', () => {
  const codex = searchSettings('codex', t, false, extras)[0]
  assert.equal(codex?.path, '/ai/providers/codex')
  assert.equal(codex?.label, 'Codex')
  assert.deepEqual(codex?.trail, ['KI', 'Anbieter'])
  assert.equal(codex?.location.id, PROVIDER_LOCATION_ID)

  const endpoint = searchSettings('schulserver', t, false, extras)[0]
  assert.equal(endpoint?.path, '/ai/providers/id-1')
  assert.equal(endpoint?.label, 'Schulserver')
})

test("the search finds a provider by the words of today's page and by the vendor's maker", () => {
  const paths = (query: string) =>
    searchSettings(query, t, false, extras).map((hit) => hit.path)
  assert.ok(paths('anthropic').includes('/ai/providers/claude'), 'maker')
  assert.ok(paths('chatgpt').includes('/ai/providers/codex'), 'maker')
  assert.ok(paths('ollama').includes('/ai/providers/id-1'), 'synonym')
})

test('without the providers the search is what the registry alone finds', () => {
  const paths = searchSettings('codex', t).map((hit) => hit.path)
  assert.ok(!paths.some((path) => path.startsWith('/ai/providers/')))
  assert.ok(
    paths.includes('/ai/providers'),
    'the providers page keeps the word',
  )
})

test('an agent can open a provider view: wm.app.open at the vendor key or the stored id (FR-026)', () => {
  for (const key of [...VENDORS, 'a-stored-id']) {
    const found = locationFor(`/ai/providers/${key}`)
    assert.equal(found?.location.id, PROVIDER_LOCATION_ID, key)
    assert.equal(found?.params.providerId, key, key)
  }
  assert.equal(
    locationPath(locationFor('/ai/providers/codex')!.location),
    '/ai/providers/:providerId',
  )
})
