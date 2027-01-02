import assert from 'node:assert/strict'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { returnFromSystemPage } from '../lib/return-to-app.ts'
import type { Instance } from '../lib/instance-types.ts'
import { scenario } from '../lib/scenario.ts'
import {
  openSettings,
  runAction,
  waitForLocation,
  wmSnapshot,
} from '../lib/settings.ts'

// Spec 127 US3 (quickstart, phone steps 3 and 4): the permissions page of the settings. A permission
// the system no longer asks for leads to the system's settings, and what changed there shows when
// the person comes back. The system's own question cannot be driven, so the refusal is given
// beforehand through the phone's controls, as after a second "Don't allow".

const CAMERA = 'android.permission.CAMERA'
const MICROPHONE = 'android.permission.RECORD_AUDIO'
const ROW = '[data-testid="permission-microphone"]'
const ACTION = '[data-testid="permission-microphone-action"]'

const stateOfRow = (instance: Instance) =>
  instance.exec<string | null>(
    `return document.querySelector(arguments[0])?.getAttribute('data-state') ?? null`,
    [ROW],
  )

scenario('android-permissions', { needs: { phone: true } }, async (ctx) => {
  const first = await ctx.startInstance({ withoutAllFiles: true })
  const phone = first.phone
  assert.ok(phone !== undefined, 'a phone has its controls')
  const { passphrase } = ctx.credentials()
  // The onboarding's page holds the same list, and going on needs no permission (US2).
  await first.click('[data-testid="onboarding-continue"]')
  await first.waitForDisplayed('[data-testid="permission-microphone"]')
  await first.waitForDisplayed('onboarding-allow-recommended')
  await first.click('[data-testid="onboarding-continue"]')
  await first.waitForDisplayed('onboarding-create')
  ctx.step('the onboarding lists the permissions and goes on without them')

  await createAndUnlock(first, { name: 'phone-permissions', passphrase })
  phone.refuseMicrophone()

  const rowIs = async (state: string) => {
    let seen: string | null = null
    try {
      await ctx.waitFor(
        `the microphone's row to be ${state}`,
        async () => (seen = await stateOfRow(first)) === state,
        { timeoutMs: 15_000 },
      )
    } catch (error) {
      throw new Error(`${(error as Error).message}; the row was ${seen}`, {
        cause: error,
      })
    }
  }

  await openSettings(first)
  await first.click('[data-testid="settings-row-general.permissions"]')
  await waitForLocation(first, 'general.permissions')
  await rowIs('undecided')
  const rows = await first.exec<string[]>(
    `return [...document.querySelectorAll('[data-testid^="permission-"][data-state]')]
       .map((row) => row.getAttribute('data-testid').slice('permission-'.length))`,
  )
  // The emulator's Android has no permission for the local network (that one needs Android 17).
  for (const listed of ['notifications', 'camera', 'allFiles', 'contacts'])
    assert.ok(rows.includes(listed), `the list holds ${rows.join(', ')}`)
  ctx.step('the page lists the permissions', rows.join(', '))

  // US4: the other devices may open this device's files by default, and this start lacks the
  // permission for all files, so the setting says so.
  const HINT = '[data-testid="permission-hint-deviceFiles"]'
  const openFederation = () =>
    runAction(first, 'wm.app.open', {
      appId: 'system.settings',
      at: '/federation',
    })
  await openFederation()
  await first.waitForDisplayed(HINT)
  await first.click('[data-testid="permission-hint-deviceFiles-open"]')
  await waitForLocation(first, 'general.permissions.for')
  await first.waitForDisplayed('[data-testid="permission-allFiles"]')
  await openFederation()
  await first.click('[data-testid="permission-hint-deviceFiles-dismiss"]')
  const hintGone = () =>
    first.exec<boolean>(
      `return document.querySelector(arguments[0]) === null`,
      [HINT],
    )
  await ctx.waitFor('the hint to go', hintGone, { timeoutMs: 15_000 })
  await runAction(first, 'wm.app.open', {
    appId: 'system.settings',
    at: '/general/permissions',
  })
  await waitForLocation(first, 'general.permissions')
  await openFederation()
  await first.waitForDisplayed('[data-testid="file-device-access-switch"]')
  // The hint renders only after its own two reads, which nothing else announces.
  await new Promise((resolve) => setTimeout(resolve, 3_000))
  assert.ok(await hintGone(), 'a dismissed hint stays away')
  ctx.step('a setting hints at its missing permission until dismissed')
  await runAction(first, 'wm.app.open', {
    appId: 'system.settings',
    at: '/general/permissions',
  })
  await waitForLocation(first, 'general.permissions')

  // Hidden and shown again the page stays mounted and nothing else says it came back.
  const windowId = (await wmSnapshot(first)).windows.find((window) =>
    window.tabs.some((tab) => tab.appId === 'system.settings'),
  )?.id
  assert.ok(windowId, 'the settings have a window')
  await runAction(first, 'wm.window.minimize', { windowId })
  phone.setPermission(CAMERA, true)
  await runAction(first, 'wm.window.focus', { windowId })
  await ctx.waitFor(
    "the camera's row to be granted",
    async () =>
      (await first.exec<string | null>(
        `return document.querySelector('[data-testid="permission-camera"]')?.getAttribute('data-state') ?? null`,
      )) === 'granted',
    { timeoutMs: 15_000 },
  )
  ctx.step('shown again, the page reads the states anew')

  await first.click(ACTION)
  await rowIs('denied')
  ctx.step('a permission the system no longer asks for is marked so')

  await first.click(ACTION)
  await ctx.waitFor(
    "the system's settings in front",
    () => Promise.resolve(phone.frontPackage() === 'com.android.settings'),
    { timeoutMs: 15_000 },
  )
  phone.setPermission(MICROPHONE, true)
  const way = await returnFromSystemPage(ctx, phone)
  await rowIs('granted')
  ctx.step('allowed in the system, the row says so on return', way)

  phone.home()
  phone.setPermission(MICROPHONE, false)
  await ctx.waitFor('the process to end', () => !first.alive(), {
    timeoutMs: 15_000,
    fixed: true,
  })
  await first.stop()
  const next = await ctx.startInstance({
    reusesRoot: first.root,
    withoutAllFiles: true,
  })
  await next.waitForDisplayed('landing-import')
  const answer = await next.invoke('system_permissions_list')
  const listed = unwrap<{ permission: string; state: string }[]>(
    'system_permissions_list',
    answer,
  )
  const microphone = listed.find((entry) => entry.permission === 'microphone')
  assert.ok(
    ['undecided', 'refused', 'denied'].includes(microphone?.state ?? ''),
    `the list says ${JSON.stringify(listed)}`,
  )
  ctx.step('a permission taken away shows after the restart', microphone?.state)
})
