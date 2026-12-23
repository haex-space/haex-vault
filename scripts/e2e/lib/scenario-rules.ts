// The rules a scenario is held to before and while it runs: its name is unique, how long it may run and
// the conditions under which it is skipped.
import { containerRuntimeAvailable } from './rustfs.ts'
import { luksAvailable, udisksAvailable } from './udisks.ts'
import type { E2EEnv, ScenarioOptions } from './scenario-types.ts'

const names = new Set<string>()

/** Scenario names are unique because the name filter, the result file and the report all key on them. */
export function registerName(name: string): void {
  if (names.has(name)) throw new Error(`duplicate scenario name: ${name}`)
  names.add(name)
}

export function effectiveTimeoutMs(
  options: ScenarioOptions,
  env: E2EEnv,
): number {
  return Math.round(
    (options.timeoutMs ?? env.scenarioTimeoutMs) * env.timeScale,
  )
}

/** How the run asks whether the machine offers what a scenario needs. */
export interface Probes {
  container: () => boolean
  udisks: () => boolean
  luks: () => boolean
}

const machineProbes: Probes = {
  container: containerRuntimeAvailable,
  udisks: udisksAvailable,
  luks: luksAvailable,
}

/**
 * Whether the scenario runs: `undefined` when it does, else its result without running it. A scenario
 * skipped because the machine lacks a tool fails instead when the run requires the environment
 * (`E2E_REQUIRE_ENVIRONMENT=1`, set by CI, whose runner installs all of them): a broken runner must not
 * pass as a green run (#1336 TEST-1).
 */
export function skipOutcome(
  options: ScenarioOptions,
  env: E2EEnv,
  probes: Probes = machineProbes,
):
  | { status: 'skipped'; skipReason: string }
  | { status: 'failed'; error: string }
  | undefined {
  // A scenario that does not belong to this platform or build is skipped whatever the machine has.
  const reason = configurationSkip(options, env)
  if (reason !== undefined) return { status: 'skipped', skipReason: reason }
  const missing = missingEnvironment(options, probes)
  if (missing === undefined) return undefined
  return env.requireEnvironment
    ? {
        status: 'failed',
        error: `${missing}, and E2E_REQUIRE_ENVIRONMENT asks for it`,
      }
    : { status: 'skipped', skipReason: missing }
}

/** What the machine lacks of what the scenario needs. */
function missingEnvironment(
  options: ScenarioOptions,
  probes: Probes,
): string | undefined {
  if (options.needs?.container && !probes.container())
    return 'no container runtime (docker) answers here'
  if (options.needs?.udisks && !probes.udisks())
    return 'no udisks2 answers here'
  if (options.needs?.luks && !probes.luks())
    return 'no cryptsetup through sudo here'
  return undefined
}

/** Why the scenario does not belong to this platform or build. */
function configurationSkip(
  options: ScenarioOptions,
  env: E2EEnv,
): string | undefined {
  if (options.needs?.phone && env.android === undefined)
    return 'runs only on a phone (spec 043)'
  if (options.needs?.udisks && env.android !== undefined)
    return 'the host-drive scenario runs only against the Linux app'
  const needed = options.needs?.closeBehavior
  if (needed === undefined || needed === env.closeBehavior) return undefined
  return needed === 'relaunch'
    ? 'the build exits on close; this scenario needs one that relaunches'
    : 'the build relaunches on close; this scenario needs one that exits'
}
