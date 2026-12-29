// Which pages a person gets and where they stand in them (spec 127, data-model.md). Pure, so
// `scripts/check-onboarding-pages.ts` runs it without vue.

import type { FirstOpenStep } from './firstOpen.ts'

export type OnboardingPageId =
  'welcome' | 'permissions' | 'vault' | FirstOpenStep | 'finish'

export interface OnboardingPageFacts {
  /** From the first start on; `false` when a vault only still has a name to ask. */
  onboarding: boolean
  /** The system has permissions to grant. */
  hasPermissions: boolean
  /** The names still to ask when the vault opened; `null` while no vault is open. */
  openSteps: readonly FirstOpenStep[] | null
}

/**
 * The pages, in order. Made once when the vault opens and then kept: a saved or skipped name
 * changes the page a person is on, not how many there are (research R8).
 */
export function onboardingPages(
  facts: OnboardingPageFacts,
): OnboardingPageId[] {
  if (!facts.onboarding) return [...(facts.openSteps ?? [])]
  return [
    'welcome',
    ...(facts.hasPermissions ? (['permissions'] as const) : []),
    'vault',
    // Before a vault is open nobody can know its names; both are counted.
    ...(facts.openSteps ?? (['contact', 'device'] as const)),
    'finish',
  ]
}

/** "Step 2 of 6" for a page of the list; `null` for a page that is not in it. */
export function pagePosition(
  pages: readonly OnboardingPageId[],
  page: OnboardingPageId,
): { step: number; total: number } | null {
  const index = pages.indexOf(page)
  return index < 0 ? null : { step: index + 1, total: pages.length }
}
