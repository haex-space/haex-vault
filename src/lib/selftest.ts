// The developer page of the self-test (spec 111): what the page does with the answers of the backend.
// Pure. The backend returns ids, outcomes and numbers, never prose; the texts are the keys
// `settings.selfTest.*`. The self-test has no catalog action (FR-010), so the page calls the commands
// itself and nothing here reaches an agent.
import type { ProgressEvent } from '../types/bindings/ProgressEvent.ts'
import type { ReportResult } from '../types/bindings/ReportResult.ts'
import type { SelfTestStatus } from '../types/bindings/SelfTestStatus.ts'
import type { StateEvent } from '../types/bindings/StateEvent.ts'
import type { SuiteInfo } from '../types/bindings/SuiteInfo.ts'
import type { Summary } from '../types/bindings/Summary.ts'

const TEXTS = 'settings.selfTest'

/** A check as the page shows it: waiting for its result, or the outcome it ended in. */
export type RowStatus = 'pending' | ReportResult['outcome']

export type Row = {
  suite: string
  checkId: string
  name: string
  status: RowStatus
  result?: ReportResult
}

export type SuiteRows = { id: string; label: string | null; rows: Row[] }

/** The id the backend lists the suite of a result under: an extension's suite carries the
 * extension, the app's does not. */
export function suiteIdOf(result: ReportResult): string {
  return result.source === 'app'
    ? result.suite
    : `${result.source}/${result.suite}`
}

/** The suites in the order the backend lists them, every listed check a row. A check waits until its
 * result arrives; a result no suite listed (an extension's) gets a row under its own suite, after the
 * known ones. */
export function rowsOf(
  suites: readonly SuiteInfo[],
  results: readonly ReportResult[],
): SuiteRows[] {
  // Only the app fills a listed check: an extension may use the same ids.
  const found = new Map(
    results
      .filter((result) => result.source === 'app')
      .map((result) => [`${result.suite}/${result.checkId}`, result]),
  )
  const used = new Set<string>()
  const listed: SuiteRows[] = suites.map((suite) => ({
    id: suite.id,
    label: suite.label,
    rows: suite.checks.map((check) => {
      const key = `${suite.id}/${check.id}`
      const result = found.get(key)
      if (result) used.add(key)
      return {
        suite: suite.id,
        checkId: check.id,
        name: result?.name ?? check.name,
        status: result?.outcome ?? 'pending',
        result,
      }
    }),
  }))
  for (const result of results) {
    const key = `${result.suite}/${result.checkId}`
    if (result.source === 'app' && used.has(key)) continue
    let suite =
      listed.find((candidate) => candidate.id === suiteIdOf(result)) ??
      listed.find((candidate) => candidate.id === result.suite)
    if (!suite) {
      suite = { id: result.suite, label: null, rows: [] }
      listed.push(suite)
    }
    suite.rows.push({
      suite: result.suite,
      checkId: result.checkId,
      name: result.name,
      status: result.outcome,
      result,
    })
  }
  return listed
}

export type Counts = Omit<Summary, 'note' | 'dropped'>

export function countsOf(results: readonly ReportResult[]): Counts {
  const counts: Counts = {
    passed: 0,
    failed: 0,
    skipped: 0,
    notApplicable: 0,
    measurements: 0,
  }
  for (const result of results) {
    switch (result.outcome) {
      case 'passed':
        counts.passed += 1
        break
      case 'failed':
        counts.failed += 1
        break
      case 'skipped':
        counts.skipped += 1
        break
      case 'notApplicable':
        counts.notApplicable += 1
        break
      case 'measurement':
        counts.measurements += 1
        break
    }
  }
  return counts
}

export type Verdict = 'passed' | 'failed' | 'stopped' | 'interrupted'

/** A run that ended early says so, whatever its results; otherwise one failure fails it. */
export function verdictOf(counts: Counts, state: string): Verdict {
  if (state === 'stopped') return 'stopped'
  if (state === 'interrupted') return 'interrupted'
  return counts.failed > 0 ? 'failed' : 'passed'
}

export function isRunning(state: string | null): boolean {
  return state === 'running'
}

