// How a scenario's waits and deadline fail, and how a failure is described in its result: the errors,
// the time a wait's diagnostics may take, and the step a failure is put down to.
import type { Step } from './scenario-types.ts'

export class WaitTimeoutError extends Error {
  description: string

  constructor(message: string, description: string) {
    super(message)
    this.description = description
  }
}
export class ScenarioDeadlineError extends Error {}

/** How long the end of a wait lets a page answer for its message. */
export const WAIT_PAGE_LIMIT_MS = 2_000

/** What a wait's diagnostics leave of the scenario's budget, so the wait's own error is still thrown. */
export const DEADLINE_MARGIN_MS = 250

export function describeObserved(value: unknown): string {
  try {
    return JSON.stringify(value) ?? String(value)
  } catch {
    return String(value)
  }
}

/** The last step reached before the failure, or the failing wait's own description (contracts/report.md). */
export function failedStepFor(
  failure: unknown,
  steps: Step[],
  pendingStep?: string,
): string | undefined {
  if (failure instanceof WaitTimeoutError) return failure.description
  return steps.length > 0 ? steps[steps.length - 1]?.name : pendingStep
}
