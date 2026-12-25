// The shell around a scenario: its context (an isolated instance on request, a timeline, waits), its
// deadline, its teardown and its result file. `runScenario` holds the logic and takes what it needs from
// outside; `scenario` registers it with Node's test runner.
import { test } from 'node:test'
import { randomBytes } from 'node:crypto'
import { mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { removeRoot, removeRootSettled } from './instance.ts'
import type { Instance } from './instance-types.ts'
import { startBlossomServer } from './blossom.ts'
import { startNostrRelay } from './nostr-relay.ts'
import { startProvider } from './provider.ts'
import type { Provider } from './provider.ts'
import { readPageState, summarizePageState } from './page-state.ts'
import { createGroup, maxDevicesFrom } from './group.ts'
import type { CaptureDevice } from './group.ts'
import { startIrohRelay } from './iroh-relay.ts'
import type { IrohRelay } from './iroh-relay.ts'
import { runDepsFor } from './scenario-deps.ts'
import { readEnv } from './scenario-env.ts'
import {
  DEADLINE_MARGIN_MS,
  ScenarioDeadlineError,
  WAIT_PAGE_LIMIT_MS,
  WaitTimeoutError,
  describeObserved,
  failedStepFor,
} from './scenario-failure.ts'
import {
  effectiveTimeoutMs,
  registerName,
  skipOutcome,
} from './scenario-rules.ts'
import { keepFirstMaterial, retriesUsed, withRetry } from './scenario-retry.ts'
import type {
  E2EEnv,
  RunDeps,
  ScenarioContext,
  ScenarioOptions,
  ScenarioResult,
  Step,
  WaitOptions,
} from './scenario-types.ts'

export type {
  CloseBehavior,
  E2EEnv,
  FailureInfo,
  RunDeps,
  ScenarioContext,
  ScenarioOptions,
  ScenarioResult,
  ScenarioStatus,
  StartInstanceRequest,
  Step,
  WaitOptions,
} from './scenario-types.ts'

const sleep = (ms: number) =>
  new Promise<void>((resolve) => setTimeout(resolve, ms))

function writeResult(env: E2EEnv, result: ScenarioResult) {
  mkdirSync(join(env.runDir, 'results'), { recursive: true })
  writeFileSync(
    join(env.runDir, 'results', `${result.name}.json`),
    JSON.stringify(result, null, 2),
  )
}

export async function runScenario(
  name: string,
  options: ScenarioOptions,
  body: (ctx: ScenarioContext) => Promise<void>,
  deps: RunDeps,
): Promise<ScenarioResult> {
  const { env } = deps
  const startedAt = performance.now()
  const steps: Step[] = []
  const finish = (
    result: Omit<ScenarioResult, 'name' | 'durationMs' | 'steps'>,
  ): ScenarioResult => {
    const full: ScenarioResult = {
      name,
      durationMs: Math.round(performance.now() - startedAt),
      steps,
      ...result,
    }
    writeResult(env, full)
    return full
  }

  const skipped = skipOutcome(options, env)
  if (skipped !== undefined) return finish(skipped)

  const controller = new AbortController()
  const teardowns: Array<() => Promise<void> | void> = []
  const instances: Instance[] = []
  const providers: Provider[] = []
  const deviceLists: Array<() => CaptureDevice[]> = []
  let pendingStep: string | undefined
  let instanceCount = 0

  const step = (stepName: string, detail?: string, device?: string) => {
    const entry: Step = {
      name: stepName,
      atMs: Math.round(performance.now() - startedAt),
      at: new Date().toISOString(),
    }
    if (detail !== undefined) entry.detail = detail
    if (device !== undefined) entry.device = device
    steps.push(entry)
  }
  const scaled = (ms: number) => Math.round(ms * env.timeScale)

  /** When the scenario's own deadline ends it; a wait's diagnostics must not outlast it. */
  let deadlineAt = Number.POSITIVE_INFINITY

  /**
   * What the end of a wait adds to its message, so the failure names its cause without a second run:
   * what the wait itself says it saw (`observe`), and where each page stood (every live instance's,
   * and each device's of a group, a stopped one as "not running"). Never throws and never takes
   * long: each part has a time limit, and none may reach the scenario's deadline, or the deadline
   * would replace the wait's own message.
   */
  const whatTheWaitSaw = async (
    observe: WaitOptions['observe'],
  ): Promise<string> => {
    const budgetMs = Math.min(
      WAIT_PAGE_LIMIT_MS,
      deadlineAt - performance.now() - DEADLINE_MARGIN_MS,
    )
    if (budgetMs <= 0) {
      return '\n  diagnostics skipped: the scenario deadline is too near'
    }
    const safely = async (
      label: string,
      read: () => Promise<string>,
    ): Promise<string> => {
      let timer: ReturnType<typeof setTimeout> | undefined
      try {
        const answer = await Promise.race([
          read(),
          new Promise<never>((_, reject) => {
            timer = setTimeout(
              () => reject(new Error(`no answer within ${budgetMs} ms`)),
              budgetMs,
            )
          }),
        ])
        return `${label}: ${answer}`
      } catch (error) {
        return `${label}: not available (${error instanceof Error ? error.message : String(error)})`
      } finally {
        clearTimeout(timer)
      }
    }
    const lines: Array<Promise<string>> = []
    if (observe !== undefined) {
      lines.push(
        safely('observed', async () => describeObserved(await observe())),
      )
    }
    const live = instances.filter((candidate) => candidate.alive())
    for (const instance of live) {
      const label =
        live.length === 1
          ? 'page'
          : `instance ${instances.indexOf(instance) + 1} page`
      lines.push(
        safely(label, async () =>
          summarizePageState(await readPageState(instance, budgetMs)),
        ),
      )
    }
    for (const device of deviceLists.flatMap((list) => list())) {
      if (device.pageState === undefined) continue
      if (!device.alive()) {
        lines.push(Promise.resolve(`${device.folder} page: not running`))
        continue
      }
      const read = device.pageState.bind(device)
      lines.push(
        safely(`${device.folder} page`, async () =>
          summarizePageState(await read(budgetMs)),
        ),
      )
    }
    const found = await Promise.all(lines)
    return found.length === 0 ? '' : `\n  ${found.join('\n  ')}`
  }

  const ctx: ScenarioContext = {
    app: { path: env.app, closeBehavior: env.closeBehavior },
    name,
    signal: controller.signal,
    step,
    onTeardown: (action) => void teardowns.push(action),
    credentials: () => ({
      passphrase: randomBytes(18).toString('base64url'),
      providerKey: randomBytes(18).toString('base64url'),
    }),
    async waitFor(description, predicate, waitOptions = {}) {
      const limit =
        waitOptions.fixed === true
          ? (waitOptions.timeoutMs ?? 10_000)
          : scaled(waitOptions.timeoutMs ?? 10_000)
      // Keep a 50 ms minimum so callers cannot flood the app with polls, and honor longer
      // intervals for slow work such as loading a local model.
      const interval = Math.max(waitOptions.intervalMs ?? 50, 50)
      const end = performance.now() + limit
      for (;;) {
        if (controller.signal.aborted) {
          throw new WaitTimeoutError(
            `stopped while waiting for ${description}`,
            description,
          )
        }
        const observed = await predicate()
        if (observed) return observed
        if (performance.now() >= end) {
          throw new WaitTimeoutError(
            `timed out after ${limit} ms waiting for ${description} (last observed: ${describeObserved(observed)})` +
              (await whatTheWaitSaw(waitOptions.observe)),
            description,
          )
        }
        await sleep(interval)
      }
    },
    async startInstance(instanceOptions = {}) {
      instanceCount += 1
      const root =
        instanceOptions.reusesRoot ??
        join(env.runDir, 'instances', `${name}-${instanceCount}`)
      pendingStep = 'instance-ready'
      try {
        const instance = await deps.startInstance({
          scenario: name,
          root,
          logFile: join(env.runDir, name, 'driver.log'),
          colorScheme: instanceOptions.colorScheme,
          reuse: instanceOptions.reusesRoot !== undefined,
          env,
          step,
          framebufferDir: instanceOptions.framebufferDir,
          phoneScreen: instanceOptions.phoneScreen,
          withoutAllFiles: instanceOptions.withoutAllFiles,
          signal: controller.signal,
        })
        // Reached when the start ignored the signal (the Android one does): no teardown sees it, so stop it here.
        if (controller.signal.aborted) {
          await instance.stop()
          throw new Error('the scenario ended while the instance started')
        }
        instances.push(instance)
        // The root is removed with the scenario, not when the instance stops, so a fresh instance can reuse it.
        teardowns.push(async () => {
          await instance.stop()
          await removeRootSettled(root)
        })
        step('instance-ready')
        return instance
      } catch (error) {
        removeRoot(root)
        throw error
      } finally {
        pendingStep = undefined
      }
    },
    async nostrRelay() {
      const relay = await startNostrRelay({
        logFile: join(env.runDir, name, 'nostr-relay.log'),
      })
      teardowns.push(() => relay.stop())
      return relay
    },
    async blossomServer() {
      const server = await startBlossomServer({
        logFile: join(env.runDir, name, 'blossom.log'),
      })
      teardowns.push(() => server.stop())
      return server
    },
    async group(spec) {
      if (deps.createHost === undefined) {
        throw new Error(
          'this run has no driver layer, so it cannot make a group',
        )
      }
      // A phone sits behind the emulator's network: the devices reach each other through a local
      // iroh relay (spec 043). So do vaults of different users, which a scenario asks for (spec 057).
      const phoneHost = deps.createPhoneHost?.({ scenario: name, env })
      let irohRelay: IrohRelay | undefined
      if (phoneHost !== undefined || spec.irohRelay === true) {
        const started = await startIrohRelay({
          logFile: join(env.runDir, name, 'iroh-relay.log'),
        })
        teardowns.push(() => started.stop())
        irohRelay = started
      }
      return createGroup(
        {
          host: deps.createHost({
            scenario: name,
            env,
            signal: controller.signal,
          }),
          phoneHost,
          irohRelay,
          irohRelays: irohRelay === undefined ? undefined : [irohRelay.url],
          relay: await ctx.nostrRelay(),
          credentials: ctx.credentials,
          onTeardown: ctx.onTeardown,
          keep: env.keep,
          maxDevices: maxDevicesFrom(process.env),
          waitFor: ctx.waitFor,
          step,
          captureWith: (devices) => void deviceLists.push(devices),
        },
        spec,
      )
    },
    async provider(behavior, options) {
      const started = await startProvider(behavior, options)
      providers.push(started)
      teardowns.push(() => started.close())
      return started
    },
  }

  const limit = effectiveTimeoutMs(options, env)
  let failure: unknown
  let timer: NodeJS.Timeout | undefined
  deadlineAt = performance.now() + limit
  const deadline = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      controller.abort()
      reject(
        new ScenarioDeadlineError(
          `scenario ${name} reached its deadline of ${limit} ms`,
        ),
      )
    }, limit)
  })
  try {
    await Promise.race([body(ctx), deadline])
  } catch (error) {
    failure = error
  } finally {
    clearTimeout(timer)
  }

  if (failure !== undefined && deps.onFailure !== undefined) {
    const failedStep = failedStepFor(failure, steps, pendingStep)
    try {
      await deps.onFailure({
        scenario: name,
        env,
        error: failure,
        steps,
        instances,
        providers,
        devices: deviceLists.flatMap((list) => list()),
        failedStep,
        deadlineMs:
          failure instanceof ScenarioDeadlineError ? limit : undefined,
      })
    } catch {
      // Diagnostics must never hide the failure they describe.
    }
  }

  const teardownErrors: string[] = []
  for (const action of teardowns.reverse()) {
    try {
      await action()
    } catch (error) {
      teardownErrors.push((error as Error).message)
    }
  }

  if (failure !== undefined) {
    const failedStep = failedStepFor(failure, steps, pendingStep)
    const message = failure instanceof Error ? failure.message : String(failure)
    return finish({
      status: 'failed',
      // A teardown that failed too is part of the picture (it can leave the device to the next one).
      error:
        teardownErrors.length > 0
          ? `${message}\nteardown failed: ${teardownErrors.join('; ')}`
          : message,
      failedStep,
      material: join(env.runDir, name),
    })
  }
  if (teardownErrors.length > 0) {
    const teardownFailure = new Error(
      `teardown failed: ${teardownErrors.join('; ')}`,
    )
    const failedStep = failedStepFor(teardownFailure, steps)
    if (deps.onFailure !== undefined) {
      try {
        await deps.onFailure({
          scenario: name,
          env,
          error: teardownFailure,
          steps,
          instances,
          providers,
          devices: deviceLists.flatMap((list) => list()),
          failedStep,
        })
      } catch {
        // Diagnostics must never hide the failure they describe.
      }
    }
    return finish({
      status: 'failed',
      error: teardownFailure.message,
      failedStep,
      material: join(env.runDir, name),
    })
  }
  // Nothing to show for a pass: the material (the instance's own continuous driver.log, and anything a
  // failure would have added) is removed unless the maintainer asked to keep it too (contracts/report.md).
  if (!env.keep)
    rmSync(join(env.runDir, name), { recursive: true, force: true })
  return finish({ status: 'passed' })
}

/** Declare a scenario. The name is the file's base name; the command checks that they agree. */
export function scenario(
  name: string,
  options: ScenarioOptions,
  body: (ctx: ScenarioContext) => Promise<void>,
): void {
  registerName(name)
  test(name, async (t) => {
    const env = readEnv()
    const deps = runDepsFor(env)
    const run = () => runScenario(name, options, body, deps)
    // A failed scenario runs once more (`scenario-retry.ts`); the report names the first error.
    const result = await withRetry(
      run,
      (retried) => writeResult(env, retried),
      {
        used: () => retriesUsed(env.runDir),
        beforeRetry: () => keepFirstMaterial(env.runDir, name),
      },
    )
    if (result.status === 'skipped') t.skip(result.skipReason)
    if (result.status === 'failed') throw new Error(result.error)
  })
}
