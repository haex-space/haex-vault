// Part of `pnpm check:onboarding` (spec 127): which pages a person gets, and the count on them.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { onboardingPages, pagePosition } from '../src/lib/onboarding/pages.ts'

const beforeVault = {
  onboarding: true,
  hasPermissions: false,
  openSteps: null,
}

test('before a vault is open both names are counted', () => {
  assert.deepEqual(onboardingPages(beforeVault), [
    'welcome',
    'vault',
    'contact',
    'device',
    'finish',
  ])
})

test('a system with permissions to grant has a page for them', () => {
  assert.deepEqual(
    onboardingPages({ ...beforeVault, hasPermissions: true }).slice(0, 3),
    ['welcome', 'permissions', 'vault'],
  )
})

test('an open vault counts only the names it still asks', () => {
  assert.deepEqual(onboardingPages({ ...beforeVault, openSteps: ['device'] }), [
    'welcome',
    'vault',
    'device',
    'finish',
  ])
  assert.deepEqual(onboardingPages({ ...beforeVault, openSteps: [] }), [
    'welcome',
    'vault',
    'finish',
  ])
})

test('outside an onboarding only the open names are pages', () => {
  const facts = { onboarding: false, hasPermissions: true }
  assert.deepEqual(
    onboardingPages({ ...facts, openSteps: ['contact', 'device'] }),
    ['contact', 'device'],
  )
  assert.deepEqual(onboardingPages({ ...facts, openSteps: [] }), [])
})

test('the list made at vault open keeps contact after the name was saved or skipped', () => {
  const open = ['contact', 'device'] as const
  const pages = onboardingPages({
    onboarding: false,
    hasPermissions: false,
    openSteps: open,
  })
  assert.deepEqual(pagePosition(pages, 'contact'), { step: 1, total: 2 })
  // `useFirstOpen` drops the answered step; the list in hand does not follow it.
  assert.deepEqual(pagePosition(pages, 'device'), { step: 2, total: 2 })
  assert.equal(pagePosition(pages, 'finish'), null)
})
