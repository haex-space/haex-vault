// `pnpm check:e2e-exclusions` (spec 043 FR-033b, SC-007): the scenarios that do not run on Android
// are listed with a reason, each final exclusion names its counter case, the share that runs is at
// least the minimum, and from stage 5 on nothing is left pending.
import assert from 'node:assert/strict'
import { readdirSync } from 'node:fs'
import { test } from 'node:test'
import {
  EXCLUSIONS,
  MINIMUM_COVERAGE,
  PENDING_ALLOWED,
} from './e2e/platform-exclusions.ts'
import { coverage, problems } from './lib/e2e-exclusion-rules.ts'

const scenarios = readdirSync('scripts/e2e/scenarios')
  .filter((file) => file.endsWith('.test.ts'))
  .map((file) => file.slice(0, -'.test.ts'.length))

test('the exclusion list follows the rules of FR-033b', () => {
  assert.deepEqual(problems(scenarios, EXCLUSIONS, PENDING_ALLOWED), [])
})

test('at least the minimum share of the desktop scenarios runs on Android', () => {
  const { runs, total, share } = coverage(scenarios, EXCLUSIONS)
  console.log(
    `android: ${runs} of ${total} desktop scenarios run (${Math.round(share * 100)} %), minimum ${MINIMUM_COVERAGE * 100} %`,
  )
  if (!PENDING_ALLOWED) assert.ok(share >= MINIMUM_COVERAGE)
})

test('the rules catch each kind of mistake', () => {
  const names = ['a', 'b', 'c']
  const excluded = (scenario: string, reason: string, counterCase = 'b') =>
    ({
      scenario,
      platform: 'android',
      kind: 'excluded',
      reason,
      counterCase,
    }) as const
  const pending = (scenario: string, stage: string) =>
    ({
      scenario,
      platform: 'android',
      kind: 'pending',
      stage,
      reason: 'later',
    }) as const
  const harnessLimited = (scenario: string, counterCase: string) =>
    ({
      scenario,
      platform: 'android',
      kind: 'harness-limited',
      reason: 'the runner cannot pass its local fixture to the app process',
      counterCase,
    }) as const
  assert.deepEqual(
    problems(names, [excluded('a', 'no shell (FR-016)')], true),
    [],
  )
  assert.match(
    problems(names, [excluded('z', 'x (FR-016)')], true).join(),
    /no scenario/,
  )
  assert.match(
    problems(names, [excluded('a', 'no reason given')], true).join(),
    /FR-006 or FR-016/,
  )
  assert.match(
    problems(names, [excluded('a', 'x (FR-016)', 'gone')], false).join(),
    /counter case gone/,
  )
  assert.deepEqual(problems(names, [harnessLimited('a', 'b')], false), [])
  assert.match(
    problems(names, [harnessLimited('a', 'gone')], false).join(),
    /counter case gone/,
  )
  assert.match(
    problems(names, [pending('a', '')], true).join(),
    /without a stage/,
  )
  assert.match(
    problems(names, [pending('a', '2')], false).join(),
    /still pending/,
  )
  assert.deepEqual(coverage(['a', 'b', 'android-x'], [pending('a', '2')]), {
    runs: 1,
    total: 2,
    share: 0.5,
  })
})
