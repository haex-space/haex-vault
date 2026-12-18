import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap } from '../lib/flows.ts'
import { themeHue } from '../lib/appearance.ts'
import { runAction } from '../lib/settings.ts'
import { vaultFiles } from '../lib/vault-files.ts'

const RUN_TIMEOUT_MS = 180_000

type Status = {
  declaredAtMs: number | null
  eligibility: { kind: string }
}
type Run = { runId: string; state: string }

// Spec 111 T044 (US6, SC-010): a vault declared on one device of a group of two, a run on that device;
// the second device holds no result, no log line and no declaration of it, and the vault still syncs.
scenario('selftest-two-devices', { timeoutMs: 420_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop', 'phone'] } })
  const laptop = group.device('anna/laptop').page
  const phone = group.device('anna/phone').page
  const vault = group.users.get('anna')!.vaultName

  unwrap(
    'extension_dev_mode_set',
    await laptop.invoke('extension_dev_mode_set', { enabled: true }),
  )
  unwrap('selftest_declare', await laptop.invoke('selftest_declare'))
  const { runId } = unwrap<{ runId: string }>(
    'selftest_start',
    await laptop.invoke('selftest_start', { suites: ['platform'] }),
  )
  await ctx.waitFor(
    'the run on the laptop to end',
    async () =>
      unwrap<Run[]>('selftest_runs', await laptop.invoke('selftest_runs')).some(
        (run) => run.runId === runId && run.state !== 'running',
      ),
    { timeoutMs: RUN_TIMEOUT_MS, fixed: true },
  )
  ctx.step('the run on the laptop ended')

  // The vault still syncs after the run: a change of the laptop reaches the phone. Changes of one
  // origin arrive in order, so what the run could have sent has arrived with it.
  const set = await runAction(laptop, 'settings.appearance.set', {
    primary: { preset: 'violet' },
  })
  assert.ok(set.ok, JSON.stringify(set))
  await ctx.waitFor(
    'the change after the run to reach the phone',
    async () => (await themeHue(phone, '--primary')) === 300,
    { timeoutMs: 60_000, fixed: true },
  )
  ctx.step('the vault still syncs after the run')

  assert.deepEqual(
    unwrap<Run[]>('selftest_runs', await phone.invoke('selftest_runs')),
    [],
    'the phone holds no result of the run',
  )
  const status = unwrap<Status>(
    'selftest_status',
    await phone.invoke('selftest_status'),
  )
  assert.equal(status.declaredAtMs, null, 'the phone holds no declaration')
  assert.notEqual(
    status.eligibility.kind,
    'declared',
    'the phone is not a test vault',
  )
  const log = vaultFiles(phone.root).log(vault) ?? ''
  assert.ok(!log.includes(runId), 'the phone holds no log line of the run')
  ctx.step('the phone holds nothing of the run')
})
