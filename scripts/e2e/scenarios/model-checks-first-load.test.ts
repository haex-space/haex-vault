import assert from 'node:assert/strict'
import { invokeLong, unwrap, createAndUnlock } from '../lib/flows.ts'
import type { InvokeResult } from '../lib/platform/host.ts'
import { pinnedModelFile, QWEN3_0_6B } from '../lib/local-model.ts'
import { onDevice } from '../lib/platform/device-files.ts'
import { scenario } from '../lib/scenario.ts'
import { vaultFiles } from '../lib/vault-files.ts'

// Spec 113 (US1, quickstart steps 1 to 3): a local model that loads for the first time is checked before
// the chat may use it. Qwen3 0.6B is imported twice under two ids, so each id is a first load of its own.
//
// - First id: the checks run on the first activation, write a result, and do not run again on the next.
// - Second id: "Skip" ends the checks, the load goes on, and the check that was cut off has no result,
//   so the next activation asks it again.
//
// What a check finished is read from the vault's diagnostic log: one `model-check model=…` line each.

const SECOND_ID = 'e2e-model-checks-skip'

scenario('model-checks-first-load', { timeoutMs: 900_000 }, async (ctx) => {
  const model = QWEN3_0_6B
  const hostFile = await pinnedModelFile(model)
  const instance = await ctx.startInstance()
  const VAULT = 'e2e-model-checks'
  await createAndUnlock(instance, { name: VAULT })

  const checkLines = (id: string) =>
    (vaultFiles(instance.root).log(VAULT) ?? '')
      .split('\n')
      .filter((line) => line.includes(`model-check model=${id} `))
  const finishedChecks = (id: string) =>
    checkLines(id).filter((line) => line.includes(' check=tool_call '))

  const importAs = async (id: string) =>
    unwrap(
      'import_model_from_file',
      await invokeLong(
        instance,
        ctx.waitFor,
        'import_model_from_file',
        {
          args: {
            id,
            name: `${model.name} (${id})`,
            sourcePath: onDevice(hostFile, instance),
            tokenizerRepo: model.tokenizerRepo,
            contextWindow: 4096,
            filename: model.filename,
          },
        },
        240_000,
      ),
    )
  const activate = async (id: string) =>
    unwrap(
      'activate_local_model',
      await invokeLong(
        instance,
        ctx.waitFor,
        'activate_local_model',
        { modelId: id },
        400_000,
      ),
    )
  const deactivate = async () =>
    unwrap(
      'deactivate_local_model',
      await instance.invoke('deactivate_local_model'),
    )

  await importAs(model.id)
  await importAs(SECOND_ID)
  ctx.step('both models are imported')

  // 1. The first load asks the check and writes its result.
  await activate(model.id)
  const first = finishedChecks(model.id)
  assert.equal(first.length, 1, `one check line, got: ${first.join('\n')}`)
  assert.match(first[0], / status=(passed|failed|error) /)
  assert.match(first[0], / suite=\d+ support=\d+$/)
  ctx.step(`the first load checks the model: ${first[0]}`)

  // 2. A second load of the same, unchanged file does not ask again.
  await deactivate()
  await activate(model.id)
  assert.equal(
    finishedChecks(model.id).length,
    1,
    'the unchanged file was checked again',
  )
  ctx.step('the next load does not check again')

  // 3. "Skip" ends the checks of another first load; the load still finishes.
  await deactivate()
  const key = `skip-${Date.now()}`
  await instance.exec(
    `const [key, id] = arguments
    const answers = (window.__haexE2eAnswers ??= {})
    answers[key] = null
    window.__TAURI_INTERNALS__.invoke('activate_local_model', { modelId: id })
      .then((data) => (answers[key] = { ok: true, data }))
      .catch((error) => (answers[key] = { ok: false, error }))`,
    [key, SECOND_ID],
  )
  const startedAt = Date.now()
  let settledAt = 0
  await ctx.waitFor(
    'the load to finish after "Skip"',
    async () => {
      // Pressing "Skip" before the checks run is a no-op, so press it until the load is over.
      await instance.invoke('skip_model_checks')
      const answer = await instance.exec<InvokeResult | null>(
        'return window.__haexE2eAnswers?.[arguments[0]] ?? null',
        [key],
      )
      if (answer !== null) {
        settledAt = Date.now()
        unwrap('activate_local_model', answer)
      }
      return answer !== null
    },
    { timeoutMs: 400_000, intervalMs: 50 },
  )
  const ended = checkLines(SECOND_ID).filter((line) =>
    line.includes('ended=skipped'),
  )
  assert.equal(
    ended.length,
    1,
    `a run that ended as skipped; lines: ${checkLines(SECOND_ID).join('\n')}`,
  )
  assert.equal(
    finishedChecks(SECOND_ID).length,
    0,
    'a cut-off check has a result',
  )
  ctx.step(`"Skip" ended the checks; the load took ${settledAt - startedAt} ms`)

  // 4. The check that was cut off has no result, so the next load asks it again.
  await deactivate()
  await activate(SECOND_ID)
  assert.equal(
    finishedChecks(SECOND_ID).length,
    1,
    'the check was not asked again',
  )
  ctx.step('a skipped check is asked again on the next load')
})
