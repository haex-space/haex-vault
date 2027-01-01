// A window that shows password data counts until it has left the screen (spec 126 FR-017).
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { effectScope, nextTick, ref } from 'vue'
import {
  LEAVE_MS,
  passwordDataShown,
  useShowsPasswordData,
} from '../src/composables/usePasswordDataShown.ts'

const left = () => new Promise((done) => setTimeout(done, LEAVE_MS + 50))

test('a window counts while it shows data and until it has left', async () => {
  const open = ref(false)
  const scope = effectScope()
  scope.run(() => useShowsPasswordData(() => open.value))
  assert.equal(passwordDataShown.value, false)

  open.value = true
  await nextTick()
  assert.equal(passwordDataShown.value, true)

  open.value = false
  await nextTick()
  assert.equal(passwordDataShown.value, true, 'still sliding out')
  await left()
  assert.equal(passwordDataShown.value, false)

  open.value = true
  await nextTick()
  scope.stop()
  await left()
  assert.equal(passwordDataShown.value, false, 'gone with its component')
})

test('every component that names entries or tags says so', () => {
  for (const file of [
    'agentBrowser/PromptDialog',
    'browserBridge/PresenceDialog',
    'browserBridge/GrantFields',
    'browserBridge/WriteAccessDialog',
    'agents/PasswordRightsFields',
    'settings/storage/CredentialsEntryPicker',
    'settings/storage/CredentialsLinkedEntry',
    'files/DriveUnlockDialog',
    'settings/extensions/MarketplaceForm',
  ]) {
    const source = readFileSync(`src/components/${file}.vue`, 'utf8')
    assert.match(source, /useShowsPasswordData\(/, file)
  }
  assert.match(
    readFileSync('src/components/desktop/SessionBar.vue', 'utf8'),
    /passwordDataShown\.value/,
  )
})
