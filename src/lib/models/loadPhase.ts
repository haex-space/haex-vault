// The phases a model load reports (spec 002 FR-015b, spec 113): which text names one and whether the
// person may end the wait. Pure, so `scripts/check-model-checks.ts` can test it without the store.

/** The i18n key of the status line for a load phase, or `null` when nothing is loading. */
export function loadingLabelKey(phase: string | null): string | null {
  if (!phase || phase === 'ready') return null
  switch (phase) {
    case 'connecting':
      return 'chat.loading.connecting'
    case 'cuda-jit-warmup':
      return 'chat.loading.cudaJitWarmup'
    case 'checking':
      return 'chat.loading.checking'
    default:
      return 'chat.loading.loading'
  }
}

/** Whether the status line offers "Skip": only while the checks of a new model run (spec 113 FR-019). */
export function canSkipChecks(phase: string | null): boolean {
  return phase === 'checking'
}
