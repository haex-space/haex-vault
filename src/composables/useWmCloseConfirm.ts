import { ref } from 'vue'
import type { CloseChoice, CloseGuardResult } from '../lib/wm/types.ts'

/** A `CloseGuardResult` (its `reasonKey`) is a valid `ConfirmationReason` — this is the broader
 * shape so workspace deletion (T040) can add its own unconditional "N windows will close" reason,
 * which has no guard/`confirmAsync` of its own, alongside any real guard results. */
export type ConfirmationReason = {
  reasonKey: string
  params?: Record<string, unknown>
  /** Answers that replace the single "close" button (spec 110 FR-030). */
  choices?: CloseChoice[]
}

type PendingConfirmation = {
  reasons: ConfirmationReason[]
  resolve: (confirmed: boolean) => void
}

/** Module-level singleton: only one confirmation is ever pending at a time (spec
 * 015-workspace-shell, T038). */
const pending = ref<PendingConfirmation | null>(null)

/** Requests confirmation for one or more reasons (FR-014/FR-021); resolves once the user decides.
 * `wm/CloseConfirm.vue` (mounted once, in `wm/Desktop.vue`) renders whatever this sets and
 * calls `resolvePending`. `CloseGuardResult[]` (its `confirmAsync` is simply not read here) is a
 * valid argument. While another confirmation is open (an agent's close action can arrive then),
 * the new request is declined, so the answer always belongs to what the dialog shows. */
export function requestConfirmation(
  reasons: ConfirmationReason[] | CloseGuardResult[],
): Promise<boolean> {
  if (pending.value) return Promise.resolve(false)
  return new Promise((resolve) => {
    pending.value = { reasons, resolve }
  })
}

export function usePendingCloseConfirmation() {
  return pending
}

export function resolvePending(confirmed: boolean) {
  pending.value?.resolve(confirmed)
  pending.value = null
}
