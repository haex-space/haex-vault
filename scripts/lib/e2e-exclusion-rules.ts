// The rules behind `pnpm check:e2e-exclusions` (spec 043 FR-033b): the share of desktop scenarios that
// run on Android, and what is wrong with the list of exclusions.
import type { PlatformExclusion } from '../e2e/platform-exclusions.ts'

/** Scenarios that only exist for Android; they are not desktop scenarios and do not count. */
const androidOnly = (name: string) => name.startsWith('android-')

/** The share of desktop scenarios that run on Android. */
export function coverage(
  names: string[],
  entries: PlatformExclusion[],
): { runs: number; total: number; share: number } {
  const desktop = names.filter((name) => !androidOnly(name))
  const skipped = new Set(
    entries.filter((e) => e.platform === 'android').map((e) => e.scenario),
  )
  const runs = desktop.filter((name) => !skipped.has(name)).length
  return { runs, total: desktop.length, share: runs / desktop.length }
}

/** What is wrong with the list; empty when it follows the rules. */
export function problems(
  names: string[],
  entries: PlatformExclusion[],
  pendingAllowed: boolean,
): string[] {
  const found: string[] = []
  const seen = new Set<string>()
  for (const entry of entries) {
    const key = `${entry.platform}:${entry.scenario}`
    if (seen.has(key)) found.push(`${key} is listed twice`)
    seen.add(key)
    if (!names.includes(entry.scenario))
      found.push(`${entry.scenario} is no scenario`)
    if (entry.reason.trim() === '')
      found.push(`${entry.scenario} gives no reason`)
    if (entry.kind === 'excluded') {
      if (!/FR-0(06|16)/.test(entry.reason))
        found.push(`${entry.scenario}: an exclusion names FR-006 or FR-016`)
      if (!pendingAllowed && !names.includes(entry.counterCase))
        found.push(
          `${entry.scenario}: counter case ${entry.counterCase} is no scenario`,
        )
    } else if (entry.kind === 'pending') {
      if (entry.stage.trim() === '')
        found.push(`${entry.scenario} is pending without a stage`)
      if (!pendingAllowed)
        found.push(`${entry.scenario} is still pending (stage ${entry.stage})`)
    } else if (!pendingAllowed && !names.includes(entry.counterCase)) {
      found.push(
        `${entry.scenario}: counter case ${entry.counterCase} is no scenario`,
      )
    }
  }
  return found
}
