// What a provider row and the header of a provider's view say about the provider (spec 121 FR-005):
// one pure mapping from the facts to words and a tone, so the row and the view never differ. Kept
// free of Vue and Tauri so `scripts/check-provider-rows.ts` can load it with Node type stripping.
// The words are i18n keys with their parameters; the component renders them.

import {
  formatBytes,
  installable,
  installing,
  phaseKey,
  progressFraction,
  stateKey,
  offeredVersion,
  untestedOffer,
  updatable,
  usable,
  type CliToolStatusLike,
} from '../cli-tools.ts'

export type CliToolProgressLike = {
  phase: 'downloading' | 'verifying' | 'unpacking' | 'publishing'
  bytesDone: number
  bytesTotal: number
}

/** A piece of a line: an i18n key with its parameters (`count` for a plural), or text as it is. */
export type Msg =
  | { key: string; params?: Record<string, string | number>; count?: undefined }
  | { key: string; count: number; params?: undefined }
  | { text: string }

/** How a provider stands, for the dot beside its words. Never shown without those words. */
export type Tone = 'ready' | 'warning' | 'error' | 'off' | 'neutral'

export interface RowState {
  tone: Tone
  /** The first part of the line; the parts of it are joined with ` · `. */
  lead: Msg[]
  /** The second part: whether the program is signed in, with a flag for the success colour. */
  tail: { msg: Msg; success: boolean } | null
  /** A newer installable version is known (it never installs by itself). */
  updateMark: boolean
  /** The newer version behind the mark is not tested (spec 122 FR-018). */
  updateUntested?: boolean
  /** Standing lines for the view: the unconfirmed update, the version's rating. */
  notes: Msg[]
}

export interface VendorFacts {
  status?: CliToolStatusLike
  progress?: CliToolProgressLike
  /** The speed of a running download as text (`8.3 MB/s`), when it is known. */
  speedText?: string | null
  /** A provider of this vendor is stored in the vault. */
  connected: boolean
  /** A sign-in of this vendor is running. */
  connecting: boolean
  /** The vendor's approvals are not yet shown to hold (spec 096 FR-010). */
  approvalsUnverified?: boolean
  /** The provider is switched off (spec 121 FR-013); absent or true means on. */
  enabled?: boolean
}

/** What a provider that is switched off says first; the rest of its line stays as it was. */
function switchedOff(state: RowState): RowState {
  return {
    ...state,
    tone: 'off',
    lead: [{ key: 'settings.providers.state.off' }, ...state.lead],
    updateMark: false,
  }
}

function installingLead(
  progress: CliToolProgressLike | undefined,
  speedText: string | null | undefined,
): Msg[] {
  const parts: Msg[] = [{ key: phaseKey(progress) }]
  const fraction = progressFraction(progress)
  if (progress && fraction !== null) {
    parts.push({
      key: 'settings.cliTools.downloadProgress',
      params: {
        percent: Math.floor(fraction * 100),
        done: formatBytes(progress.bytesDone),
        total: formatBytes(progress.bytesTotal),
      },
    })
    if (speedText) parts.push({ text: speedText })
  }
  return parts
}

function vendorLead(facts: VendorFacts): Msg[] {
  const { status } = facts
  if (!status) return [{ key: 'settings.cliTools.statusUnavailable' }]
  if (installing(status)) return installingLead(facts.progress, facts.speedText)
  if (usable(status)) {
    return [
      status.installedVersion
        ? {
            key: 'settings.cliTools.line.version',
            params: { version: status.installedVersion },
          }
        : { key: 'settings.cliTools.state.installed' },
    ]
  }
  if (status.state === 'not_installed') {
    return [
      status.downloadBytes === null
        ? { key: 'settings.cliTools.line.notInstalled' }
        : {
            key: 'settings.cliTools.line.notInstalledSize',
            params: {
              download: formatBytes(status.downloadBytes),
              disk: formatBytes(status.unpackedBytes ?? status.downloadBytes),
            },
          },
    ]
  }
  return [{ key: stateKey(status) }]
}

function vendorTail(facts: VendorFacts): RowState['tail'] {
  const { status } = facts
  const connected: NonNullable<RowState['tail']> = {
    msg: { key: 'settings.cliDelegate.connected' },
    success: true,
  }
  if (!status) return facts.connected ? connected : null
  if (!usable(status) || installing(status)) return null
  if (facts.connecting) {
    return {
      msg: { key: 'settings.cliDelegate.connecting' },
      success: false,
    }
  }
  return facts.connected
    ? connected
    : { msg: { key: 'settings.cliDelegate.notConnected' }, success: false }
}

