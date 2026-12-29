// Which control a direction leads to (spec 131): by where the controls are on the screen.

export type Box = { left: number; top: number; right: number; bottom: number }
export type Direction = 'up' | 'down' | 'left' | 'right'

const centerX = (box: Box) => (box.left + box.right) / 2
const centerY = (box: Box) => (box.top + box.bottom) / 2

/** The index of the candidate to move to from `from`, or `null` when none lies that way. */
export function nearestInDirection(
  from: Box,
  candidates: readonly Box[],
  direction: Direction,
): number | null {
  const vertical = direction === 'up' || direction === 'down'
  const forward = direction === 'down' || direction === 'right' ? 1 : -1
  let best: number | null = null
  let bestScore = Infinity
  candidates.forEach((to, index) => {
    const along = vertical
      ? centerY(to) - centerY(from)
      : centerX(to) - centerX(from)
    if (along * forward <= 1) return
    // How far the two miss each other across the direction; 0 when they overlap.
    const miss = vertical
      ? Math.max(0, to.left - from.right, from.left - to.right)
      : Math.max(0, to.top - from.bottom, from.top - to.bottom)
    const across = vertical
      ? Math.abs(centerX(to) - centerX(from))
      : Math.abs(centerY(to) - centerY(from))
    // In a column the next row comes first; in a row a control of the same row does.
    const score = Math.abs(along) + miss * (vertical ? 0.3 : 4) + across * 0.01
    if (score < bestScore) {
      best = index
      bestScore = score
    }
  })
  return best
}
