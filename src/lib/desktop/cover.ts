/**
 * The apps covered while an agent without the right to read passwords sees the screen (spec 126
 * FR-017): both show entries of the password manager.
 */
const COVERED = new Set(['system.passwords', 'system.wallet'])

export function coveredForAgent(appId: string): boolean {
  return COVERED.has(appId)
}
