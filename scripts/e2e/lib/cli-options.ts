// Reading the command line of `pnpm test:e2e`: the options, their defaults and the shard selection
// (contracts/cli.md).
import { parseArgs } from 'node:util'
import type { CloseBehavior } from './scenario.ts'

export class UsageError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'UsageError'
  }
}

export interface CliOptions {
  app?: string
  closeBehavior?: CloseBehavior
  grep?: string
  /** Runs only the scenarios with exactly these names (`--scenario`, repeatable). */
  scenarios?: string[]
  /** Where the app runs: Linux processes (default) or an Android device (spec 043). */
  platform: 'linux' | 'android'
  /** Android: a debug APK to install before the run. */
  apk?: string
  /** Runs only this part of the scenarios, for parallel CI jobs. */
  shard?: { index: number; total: number }
  keep: boolean
  scenarioTimeoutSec: number
  runTimeoutSec: number
  timeScale: number
}

function positive(name: string, value: string): number {
  const number = Number(value)
  if (!Number.isFinite(number) || number <= 0)
    throw new UsageError(`${name} must be a positive number, got ${value}`)
  return number
}

export function parseCliOptions(
  argv: string[],
  env: NodeJS.ProcessEnv,
): CliOptions {
  let values: {
    app?: string
    'close-behavior'?: string
    grep?: string
    scenario?: string[]
    keep?: boolean
    'scenario-timeout'?: string
    'run-timeout'?: string
    platform?: string
    apk?: string
    shard?: string
  }
  try {
    values = parseArgs({
      args: argv,
      options: {
        app: { type: 'string' },
        'close-behavior': { type: 'string' },
        grep: { type: 'string' },
        scenario: { type: 'string', multiple: true },
        keep: { type: 'boolean' },
        'scenario-timeout': { type: 'string' },
        'run-timeout': { type: 'string' },
        platform: { type: 'string' },
        apk: { type: 'string' },
        shard: { type: 'string' },
      },
      strict: true,
      allowPositionals: false,
    }).values
  } catch (error) {
    throw new UsageError((error as Error).message)
  }
  const closeBehavior = values['close-behavior']
  if (
    closeBehavior !== undefined &&
    closeBehavior !== 'exit' &&
    closeBehavior !== 'relaunch'
  ) {
    throw new UsageError(
      `--close-behavior must be exit or relaunch, got ${closeBehavior}`,
    )
  }
  const platform = values.platform ?? 'linux'
  if (platform !== 'linux' && platform !== 'android') {
    throw new UsageError(`--platform must be linux or android, got ${platform}`)
  }
  if (values.apk !== undefined && platform !== 'android') {
    throw new UsageError('--apk needs --platform android')
  }
  return {
    app: values.app ?? (env.E2E_APP === '' ? undefined : env.E2E_APP),
    closeBehavior,
    grep: values.grep,
    scenarios: values.scenario,
    platform,
    apk: values.apk,
    shard: values.shard === undefined ? undefined : parseShard(values.shard),
    keep: values.keep === true,
    scenarioTimeoutSec: positive(
      '--scenario-timeout',
      values['scenario-timeout'] ?? '60',
    ),
    runTimeoutSec: positive('--run-timeout', values['run-timeout'] ?? '1800'),
    timeScale: positive('E2E_TIME_SCALE', env.E2E_TIME_SCALE ?? '1'),
  }
}

/** `i/n` with 1 ≤ i ≤ n. */
export function parseShard(value: string): { index: number; total: number } {
  const match = /^(\d+)\/(\d+)$/.exec(value)
  const index = Number(match?.[1])
  const total = Number(match?.[2])
  if (match === null || index < 1 || total < 1 || index > total) {
    throw new UsageError(`--shard must be i/n with 1 ≤ i ≤ n, got ${value}`)
  }
  return { index, total }
}

/** Every `total`-th scenario starting at `index`, so the shards split the run evenly. */
export function selectShard(
  names: string[],
  shard: { index: number; total: number } | undefined,
): string[] {
  if (shard === undefined) return names
  return names.filter(
    (_, position) => position % shard.total === shard.index - 1,
  )
}

/** The scenarios of `known` the options ask for: by `--grep`, by `--scenario`, then the shard of these. */
export function selectScenarios(
  known: string[],
  options: Pick<CliOptions, 'grep' | 'scenarios' | 'shard'>,
): string[] {
  const { grep, scenarios, shard } = options
  return selectShard(
    known.filter(
      (name) =>
        (grep === undefined || name.includes(grep)) &&
        (scenarios === undefined || scenarios.includes(name)),
    ),
    shard,
  )
}
