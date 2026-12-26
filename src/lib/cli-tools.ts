// The pure side of the per-vault CLI tools (spec 094): what a status says in words and numbers.
// Kept free of Vue and Tauri so `scripts/check-cli-tools.ts` can load it with Node type stripping.

// The parts of the generated `CliToolStatus` and `CliToolProgress` this module reads, written out
// here so that a script that loads it with Node type stripping needs no binding with imports of
// its own.
export type CliToolState =
  | 'not_installed'
  | 'installed'
  | 'update_available'
  | 'installing'
  | 'needs_reinstall'
  | 'unsupported'
  | 'no_tested_version'

export type CliToolIsolation = 'best_effort' | 'enforced'

export type CliToolRating = 'tested' | 'untested' | 'below_minimum' | 'blocked'

export interface CliToolStatusLike {
  state: CliToolState
  reason: string | null
  isolation: CliToolIsolation
  installedVersion: string | null
  /** The older version a "go back" returns to, while the one in use has not run yet. */
  previousVersion: string | null
  /** The rating of the version in use; `null` without one. */
  rating: CliToolRating | null
  /** The newest version listed or named by the vendor at the last check. */
  newestKnownVersion: string | null
  newestKnownRating: CliToolRating | null
  blockedReason: string | null
  newestBlockedReason: string | null
  /** When the vendor was last asked, in seconds since 1970. */
  checkedAt: number | null
  /** The vendor can be asked for newer versions. */
  checksUpdates: boolean
  /** The newest listed version that has a program for this device. */
  latestListedVersion: string | null
  /** The size of the download an install would fetch. */
  downloadBytes: number | null
  /** The size the installed program takes in the vault. */
  unpackedBytes: number | null
}

interface CliToolProgress {
  phase: 'downloading' | 'verifying' | 'unpacking' | 'publishing'
  bytesDone: number
  bytesTotal: number
}

/** The tools the Settings page lists, in the order of the catalog. */
export const CLI_TOOL_VENDORS = ['claude', 'codex', 'abacusai'] as const
export type CliToolVendor = (typeof CLI_TOOL_VENDORS)[number]

/** Whether a route parameter names a CLI tool's vendor (and not a stored provider's id). */
export function isCliToolVendor(value: string): value is CliToolVendor {
  return (CLI_TOOL_VENDORS as readonly string[]).includes(value)
}

/** The install is offered in these two states, and only in these. */
export function installable(status: Pick<CliToolStatusLike, 'state'>): boolean {
  return status.state === 'not_installed' || status.state === 'needs_reinstall'
}

/**
 * The tool can be started: a version is in use. That is also the case while an update runs and
 * while one is on offer, so the chat and the connect flow keep working through both.
 */
export function usable(
  status: Pick<CliToolStatusLike, 'state' | 'installedVersion'>,
): boolean {
  return (
    status.state === 'installed' ||
    status.state === 'update_available' ||
    (status.state === 'installing' && status.installedVersion !== null)
  )
}

/**
 * The update is offered when a newer listed version exists and the version in use is not an
 * update still waiting for its first finished run: that one has the way back, and installing over
 * it would take the way back away.
 */
export function updatable(
  status: Pick<CliToolStatusLike, 'state' | 'previousVersion'>,
): boolean {
  return status.state === 'update_available' && status.previousVersion === null
}

/** A tested or untested version is started; a blocked or too old one is not. */
export function startable(rating: CliToolRating | null): boolean {
  return rating === 'tested' || rating === 'untested'
}

/** The version an update installs: the newest known one that may be started. */
export function offeredVersion(
  status: Pick<
    CliToolStatusLike,
    'latestListedVersion' | 'newestKnownVersion' | 'newestKnownRating'
  >,
): string | null {
  return startable(status.newestKnownRating)
    ? status.newestKnownVersion
    : status.latestListedVersion
}

/** The version an install would have to be confirmed for, as the person has not got it. */
export function untestedOffer(
  status: Pick<
    CliToolStatusLike,
    'installedVersion' | 'newestKnownVersion' | 'newestKnownRating'
  >,
): string | null {
  return status.newestKnownRating === 'untested' &&
    status.newestKnownVersion !== status.installedVersion
    ? status.newestKnownVersion
    : null
}

