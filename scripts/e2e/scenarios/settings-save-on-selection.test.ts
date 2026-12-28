import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock } from '../lib/flows.ts'
import type { InvokeResult } from '../lib/platform/host.ts'
import {
  KEY,
  clearAlias,
  openSettings,
  waitForLocation,
} from '../lib/settings.ts'

function data<T>(result: InvokeResult): T {
  if (!('ok' in result) || !result.ok) {
    throw new Error(`backend call failed: ${JSON.stringify(result)}`)
  }
  return result.data as T
}

// Spec 023-settings-app, quickstart S17 and S21 (FR-021, FR-024): every setting saves on selection,
// without a button — the device name on Enter or when the field is left (an empty name is not saved and
// the field says why), deny rules, autonomy mode and session restore at once. What applies to the
// vault is stored for the vault, not for this device.
scenario('settings-save-on-selection', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-settings-save' })
  await openSettings(instance)
  await instance.click('settings-row-general.about')
  await waitForLocation(instance, 'general.about')
  const vaultPref = async (key: string) =>
    data<string | null>(
      await instance.invoke('get_pref', {
        args: { scope: { kind: 'vault' }, key },
      }),
    )
  const alias = async () =>
    data<{ alias: string | null }>(await instance.invoke('current_device_info'))
      .alias

  const buttons = await instance.exec<number>(
    'return document.querySelectorAll(\'[data-testid="settings-title"] ~ * button[type="submit"], form button[type="submit"]\').length',
  )
  assert.equal(buttons, 0, 'the settings show a save button')

  const renamed = 'E2E Zweitgerät'
  await clearAlias(instance)
  await instance.type('settings-alias', renamed)
  await instance.type('settings-alias', KEY.enter)
  await ctx.waitFor(
    'the name to be saved',
    async () => (await alias()) === renamed,
  )
  assert.equal(
    await instance.exec<boolean>(
      'return document.querySelector(\'ul:has([data-testid="settings-alias"]) [role="status"]\') !== null',
    ),
    false,
    'the name shows a saved notice, but settings save silently',
  )
  await clearAlias(instance)
  await instance.type('settings-alias', KEY.enter)
  await instance.waitForDisplayed(
    '[data-testid="settings-alias"][aria-invalid="true"]',
  )
  assert.equal(await alias(), renamed, 'an empty name was saved')
  ctx.step('S17 name on Enter, empty name refused')

  await instance.click('settings-category-general')
  await instance.click('settings-row-general.basic')
  await waitForLocation(instance, 'general.basic')
  await instance.click('session-restore-switch')
  await ctx.waitFor(
    'session restore on for the vault',
    async () => (await vaultPref('wm.session_restore')) !== null,
  )
  ctx.step('session restore saved for the vault')

  const device = data<{ vaultDeviceUuid: string }>(
    await instance.invoke('current_device_info'),
  ).vaultDeviceUuid
  for (const key of ['wm.session_restore']) {
    const onDevice = data<string | null>(
      await instance.invoke('get_pref', {
        args: { scope: { kind: 'device', uuid: device }, key },
      }),
    )
    assert.equal(onDevice, null, `${key} was stored for this device`)
  }
  ctx.step('S21 vault settings are not stored per device')
})
