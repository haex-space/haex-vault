import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import { skipOutcome } from './scenario-rules.ts'
import type { Probes } from './scenario-rules.ts'
import { envFor } from './scenario.testlib.ts'

const nothingAnswers: Probes = {
  container: () => false,
  udisks: () => false,
  luks: () => false,
}

describe('skipOutcome', () => {
  it('skips a scenario whose environment is missing in an ordinary run', () => {
    assert.deepEqual(
      skipOutcome({ needs: { container: true } }, envFor('/r'), nothingAnswers),
      {
        status: 'skipped',
        skipReason: 'no container runtime (docker) answers here',
      },
    )
  })

  // #1336 TEST-1: CI installs docker, udisks2 and cryptsetup, so a scenario skipped for want of them
  // hides a broken runner instead of testing anything.
  it('fails a scenario whose environment is missing when the run requires it', () => {
    const env = envFor('/r', { requireEnvironment: true })
    for (const needs of [
      { container: true },
      { udisks: true },
      { luks: true },
    ]) {
      const outcome = skipOutcome({ needs }, env, nothingAnswers)
      assert.equal(outcome?.status, 'failed', JSON.stringify(needs))
      assert.match(outcome?.error ?? '', /E2E_REQUIRE_ENVIRONMENT/)
    }
  })

  it('still skips for the platform or the build when the run requires the environment', () => {
    const env = envFor('/r', { requireEnvironment: true })
    assert.equal(
      skipOutcome({ needs: { phone: true } }, env, nothingAnswers)?.status,
      'skipped',
    )
    assert.equal(
      skipOutcome({ needs: { closeBehavior: 'relaunch' } }, env, nothingAnswers)
        ?.status,
      'skipped',
    )
  })

  it('runs a scenario whose environment answers', () => {
    const everything: Probes = {
      container: () => true,
      udisks: () => true,
      luks: () => true,
    }
    assert.equal(
      skipOutcome(
        { needs: { container: true, udisks: true, luks: true } },
        envFor('/r', { requireEnvironment: true }),
        everything,
      ),
      undefined,
    )
  })
})
