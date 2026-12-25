// `pnpm check:selftest` (spec 111 T018): the banner that names a test vault. Which vaults get one,
// that it is mounted for every window of an open vault, and that its texts exist in both languages.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { bannerOf } from '../src/lib/selftest.ts'
import type { SelfTestStatus } from '../src/types/bindings/SelfTestStatus.ts'

function status(overrides: Partial<SelfTestStatus>): SelfTestStatus {
  return {
    developerMode: false,
    eligibility: { kind: 'refused', reason: 'developerModeOff' },
    declaredAtMs: null,
    referenceDevice: false,
    published: false,
    activeRun: null,
    testExtensions: [],
    ...overrides,
  }
}

test('an ordinary vault has no banner, whatever developer mode says', () => {
  assert.equal(bannerOf(status({})), null)
  assert.equal(bannerOf(status({ developerMode: true })), null)
})

test('the published vault and a declared vault each have their banner', () => {
  assert.equal(bannerOf(status({ published: true })), 'published')
  assert.equal(bannerOf(status({ declaredAtMs: 1 })), 'declared')
})

test('the banner shows with developer mode off: a test vault is named wherever it is open', () => {
  assert.equal(
    bannerOf(status({ developerMode: false, declaredAtMs: 5 })),
    'declared',
  )
})

test('the published vault wins when a copy of it also carries a declaration', () => {
  assert.equal(
    bannerOf(status({ published: true, declaredAtMs: 5 })),
    'published',
  )
})

test('the app mounts the banner for the pages of an open vault', () => {
  const app = readFileSync(new URL('../src/app.vue', import.meta.url), 'utf8')
  assert.match(app, /<SettingsDeveloperTestVaultBanner\b/)
  assert.match(app, /route\.params\.instance/)
})

test('the banner has a test id, no raw HTML, and texts in both languages', () => {
  const banner = readFileSync(
    new URL(
      '../src/components/settings/developer/TestVaultBanner.vue',
      import.meta.url,
    ),
    'utf8',
  )
  assert.match(banner, /data-testid="test-vault-banner"/)
  assert.ok(!banner.includes('v-html'))
  for (const language of ['en', 'de']) {
    const texts = JSON.parse(
      readFileSync(
        new URL(`../src/i18n/locales/${language}.json`, import.meta.url),
        'utf8',
      ),
    )
    for (const key of ['published', 'declared']) {
      assert.equal(
        typeof texts.settings.selfTest.banner[key],
        'string',
        `${language}: settings.selfTest.banner.${key}`,
      )
    }
  }
})
