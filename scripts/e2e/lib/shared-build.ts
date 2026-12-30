// A run in the shared cargo target: build under the build lock, copy what the scenarios start into
// the run directory, free the lock, then test the copies. Without the copy a build in another
// worktree replaces the application in the middle of the run. Other targets are left as they are.
import { copyFileSync, mkdirSync, readdirSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { acquireBuildLock, refreshPathCrates } from '../../lib/buildLock.ts'
import type { BuildLock } from '../../lib/buildLock.ts'
import { BUILT_VARIABLE as BLOSSOM } from './blossom.ts'
import { BUILT_VARIABLE as BRIDGE_CLIENT } from './browser-bridge.ts'
import { targetDirectory } from './build.ts'
import type { ApplicationInfo } from './build.ts'
import { BUILT_VARIABLE as NOSTR_RELAY } from './nostr-relay.ts'
import { spawnMarked } from './processes.ts'

const HELPERS = {
  e2e_nostr_relay: NOSTR_RELAY,
  e2e_blossom: BLOSSOM,
  e2e_bridge_client: BRIDGE_CLIENT,
}

export interface Staged {
  /** The application the scenarios start. */
  appPath: string
  /** Where the helper binaries are, for the scenarios. */
  env: Record<string, string>
  /** Removes the copies. */
  dispose(): void
}

export function usesSharedTarget(target: string): boolean {
  return /[\\/]\.worktrees[\\/]\.targets[\\/]shared$/.test(target)
}

type LockOptions = { signal?: AbortSignal }

export interface StageOptions {
  repoRoot: string
  env: NodeJS.ProcessEnv
  app: Pick<ApplicationInfo, 'path' | 'source'>
  runDir: string
  marker: string
  /** Builds the application; not called when one was given. */
  build(): Promise<void>
  lock?: (label: string, options: LockOptions) => Promise<BuildLock>
  /** Ctrl-C: ends the wait for the lock. */
  signal?: AbortSignal
  buildHelpers?: (logFile: string) => Promise<void>
}

export async function stageSharedBuild(options: StageOptions): Promise<Staged> {
  const target = targetDirectory(options.repoRoot, options.env)
  const build = async () => {
    if (options.app.source === 'built') await options.build()
  }
  if (!usesSharedTarget(target)) {
    await build()
    return { appPath: options.app.path, env: {}, dispose: () => {} }
  }
  const lock = await (options.lock ?? acquireBuildLock)(
    `${options.repoRoot}: test:e2e`,
    { signal: options.signal },
  )
  try {
    options.signal?.throwIfAborted()
    refreshPathCrates(options.repoRoot)
    await build()
    await (options.buildHelpers ?? ((log) => buildHelpers(options, log)))(
      join(options.runDir, 'helpers-build.log'),
    )
    // A folder named `debug`: the path tells how the application behaves on close (`build.ts`).
    const copies = join(options.runDir, 'debug')
    mkdirSync(copies, { recursive: true })
    const debug = join(target, 'debug')
    // The speech libraries that lie next to the application, also when one was given.
    const beside = dirname(options.app.path)
    for (const file of readdirSync(beside)) {
      if (file.includes('.so'))
        copyFileSync(join(beside, file), join(copies, file))
    }
    const appPath = join(copies, 'haex')
    copyFileSync(options.app.path, appPath)
    const env: Record<string, string> = {}
    for (const [binary, variable] of Object.entries(HELPERS)) {
      env[variable] = join(copies, binary)
      copyFileSync(join(debug, binary), env[variable])
    }
    return {
      appPath,
      env,
      dispose: () => rmSync(copies, { recursive: true, force: true }),
    }
  } finally {
    await lock.release()
  }
}

async function buildHelpers(
  options: StageOptions,
  logFile: string,
): Promise<void> {
  const { child, closed } = spawnMarked(
    'cargo',
    [
      'build',
      '--manifest-path',
      join(options.repoRoot, 'src-tauri', 'Cargo.toml'),
      '--features',
      'e2e',
      ...Object.keys(HELPERS).flatMap((binary) => ['--bin', binary]),
    ],
    {
      env: { ...options.env, HAEX_E2E_RUN: options.marker },
      logFile,
      cwd: options.repoRoot,
    },
  )
  const code = await new Promise<number | null>((done) => {
    // Without cargo there is no exit, only this error.
    child.once('error', () => done(127))
    child.once('exit', (exitCode) => done(exitCode))
  })
  await closed
  if (code !== 0)
    throw new Error(
      `building the test helpers failed with exit status ${code}; see ${logFile}`,
    )
}
