// The matcher behind `scripts/check-old-neutral-names.ts` (spec 116, FR-011): the old neutral class and
// variable names the layer no longer has. Kept apart from the tests so no test code sits in a production file.

const PREFIX =
  'bg|text|border|ring|ring-offset|outline|from|via|to|fill|stroke|divide|shadow|decoration|caret|placeholder'
/** A utility class with an old neutral name; variants (`hover:`, `dark:`) and `/opacity` do not matter. */
const OLD_CLASS = new RegExp(
  `(?<![A-Za-z0-9_-])(?:${PREFIX})-(?:sidebar-)?accent(?:-foreground)?(?![A-Za-z0-9_-])`,
  'g',
)
/** The variables behind them. */
const OLD_VAR = /var\(--(?:sidebar-)?accent(?:-foreground)?[,)]/g

export interface Finding {
  line: number
  text: string
}

/** Every use of an old neutral name in `source`, one finding per match with its 1-based line. */
export function findOldNeutralNames(source: string): Finding[] {
  const found: Finding[] = []
  source.split('\n').forEach((content, index) => {
    for (const pattern of [OLD_CLASS, OLD_VAR]) {
      for (const match of content.matchAll(pattern)) {
        found.push({ line: index + 1, text: match[0] })
      }
    }
  })
  return found
}
