// Part of `pnpm check:onboarding` (spec 104): which first-open steps the workspace asks.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { firstOpenSteps } from '../src/lib/onboarding/firstOpen.ts'

const newVault = {
  deviceNamed: false,
  contactCardAsked: false,
  ownContactNamed: false,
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
  assert.deepEqual(firstOpenSteps({ ...newVault, ownContactNamed: true }), [
    'device',
  ])
})

test('a device that has a name asks nothing, whatever else is missing', () => {
  assert.deepEqual(firstOpenSteps({ ...newVault, deviceNamed: true }), [])
  assert.deepEqual(
    firstOpenSteps({
      deviceNamed: true,
      contactCardAsked: false,
      ownContactNamed: false,
      deviceCount: 1,
    }),
    [],
  )
})

test('the device name cannot be skipped, the drawer cannot be dismissed', () => {
  const sheet = readFileSync(
    'src/components/onboarding/FirstOpenSheet.vue',
    'utf8',
  )
  assert.match(sheet, /:dismissible="false"/)
  assert.match(sheet, /data-testid="first-open-contact-skip"/)
  assert.doesNotMatch(sheet, /first-open-device-skip/)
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
  const sheet = readFileSync(
    'src/components/onboarding/FirstOpenSheet.vue',
    'utf8',
  )
  assert.match(sheet, /toast\.error\(`\$\{t\('errors\.deviceInfoFailed'\)\}/)
  assert.doesNotMatch(sheet, /loadFailed\.description/)
})