/** The results of the run the page shows with one more: an event of another run changes nothing (the
 * same list comes back), a repeated check replaces its result. */
export function applyProgress(
  results: readonly ReportResult[],
  runId: string | null,
  event: ProgressEvent,
): readonly ReportResult[] {
  if (runId === null || event.runId !== runId) return results
  const next = results.filter(
    (result) =>
      result.source !== event.result.source ||
      result.suite !== event.result.suite ||
      result.checkId !== event.result.checkId,
  )
  return [...next, event.result]
}

/** The state of the run the page shows after an event; an event of another run changes nothing. */
export function applyState(
  state: string | null,
  runId: string | null,
  event: StateEvent,
): string | null {
  return runId !== null && event.runId === runId ? event.state : state
}

/** Why the start is blocked, `null` when it is not: the gate (developer mode, a test vault) or a run
 * that is still going. The backend decides again; this only says why the button is off. */
export type StartBlock =
  'developerModeOff' | 'classificationPending' | 'notATestVault' | 'running'

export function startBlockOf(
  status: SelfTestStatus,
  running: boolean,
): StartBlock | null {
  if (status.eligibility.kind === 'refused') return status.eligibility.reason
  return running || status.activeRun !== null ? 'running' : null
}

export function startBlockKey(block: StartBlock): string {
  return `${TEXTS}.blocked.${block}`
}

/** Which banner a vault carries: the published test vault, a vault the person declared, or none. The
 * published vault wins (a copy of it may also carry a declaration), and developer mode does not
 * matter: a test vault is named wherever it is open. */
export function bannerOf(
  status: SelfTestStatus,
): 'published' | 'declared' | null {
  if (status.published) return 'published'
  return status.declaredAtMs !== null ? 'declared' : null
}

/** What the page offers for the declaration. The published test vault is a test vault by what it
 * is, so it offers none of the three; with developer mode off nothing is offered. */
export type Offers = {
  declare: boolean
  undeclare: boolean
  reference: boolean
}

export function offersOf(status: SelfTestStatus): Offers {
  const own =
    status.developerMode &&
    !status.published &&
    !(
      status.eligibility.kind === 'refused' &&
      status.eligibility.reason === 'classificationPending'
    )
  const declared = status.eligibility.kind === 'declared'
  return {
    declare: own && !declared,
    undeclare: own && declared,
    reference: own && declared,
  }
}

export type Action =
  | 'declare'
  | 'undeclare'
  | 'referenceOn'
  | 'referenceOff'
  | 'deleteRun'
  | 'deleteAll'

export type Confirmation = {
  titleKey: string
  bodyKey: string
  confirmKey: string
  /** A deletion is permanent, so its button looks like one. */
  destructive: boolean
}

/** What a person is asked before the page does anything that changes the vault or removes results:
 * the body says what the self-test does or what is lost. */
export function confirmationOf(action: Action): Confirmation {
  return {
    titleKey: `${TEXTS}.confirm.${action}.title`,
    bodyKey: `${TEXTS}.confirm.${action}.body`,
    confirmKey: `${TEXTS}.confirm.${action}.confirm`,
    destructive: action === 'deleteRun' || action === 'deleteAll',
  }
}

/** The steps a first run follows (SC-006), in the order the page shows them. */
export const FIRST_RUN_STEPS: readonly { id: string; key: string }[] = [
  { id: 'openVault', key: `${TEXTS}.guide.openVault` },
  { id: 'developerMode', key: `${TEXTS}.guide.developerMode` },
  { id: 'run', key: `${TEXTS}.guide.run` },
  { id: 'save', key: `${TEXTS}.guide.save` },
]

export function outcomeKey(status: RowStatus): string {
  return `${TEXTS}.outcome.${status}`
}

export function outcomeIcon(status: RowStatus): string {
  switch (status) {
    case 'passed':
      return 'lucide:circle-check'
    case 'failed':
      return 'lucide:circle-x'
    case 'skipped':
      return 'lucide:circle-minus'
    case 'notApplicable':
      return 'lucide:circle-slash'
    case 'measurement':
      return 'lucide:gauge'
    default:
      return 'lucide:circle-dashed'
  }
}
