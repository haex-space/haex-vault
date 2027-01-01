// Part of `pnpm check:onboarding` (spec 104): which first-open steps the workspace asks.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { firstOpenSteps } from '../src/lib/onboarding/firstOpen.ts'

const newVault = {
  deviceNamed: false,
  contactCardAsked: false,
  deviceCount: 1,
}

test('the very first open of a vault asks the contact card, then the device name', () => {
  assert.deepEqual(firstOpenSteps(newVault), ['contact', 'device'])
})

test('a new device in a vault asks its name only, never the contact card again', () => {
  assert.deepEqual(firstOpenSteps({ ...newVault, deviceCount: 2 }), ['device'])
  assert.deepEqual(firstOpenSteps({ ...newVault, contactCardAsked: true }), [
    'device',
  ])
})

test('a device that has a name asks nothing, whatever else is missing', () => {
  assert.deepEqual(firstOpenSteps({ ...newVault, deviceNamed: true }), [])
  assert.deepEqual(
    firstOpenSteps({
      deviceNamed: true,
      contactCardAsked: false,
      deviceCount: 1,
    }),
    [],
  )
})

const pagesSource = () =>
  readFileSync('src/components/onboarding/FirstOpenPages.vue', 'utf8')

test('the device name cannot be skipped, the pages cannot be left', () => {
  const pages = pagesSource()
  assert.match(pages, /data-testid="first-open-contact-skip"/)
  // A second way belongs to the contact page and the last one; the device page has its main button
  // only.
  assert.match(
    pages,
    /<template v-if="step === 'contact' \|\| step === 'finish'" #second>/,
  )
  assert.doesNotMatch(pages, /first-open-device-skip|UiDrawerModal|@back=/)
})

test('the workspace takes no input while a page lies over it', () => {
  const workspace = readFileSync('src/pages/workspace/[instance].vue', 'utf8')
  assert.match(workspace, /v-model:covering="firstOpenCovers"/)
  assert.match(workspace, /:inert="firstOpenCovers \|\| undefined"/)
})

test('the wizard of spec 002 is gone: no route, no middleware, no wizard steps', () => {
  for (const gone of [
    'src/pages/onboarding/[instance].vue',
    'src/middleware/onboarded.ts',
    'src/components/onboarding/AliasStep.vue',
    'src/components/onboarding/VoiceStep.vue',
  ]) {
    assert.throws(() => readFileSync(gone), { code: 'ENOENT' }, gone)
  }
})

test('a first open whose device information cannot be read says why only in its toast', () => {
  const pages = pagesSource()
  assert.match(pages, /toast\.error\(`\$\{t\('errors\.deviceInfoFailed'\)\}/)
  assert.doesNotMatch(pages, /loadFailed\.description/)
})
