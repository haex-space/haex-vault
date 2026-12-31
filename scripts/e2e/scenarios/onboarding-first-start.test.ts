import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap, waitForPath } from '../lib/flows.ts'
import type { Instance } from '../lib/instance-types.ts'
import { choose } from '../lib/settings.ts'

const shownPage = (instance: Instance) =>
  instance.exec<string>(
    `const page = document.querySelector('[data-testid="onboarding-page"]')
     const progress = document.querySelector('[data-testid="onboarding-progress"] p')
     return (page?.dataset.page ?? 'none') + ' | ' + (progress?.textContent.trim() ?? '')`,
  )

// Spec 127 US1 and US2: from the first start through every page into the vault, and the quiet way to
// the start page for a person who has a vault elsewhere. Only a phone has the permissions page.
scenario('onboarding-first-start', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  const phone = instance.phone !== undefined
  const total = phone ? 6 : 5
  const step = (number: number) =>
    `Schritt ${number + (phone ? 1 : 0)} von ${total}`
  const toVault = async (on: Instance) => {
    await on.click('onboarding-continue')
    if (phone) await on.click('[data-testid="onboarding-continue"]')
    await on.waitForDisplayed('onboarding-create')
  }
  const { passphrase } = ctx.credentials()
  const at = async (expected: string) => {
    let seen = ''
    try {
      await ctx.waitFor(
        `the page "${expected}"`,
        async () => (seen = await shownPage(instance)) === expected,
      )
    } catch (error) {
      throw new Error(`${(error as Error).message}; seen "${seen}"`, {
        cause: error,
      })
    }
  }

  await instance.waitForDisplayed('onboarding-language', 30_000)
  await choose(instance, 'onboarding-language', 'de')
  await at(`welcome | Schritt 1 von ${total}`)
  await choose(instance, 'onboarding-color-scheme', 'dark')
  if (instance.phone) {
    const listOpen = () =>
      instance.exec<boolean>(
        `return document.querySelector('[role="listbox"]') !== null`,
      )
    await instance.click('onboarding-language')
    await ctx.waitFor('the language list', listOpen)
    instance.phone.back()
    await ctx.waitFor('back to close the list', async () => !(await listOpen()))
    await at(`welcome | Schritt 1 von ${total}`)
    ctx.step('back closes an open list and stays in the app')
  }
  await toVault(instance)
  await at(`vault | ${step(2)}`)
  await instance.click('onboarding-back')
  if (phone) await instance.click('onboarding-back')
  await at(`welcome | Schritt 1 von ${total}`)
  await toVault(instance)
  ctx.step('welcome, then the vault, and back again')

  await instance.type('#create-name', 'e2e-onboarding')
  await instance.type('#create-passphrase', passphrase)
  await instance.type('#create-passphrase-confirm', passphrase)
  await instance.click('onboarding-create')
  await waitForPath(instance, '/workspace/', 30_000)
  await at(`contact | ${step(3)}`)
  await instance.click('first-open-contact-skip')
  await at(`device | ${step(4)}`)
  await instance.click('first-open-device-save')
  await at(`finish | ${step(5)}`)
  ctx.step('the names and the last page follow the new vault')

  for (const [key, value] of [
    ['general.language', 'de'],
    ['appearance.color_scheme', 'dark'],
  ] as const) {
    const stored = unwrap<string | null>(
      'get_pref',
      await instance.invoke('get_pref', {
        args: { scope: { kind: 'vault' }, key },
      }),
    )
    assert.equal(stored, value, `the new vault stores ${key}`)
  }
  await instance.click('onboarding-finish')
  await ctx.waitFor('the pages to leave', () =>
    instance.exec<boolean>(
      `return document.querySelector('[data-testid="onboarding-page"]') === null`,
    ),
  )
  assert.equal(
    unwrap('onboarding_due', await instance.invoke('onboarding_due')),
    false,
  )
  ctx.step('the vault is open and the onboarding is done')

  const other = await ctx.startInstance()
  await other.waitForDisplayed('onboarding-continue', 30_000)
  await toVault(other)
  await other.click('onboarding-other-device')
  await other.waitForDisplayed('landing-link')
  assert.equal(
    unwrap('onboarding_due', await other.invoke('onboarding_due')),
    false,
  )
  ctx.step('the way to the start page leaves the onboarding for good')
})
