/** Where the folder dialog of an extension goes from a folder or a row (spec 131). */

/** A backslash separates only in a Windows path; elsewhere it is part of a name. */
const windows = (path: string) => /^([A-Za-z]:|\\\\)/.test(path)

const trimmed = (path: string) =>
  path.replace(windows(path) ? /(?<=[^\\/:])[\\/]+$/ : /(?<=[^/])\/+$/, '')

/** The root of a network share, `\\\\server\\share`, also in its verbatim form. */
const SHARE = /^\\\\(\?\\UNC\\)?[^\\/?]+[\\/][^\\/]+$/

const lastSeparator = (path: string) =>
  Math.max(path.lastIndexOf('/'), windows(path) ? path.lastIndexOf('\\') : -1)

/** `path` as what leads to its last part, and that part with its separator. */
export function splitName(path: string): { head: string; name: string } {
  const here = trimmed(path)
  const cut = lastSeparator(here)
  return cut <= 0 || cut === here.length - 1
    ? { head: '', name: here }
    : { head: here.slice(0, cut), name: here.slice(cut) }
}

/**
 * The folder above `path`, or `null` for the overview: from a place or drive (`roots`), and from a
 * file system root.
 */
export function parentFolder(path: string, roots: string[]): string | null {
  const here = trimmed(path)
  if (roots.some((root) => trimmed(root) === here) || SHARE.test(here))
    return null
  const cut = lastSeparator(here)
  if (cut < 0 || cut === here.length - 1) return null
  const parent = here.slice(0, cut)
  // The root keeps its separator: `/` and `C:\`.
  return parent === '' || parent.endsWith(':') ? here.slice(0, cut + 1) : parent
}

/** The row a controller step leads to in a list of `length` rows, `null` when it leaves the list. */
export function moveIndex(
  index: number,
  action: string,
  length: number,
  page: number,
): number | null {
  const steps: Record<string, number> = {
    up: -1,
    down: 1,
    pageUp: -page,
    pageDown: page,
  }
  const step = steps[action]
  if (step === undefined) return null
  const next = Math.min(length - 1, Math.max(0, index + step))
  return next === index ? null : next
}
