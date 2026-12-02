// Whether the devices view should tell the person that their devices cannot find each other
// (spec 105, FR-007, research R10). Pure, so the rule is testable alone.

/** How long no other device may have been reachable before the hint shows. */
export const PEERS_LOST_AFTER_MS = 10 * 60_000

/** The fields of a device this module reads; `VaultDevice` has them. */
export type PeerFacts = {
  isCurrent: boolean
  online: boolean
  /** Milliseconds since the epoch; `null` when this device knows of no time. */
  lastSeen: number | null
  problem: string | null
}

/**
 * The hint shows when another device exists and none of the others is reachable: no session is open
 * with one, and for each the later of its last seen time and the session start lies more than ten
 * minutes back. The session start counts so that a vault opened a minute ago does not complain
 * before the devices had time to meet. A device with a problem (an incompatible version, a duplicate)
 * has its own notice and is not one that "is not found".
 */
export function peersLost(
  devices: readonly PeerFacts[],
  nowMs: number,
  sessionStartMs: number,
): boolean {
  const others = devices.filter(
    (device) => !device.isCurrent && device.problem === null,
  )
  if (others.length === 0) return false
  return others.every(
    (device) =>
      !device.online &&
      nowMs - Math.max(device.lastSeen ?? 0, sessionStartMs) >
        PEERS_LOST_AFTER_MS,
  )
}