/** "Go back" is offered while the version in use is an update that has not run to its end yet. */
export function revertible(
  status: Pick<CliToolStatusLike, 'state' | 'previousVersion'>,
): boolean {
  return (
    status.previousVersion !== null &&
    (status.state === 'installed' || status.state === 'update_available')
  )
}

/** An install of this tool runs in this vault. */
export function installing(status: Pick<CliToolStatusLike, 'state'>): boolean {
  return status.state === 'installing'
}

/** 0 to 1 while a download has a known size, `null` while it has none (an indeterminate bar). */
export function progressFraction(
  progress:
    Pick<CliToolProgress, 'phase' | 'bytesDone' | 'bytesTotal'> | undefined,
): number | null {
  if (
    !progress ||
    progress.phase !== 'downloading' ||
    progress.bytesTotal <= 0
  ) {
    return null
  }
  return Math.min(1, Math.max(0, progress.bytesDone / progress.bytesTotal))
}

/** `294 MB`, `1.2 GB`: decimal units, as the download hosts and file managers count them. */
export function formatBytes(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`
  return `${Math.round(bytes / 1e6)} MB`
}

/** The i18n key of the words that name the state of a tool. */
export function stateKey(
  status: Pick<CliToolStatusLike, 'state' | 'reason'>,
): string {
  if (status.state === 'needs_reinstall') {
    return status.reason === 'platform'
      ? 'settings.cliTools.state.needsReinstallPlatform'
      : 'settings.cliTools.state.needsReinstallIncomplete'
  }
  const keys: Record<CliToolState, string> = {
    not_installed: 'settings.cliTools.state.notInstalled',
    installed: 'settings.cliTools.state.installed',
    update_available: 'settings.cliTools.state.installed',
    installing: 'settings.cliTools.state.installing',
    needs_reinstall: 'settings.cliTools.state.needsReinstallIncomplete',
    unsupported: 'settings.cliTools.state.unsupported',
    no_tested_version: 'settings.cliTools.state.noTestedVersion',
  }
  return keys[status.state]
}

/** The i18n key of the words that say how far a tool's processes are kept inside the vault. */
export function isolationKey(
  status: Pick<CliToolStatusLike, 'isolation'>,
): string {
  return status.isolation === 'enforced'
    ? 'settings.cliTools.isolation.enforced'
    : 'settings.cliTools.isolation.bestEffort'
}

/** The i18n key of the words that name the phase of a running install. */
export function phaseKey(
  progress: Pick<CliToolProgress, 'phase'> | undefined,
): string {
  return `settings.cliTools.phase.${progress?.phase ?? 'downloading'}`
}

/**
 * The reasons an adapter gives when it cannot start a tool (`not installed in this vault: <vendor>`,
 * `needs reinstall: <vendor>`, `not runnable: <vendor>: <reason>`) and the vendor they name; `null`
 * for any other text. The first two are shown as an invitation to install, the third says the
 * system refuses to run the program, which installing again does not change.
 */
export function unavailableTool(text: string): {
  kind: 'not_installed' | 'needs_reinstall' | 'not_runnable'
  vendor: string
} | null {
  const match =
    /(not installed in this vault|needs reinstall|not runnable): ([a-z0-9]+)/.exec(
      text,
    )
  if (!match) return null
  const kinds = {
    'not installed in this vault': 'not_installed',
    'needs reinstall': 'needs_reinstall',
    'not runnable': 'not_runnable',
  } as const
  return {
    kind: kinds[match[1] as keyof typeof kinds],
    vendor: match[2]!,
  }
}

/** The stable code of a failed tool action (`cli_tools.<name>`) in an error text; `null` if none. */
export function cliToolErrorCode(text: string): string | null {
  return /cli_tools\.[a-z_]+/.exec(text)?.[0] ?? null
}

/** The picker entry of a delegate whose tool the vault does not have; choosing it opens the install. */
export function isNotInstalledEntry(modelId: string): boolean {
  return /^delegate-[a-z0-9]+:not-installed$/.test(modelId)
}

/**
 * Whether a failed install is the user's own cancel, which is not reported. The error is the raw
 * one the command rejected with (`{ kind: 'InvalidInput', reason }`), not its translation.
 */
export function isCancelledInstall(error: unknown): boolean {
  const reason =
    typeof error === 'string'
      ? error
      : (error as { reason?: unknown } | null)?.reason
  return typeof reason === 'string' && reason.includes('cli_tools.cancelled')
}
