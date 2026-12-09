// What the scenario unit tests share: a scratch run directory, an environment and the dependencies a
// run needs, each overridable.
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { E2EEnv, RunDeps } from './scenario.ts'
import type { Instance } from './instance-types.ts'

export function withRunDir<T>(fn: (runDir: string) => Promise<T>): Promise<T> {
  const runDir = mkdtempSync(join(tmpdir(), 'e2e-scenario-'))
  return fn(runDir).finally(() =>
    rmSync(runDir, { recursive: true, force: true }),
  )
}

export function envFor(runDir: string, extra: Partial<E2EEnv> = {}): E2EEnv {
  return {
    runDir,
    app: '/app/haex',
    closeBehavior: 'exit',
    tools: {
      tauriDriver: '/t/tauri-driver',
      webKitWebDriver: '/t/WebKitWebDriver',
      xvfbRun: '/t/xvfb-run',
    },
    scenarioTimeoutMs: 60_000,
    timeScale: 1,
    marker: 'test-marker',
    keep: false,
    ...extra,
  }
}

export function depsFor(
  runDir: string,
  extra: Partial<RunDeps> = {},
  env: Partial<E2EEnv> = {},
): RunDeps {
  return {
    env: envFor(runDir, env),
    startInstance: async () =>
      ({ stop: async () => {} }) as unknown as Instance,
    ...extra,
  }
}
