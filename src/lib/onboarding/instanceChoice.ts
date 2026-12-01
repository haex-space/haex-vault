// The start page's choice of a vault on this device (spec 001 US4, FR-004). Pure, so
// `scripts/check-instance-choice.ts` runs it without vue.
import type { InstanceInfo } from '../../types/bindings/InstanceInfo.ts'

type Choosable = Pick<InstanceInfo, 'name' | 'lastAccess'>

/** The vault used last: the newest `lastAccess`; a vault never opened (0) counts as the oldest. */
export function mostRecentName(instances: readonly Choosable[]): string | null {
  let newest: Choosable | null = null
  for (const instance of instances) {
    if (newest === null || instance.lastAccess > newest.lastAccess)
      newest = instance
  }
  return newest?.name ?? null
}

/**
 * The vault the dropdown shows after the list changed: the current choice while it is still
 * listed, otherwise the most recently used one (a vault created, linked or closed elsewhere).
 */
export function choiceAfterChange(
  instances: readonly Choosable[],
  current: string | null,
): string | null {
  if (instances.some((instance) => instance.name === current)) return current
  return mostRecentName(instances)
}

/** `DD.MM.YYYY HH:MM` in the device's zone, whatever the locale would print. */
export function formatLastUsed(ms: number): string {
  const at = new Date(ms)
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${pad(at.getDate())}.${pad(at.getMonth() + 1)}.${at.getFullYear()} ${pad(at.getHours())}:${pad(at.getMinutes())}`
}
