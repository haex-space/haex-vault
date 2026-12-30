// The knowledge-base settings of haex-brain in "KI → Wissensbasis" (haex-brain T069): what a typed
// number may be and how permitted sources are added. Rust checks the settings again. Pure —
// `scripts/check-knowledge-settings.ts` tests it.

/** The largest number the backend keeps (`u32`). */
const MAX_COUNT = 0xffffffff

/** A typed number of days or attempts: a whole number from 1, else `null`. */
export function parseCount(text: string): number | null {
  const trimmed = text.trim()
  if (!/^\d+$/.test(trimmed)) return null
  const count = Number(trimmed)
  return count >= 1 && count <= MAX_COUNT ? count : null
}

/** `sources` with `added` at the end; `null` when none of them is new. */
export function addSources(
  sources: readonly string[],
  added: readonly string[],
): string[] | null {
  const next = new Set(sources)
  for (const address of added) {
    const source = address.trim()
    if (source) next.add(source)
  }
  return next.size > new Set(sources).size ? [...next] : null
}

/** The permitted `sources` that are no suggestion of `topics`: those the user entered. */
export function ownSources(
  sources: readonly string[],
  topics: readonly { sources: readonly { address: string }[] }[],
): string[] {
  const suggested = new Set(
    topics.flatMap((topic) => topic.sources.map((source) => source.address)),
  )
  return sources.filter((source) => !suggested.has(source))
}

/** How much of the site a typed address shall permit. */
export type Reach = 'page' | 'path' | 'site'

const WEB_ADDRESS = /^https?:\/\//i

/** A web address without a wildcard of its own: only for such one the reach is chosen. */
export function takesReach(typed: string): boolean {
  const address = typed.trim()
  if (!WEB_ADDRESS.test(address)) return false
  const host = address.replace(WEB_ADDRESS, '').split(/[/?#]/)[0]!
  return !host.startsWith('*.') && !/^[^?#]*\/\*$/.test(address)
}

/**
 * The address pattern (haex-brain FR-113) of `typed` with the chosen reach. It only writes the
 * pattern; whether it is one is decided in Rust.
 */
export function reachPattern(
  typed: string,
  reach: Reach,
  subdomains: boolean,
): string {
  const address = typed.trim()
  if (!takesReach(address) || (reach === 'page' && !subdomains)) return address
  let url: URL
  try {
    url = new URL(address)
  } catch {
    return address
  }
  const origin = `${url.protocol}//${subdomains ? '*.' : ''}${url.host}`
  if (reach === 'page') return `${origin}${url.pathname}${url.search}`
  if (reach === 'path') return `${origin}${url.pathname.replace(/\/$/, '')}/*`
  return `${origin}/*`
}
