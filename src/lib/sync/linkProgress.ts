// How far the vault has gone over while a device is linked. Pure, so both sides of the link (the
// main device's view and the new device's sheet) read a `LinkProgress` the same way.
import type { LinkProgress } from '@bindings/LinkProgress'

/**
 * Whole percent of the transfer, `null` while it is not known how much there is (the host has not
 * said yet), so the bar shows as indeterminate. An empty snapshot counts as done.
 */
export function linkPercent(
  progress: LinkProgress | null | undefined,
): number | null {
  if (!progress) return null
  if (progress.total <= 0) return 100
  return Math.min(100, Math.floor((progress.done * 100) / progress.total))
}
