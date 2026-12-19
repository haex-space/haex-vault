// What to ask before a disable, an update or a removal of an extension whose backend still runs
// (spec 110 FR-033, research R16). Pure: the dialog and the commands are passed in.
import type { RunningChoice } from '@bindings/RunningChoice'
import type { RunningWork } from '@bindings/RunningWork'

import { countByKind, type ActivityKind } from './backgroundActivity.ts'

export type { RunningChoice, RunningWork }

/** The user's answer to the question; `cancel` leaves everything as it is. */
export type RunningAnswer = RunningChoice | 'cancel'

/** Only a running backend call is worth a question: what the extension merely keeps running ends
 * with the change anyway, and the question names it. */
export function asksBeforeChange(work: RunningWork): boolean {
  return work.invocations > 0
}

/** "2 folder watches, 1 shell" for what ends with the change, or `null` when nothing does. */
export function endsAlongText(
  work: RunningWork,
  describeKind: (kind: ActivityKind, count: number) => string,
): string | null {
  if (work.kept.length === 0) return null
  const counts = countByKind(
    work.kept.map((item) => ({ ...item, startedAt: 0, keepable: false })),
  )
  return [...counts].map(([kind, n]) => describeKind(kind, n)).join(', ')
}

export type ChangeDeps<T> = {
  readWork: () => Promise<RunningWork>
  /** Shows the question and resolves with the answer. */
  ask: (work: RunningWork) => Promise<RunningAnswer>
  /** Runs the change; `running` is absent when nothing was asked. */
  act: (running: RunningChoice | undefined) => Promise<T>
}

export type ChangeResult<T> = { done: true; value: T } | { done: false }

/** Asks only when something runs, then runs the change with the answer. */
export async function changeWithRunning<T>(
  deps: ChangeDeps<T>,
): Promise<ChangeResult<T>> {
  const work = await deps.readWork()
  if (!asksBeforeChange(work))
    return { done: true, value: await deps.act(undefined) }
  const answer = await deps.ask(work)
  if (answer === 'cancel') return { done: false }
  return { done: true, value: await deps.act(answer) }
}

/**
 * "End now" while a change runs. The change may not have reached the gate yet (its command still
 * reads the bundle), and an escalation that comes before is ignored on purpose, so the click is
 * repeated every `everyMs` until the change is over. The gate keeps nothing of an early click: a
 * click can only end the change that is applying, never a later one. A failing escalation does not
 * stop the repeats.
 */
export async function escalateUntilSettled(
  change: Promise<unknown>,
  escalate: () => Promise<void>,
  everyMs: number,
): Promise<void> {
  let over = false
  const settled = change.then(
    () => {
      over = true
    },
    () => {
      over = true
    },
  )
  do {
    await escalate().catch(() => {})
    if (over) return
    let timer: ReturnType<typeof setTimeout> | undefined
    const pause = new Promise<void>((resolve) => {
      timer = setTimeout(resolve, everyMs)
    })
    await Promise.race([settled, pause])
    clearTimeout(timer)
  } while (!over)
}
