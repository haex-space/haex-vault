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

/** What a paused link shows (spec 106, user story 3): where it stopped and what it waits for. */
export interface PausedText {
  /** Whole percent where the transfer stopped, `null` while the total is not known. */
  percent: number | null
  /** The other device's name; `null` when it is not known (the new device never learns the main
   * device's name before the link ends). */
  name: string | null
  /** `waiting` until a try runs, `reconnecting` while one does. */
  hint: 'waiting' | 'reconnecting'
}

/**
 * The standing state of a paused link. The percent is the one of the transfer itself, so after a
 * continuation, whose progress starts where the break left it, it does not fall back.
 */
export function pausedText(
  progress: LinkProgress | null | undefined,
  name: string | null | undefined,
  reconnecting: boolean,
): PausedText {
  const trimmed = name?.trim() ?? ''
  return {
    percent: linkPercent(progress),
    name: trimmed === '' ? null : trimmed,
    hint: reconnecting ? 'reconnecting' : 'waiting',
  }
}
