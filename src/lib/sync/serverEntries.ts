// The servers of one kind as the settings and the link form list them (spec 024, FR-008): the
// built-in ones first, which can be switched off but not removed, then the ones the user added,
// which can be switched off or removed. Pure, so `scripts/check-settings.ts` tests it.

export type ServerEntry = {
  url: string
  /** In use; a switched off server stays listed. */
  enabled: boolean
  /** Built in: switched off at most, never removed. */
  isDefault: boolean
}

export function serverEntries(
  defaults: readonly string[],
  added: readonly string[],
  disabled: readonly string[],
): ServerEntry[] {
  const entries: ServerEntry[] = defaults.map((url) => ({
    url,
    enabled: !disabled.includes(url),
    isDefault: true,
  }))
  for (const url of added) {
    if (entries.some((entry) => entry.url === url)) continue
    entries.push({ url, enabled: !disabled.includes(url), isDefault: false })
  }
  return entries
}

/** `disabled` after `url` was switched on or off. */
export function withEnabled(
  disabled: readonly string[],
  url: string,
  enabled: boolean,
): string[] {
  const rest = disabled.filter((entry) => entry !== url)
  return enabled ? rest : [...rest, url]
}

/** The added servers after `url` was removed, and `disabled` without it (nothing to remember). */
export function withoutServer(
  added: readonly string[],
  disabled: readonly string[],
  url: string,
): { added: string[]; disabled: string[] } {
  return {
    added: added.filter((entry) => entry !== url),
    disabled: disabled.filter((entry) => entry !== url),
  }
}

/** A relay that stays in use for a while although the person removed or switched it off (spec 105). */
export type PhasedOutEntry = {
  url: string
  /** When it stops being used by date, in milliseconds since the epoch. */
  endsAtMs: number
}

/** The grace period as `sync_servers_grace_get` returns it. */
export type GraceFacts = {
  endsAtMs: number
  nostrRelays: readonly string[]
  irohRelays: readonly string[]
}

/**
 * The relays of one kind that are phased out, read-only, below the person's list. A relay that is
 * in use in the list (listed and switched on) is never shown here, so a relay the person added
 * again does not show twice; a built-in server that was switched off stays listed and shows here as
 * well, because it still receives connections until the period ends.
 */
export function phasedOutEntries(
  grace: GraceFacts | null,
  kind: 'nostrRelays' | 'irohRelays',
  entries: readonly ServerEntry[],
): PhasedOutEntry[] {
  if (grace === null) return []
  return grace[kind]
    .filter(
      (url) => !entries.some((entry) => entry.url === url && entry.enabled),
    )
    .map((url) => ({ url, endsAtMs: grace.endsAtMs }))
}
