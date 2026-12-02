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

/** The two sizes of a transfer as text, with the unit both are given in. */
export interface SizeText {
  done: string
  total: string
  unit: 'MB' | 'kB'
}

/**
 * How much of the transfer has gone over and how much there is, in decimal units like the speed next
 * to it (`formatSpeed`): MB from one MB up, kB below. Both numbers use the unit of the total, so
 * "212 of 480 MB" never mixes units. Whole numbers from 100 MB up, one decimal below, so a small
 * transfer still shows two different numbers. `null` while the total is not known or the snapshot is
 * empty; `done` is clamped to the total.
 */
export function sizeText(
  progress: LinkProgress | null | undefined,
): SizeText | null {
  if (!progress || progress.total <= 0) return null
  const unit = progress.total >= 1e6 ? 'MB' : 'kB'
  const divisor = unit === 'MB' ? 1e6 : 1e3
  const decimals = unit === 'MB' && progress.total < 100e6 ? 1 : 0
  const text = (bytes: number) => (bytes / divisor).toFixed(decimals)
  const done = Math.max(0, Math.min(progress.done, progress.total))
  return { done: text(done), total: text(progress.total), unit }
}
