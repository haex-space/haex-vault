// What the workspace asks a person on the first open (spec 104). Pure, so
// `scripts/check-first-open.ts` runs it without vue.

/** The vault-wide preference that records the contact card was asked once (answered or skipped). */
export const CONTACT_CARD_PREF = 'onboarding.contact_card'

/** The steps of the first-open drawer, in the order they are asked. */
export type FirstOpenStep = 'contact' | 'device'

/** What the backend knows about this vault and this device when the workspace opens. */
export interface FirstOpenFacts {
  /** This device has an alias: it was named when it was linked, or in this drawer. */
  deviceNamed: boolean
  /** The contact card was asked in this vault already (it syncs to every device). */
  contactCardAsked: boolean
  /** The own contact "Ich" has a name. */
  ownContactNamed: boolean
  /** The devices of the vault, this one included. */
  deviceCount: number
}

/**
 * The steps still to ask.
 *
 * - The device name is asked on every device that has none (FR-001).
 * - The contact card is asked once per vault, on the very first open: a new vault on its first
 *   device, never on a device that joins one (FR-002). Another device already in the vault, a name
 *   already on the own contact, or an earlier answer or skip each rule it out. A device that was
 *   named before (an older vault, a link) is not on its first open either.
 */
export function firstOpenSteps(facts: FirstOpenFacts): FirstOpenStep[] {
  const steps: FirstOpenStep[] = []
  const veryFirstOpen =
    !facts.deviceNamed &&
    facts.deviceCount <= 1 &&
    !facts.contactCardAsked &&
    !facts.ownContactNamed
  if (veryFirstOpen) steps.push('contact')
  if (!facts.deviceNamed) steps.push('device')
  return steps
}
