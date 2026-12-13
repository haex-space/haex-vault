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

export function skipReasonFor(
  options: ScenarioOptions,
  env: E2EEnv,
): string | undefined {
  if (options.skip !== undefined) return options.skip
  if (options.needs?.phone && env.android === undefined)
    return 'runs only on a phone (spec 043)'
  if (options.needs?.container && !containerRuntimeAvailable())
    return 'no container runtime (docker) answers here'
  if (options.needs?.udisks && !udisksAvailable())
    return 'no udisks2 answers here'
  if (options.needs?.udisks && env.android !== undefined)
    return 'the host-drive scenario runs only against the Linux app'
  if (options.needs?.luks && !luksAvailable())
    return 'no cryptsetup through sudo here'
  const needed = options.needs?.closeBehavior
  if (needed === undefined || needed === env.closeBehavior) return undefined
  return needed === 'relaunch'
    ? 'the build exits on close; this scenario needs one that relaunches'
    : 'the build relaunches on close; this scenario needs one that exits'
}
