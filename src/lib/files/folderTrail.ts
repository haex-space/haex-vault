/** Where the folder dialog of an extension goes from a folder or a row (spec 131). */

/** A backslash separates only in a Windows path; elsewhere it is part of a name. */
const windows = (path: string) => /^([A-Za-z]:|\\\\)/.test(path)

const trimmed = (path: string) =>
  path.replace(windows(path) ? /(?<=[^\\/:])[\\/]+$/ : /(?<=[^/])\/+$/, '')

/**
 * The folder above `path`, or `null` for the overview: from a place or drive (`roots`), and from a
 * file system root.
 */
export function parentFolder(path: string, roots: string[]): string | null {
  const here = trimmed(path)
  if (roots.some((root) => trimmed(root) === here)) return null
  const cut = Math.max(
    here.lastIndexOf('/'),
    windows(here) ? here.lastIndexOf('\\') : -1,
  )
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
