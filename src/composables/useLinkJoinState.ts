import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { toast } from 'vue-sonner'
import type { LinkJoinState } from '@bindings/LinkJoinState'

/**
 * The state of a link the joining installation follows (spec 024, user story 5; spec 106): the
 * state events of the backend, a paused link the person went on with from the start page, how far
 * the transfer has come, and the toast that ends a link. `state` is `null` while the form is shown.
 */
export function useLinkJoinState(
  props: Readonly<{ resumed: LinkJoinState | null; resuming: boolean }>,
  onJoinState: (handler: (state: LinkJoinState) => void) => Promise<() => void>,
) {
  const { t } = useI18n()

  /** `null` while the form is shown. */
  const state = ref<LinkJoinState | null>(null)
  let pendingResumeState: LinkJoinState | null = null
  // A link that goes on from the start page shows from its state on, as one started here does.
  watch(
    () => props.resumed,
    (next) => {
      if (next !== null) {
        state.value = pendingResumeState ?? next
        pendingResumeState = null
      }
    },
    { immediate: true },
  )
  watch(
    () => props.resuming,
    (next) => {
      if (next) {
        pendingResumeState = null
        state.value = null
      } else if (props.resumed === null) {
        pendingResumeState = null
      }
    },
  )

  const running = computed(
    () =>
      state.value !== null &&
      state.value.state !== 'done' &&
      state.value.state !== 'failed',
  )

  // Keep template expressions narrowed when vue-tsc checks the ref across branches.
  const stateKind = computed(() => state.value?.state ?? '')
  const doneVaultName = computed(() => {
    const current = state.value
    return current?.state === 'done' ? current.vaultName : ''
  })
  /** While the vault goes over, or the link waits to go on: how far it has come; otherwise `null`. */
  const transferProgress = computed(() => {
    const current = state.value
    return current?.state === 'transferring' || current?.state === 'paused'
      ? current.progress
      : null
  })
  /** The link broke off and waits to be continued (spec 106). */
  const paused = computed(() => state.value?.state === 'paused')
  // Back from standby, the first try need not wait out the rest of a pause.
  useLinkResumeOnReturn(() => paused.value)
  /** A try to continue runs now. */
  const reconnecting = computed(() => {
    const current = state.value
    return current?.state === 'paused' && current.reconnecting
  })
  /** The main device's endpoint id once connected, for the connection info. */
  const remoteId = computed(() => {
    const current = state.value
    return current?.state === 'transferring' ||
      current?.state === 'paused' ||
      current?.state === 'waiting_for_confirmation'
      ? current.remoteId
      : null
  })
  const failureReason = computed(() => {
    const current = state.value
    return current?.state === 'failed' ? current.reason : 'openFailed'
  })

  // The end of a link shows as a toast; the sheet keeps the button that goes on from there.
  watch(stateKind, (kind) => {
    // A link that cannot be continued is not an error of this device: one fixed toast, and the
    // button to start again with a new code stays (spec 106, FR-013).
    if (kind === 'failed' && failureReason.value === 'cannot_continue')
      toast.error(t('link.cannotContinue'), {
        id: 'link-cannot-continue',
        description: t('onboarding.link.failedHint'),
      })
    else if (kind === 'failed')
      toast.error(t(`onboarding.link.failed.${failureReason.value}`), {
        description: t('onboarding.link.failedHint'),
      })
    else if (kind === 'done')
      toast.success(t('onboarding.link.done', { name: doneVaultName.value }), {
        description: t('onboarding.link.doneHint'),
      })
  })

  let stopListening: (() => void) | undefined
  onMounted(async () => {
    stopListening = await onJoinState((next) => {
      if (state.value !== null) state.value = next
      else if (props.resuming) pendingResumeState = next
    })
  })
  onBeforeUnmount(() => stopListening?.())

  return {
    state,
    running,
    stateKind,
    transferProgress,
    paused,
    reconnecting,
    remoteId,
  }
}