function vendorNotes(status: CliToolStatusLike | undefined): Msg[] {
  if (!status) return []
  const notes: Msg[] = []
  // Also without a usable program: it says why the newest version is not offered (FR-011).
  if (
    status.newestKnownRating === 'blocked' &&
    status.newestKnownVersion &&
    status.newestKnownVersion !== status.installedVersion
  ) {
    notes.push({
      key: 'settings.cliTools.newerBlocked',
      params: {
        version: status.newestKnownVersion,
        reason: status.newestBlockedReason ?? '',
      },
    })
  }
  if (!usable(status)) return notes
  if (status.previousVersion) {
    notes.push({
      key: 'settings.cliTools.unconfirmed',
      params: { previous: status.previousVersion },
    })
  } else if (status.state === 'update_available') {
    const version = offeredVersion(status)
    if (version) {
      notes.push({
        key: untestedOffer(status)
          ? 'settings.cliTools.updateAvailableUntested'
          : 'settings.cliTools.updateAvailable',
        params: { version },
      })
    }
  }
  if (status.rating === 'untested') {
    notes.push({ key: 'settings.cliTools.untested' })
  } else if (status.rating === 'below_minimum') {
    notes.push({ key: 'settings.cliTools.belowMinimum' })
  } else if (status.rating === 'blocked') {
    notes.push({
      key: 'settings.cliTools.blocked',
      params: { reason: status.blockedReason ?? '' },
    })
  }
  return notes
}

function vendorTone(facts: VendorFacts): Tone {
  const { status } = facts
  if (!status) return facts.connected ? 'ready' : 'neutral'
  if (installing(status) || installable(status)) {
    return status.state === 'needs_reinstall' ? 'error' : 'neutral'
  }
  if (!usable(status)) return 'error'
  if (status.rating === 'below_minimum' || status.rating === 'blocked') {
    return 'error'
  }
  if (facts.connecting) return 'neutral'
  if (!facts.connected || facts.approvalsUnverified) {
    return 'warning'
  }
  return 'ready'
}

/** The state of a CLI vendor's row and of the header of its view. */
export function vendorState(facts: VendorFacts): RowState {
  const state = vendorStateOn(facts)
  return facts.enabled === false ? switchedOff(state) : state
}

function vendorStateOn(facts: VendorFacts): RowState {
  const { status } = facts
  return {
    tone: vendorTone(facts),
    lead: vendorLead(facts),
    tail: vendorTail(facts),
    updateMark:
      status !== undefined &&
      usable(status) &&
      status.state === 'update_available' &&
      updatable(status),
    updateUntested: status !== undefined && untestedOffer(status) !== null,
    notes: vendorNotes(status),
  }
}

export interface EndpointFacts {
  baseUrl: string | null
  /** The models read from the endpoint so far. */
  modelCount: number
  /** The provider is switched off (spec 121 FR-013); absent or true means on. */
  enabled?: boolean
}

/** The state of an OpenAI-compatible endpoint's row: its address and how many models it offers. */
export function endpointState(facts: EndpointFacts): RowState {
  const lead: Msg[] = []
  if (facts.baseUrl) lead.push({ text: facts.baseUrl })
  lead.push({ key: 'settings.modelServers.models', count: facts.modelCount })
  const state: RowState = {
    tone: facts.modelCount > 0 ? 'ready' : 'warning',
    lead,
    tail: null,
    updateMark: false,
    notes: [],
  }
  return facts.enabled === false ? switchedOff(state) : state
}

/** The words of a line, joined as the row shows them. `render` turns a piece into text. */
export function lineText(
  state: Pick<RowState, 'lead' | 'tail'>,
  render: (msg: Msg) => string,
): string {
  const parts = state.lead.map(render)
  if (state.tail) parts.push(render(state.tail.msg))
  return parts.join(' · ')
}

export type ListEntry =
  | { kind: 'vendor'; key: string }
  | { kind: 'account'; key: string; vendor: string }
  | { kind: 'endpoint'; key: string; name: string }
  | { kind: 'local'; key: 'local' }

export interface ListInput {
  /** The vendors of the catalog, in its order. */
  vendors: readonly string[]
  /** Whether a status read for the vendor, a stored provider or a failed read makes it listed. */
  vendorListed: (vendor: string) => boolean
  /** The stored accounts of the subscription vendors. */
  accounts: readonly { id: string; vendor: string; createdAt: number }[]
  endpoints: readonly { id: string; name: string }[]
}

/**
 * The rows of the list in order: per vendor that applies on this device its accounts, oldest first,
 * or one row for the vendor while it has none; then the endpoints by name and the local models. A
 * vendor is listed when it has an account or `vendorListed` says so (a status read, or a failed
 * read on a device that can run delegates).
 */
export function providerListEntries(input: ListInput): ListEntry[] {
  const entries: ListEntry[] = input.vendors.flatMap((vendor): ListEntry[] => {
    const accounts = input.accounts
      .filter((account) => account.vendor === vendor)
      .sort((a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id))
    if (accounts.length > 0) {
      return accounts.map(({ id }) => ({ kind: 'account', key: id, vendor }))
    }
    return input.vendorListed(vendor) ? [{ kind: 'vendor', key: vendor }] : []
  })
  const endpoints = [...input.endpoints].sort((a, b) =>
    a.name.localeCompare(b.name),
  )
  for (const endpoint of endpoints) {
    entries.push({ kind: 'endpoint', key: endpoint.id, name: endpoint.name })
  }
  entries.push({ kind: 'local', key: 'local' })
  return entries
}
