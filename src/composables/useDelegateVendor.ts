import type { UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type { DelegateVendor, Provider } from '~/composables/useProviders'

/**
 * Everything one CLI vendor's view needs (spec 121 research R3), drawn out of the old list component
 * that held it for all three vendors in six maps: the stored provider of the vendor, the state of a
 * sign-in (link, code, e-mail), and the actions connect, submit the code or e-mail, refresh the
 * models and remove. The tools of the vault come with it (`cliTools`, spec 094) so that the view
 * reads the install and the connection from one place.
 *
 * Call it once per open view: it listens to the connect progress of the app while it is mounted and
 * cancels a waiting Abacus sign-in when the view goes away. A failed step is a toast; the new state
 * is the feedback of a success (there is no success line).
 */
export function useDelegateVendor(vendor: DelegateVendor) {
  const { t } = useI18n()
  const { errString } = useErrorString()
  const {
    listAsync,
    onDelegateConnectProgress,
    cancelConnectCliDelegateAsync,
    unverifiedApprovalsAsync,
  } = useProviders()
  // Spec 020 FR-024: provider writes run catalog actions (connect/submit are guardrails).
  const cliTools = useCliTools()
  const refreshModels = useActionOrThrow('settings.delegate.refreshModels')
  const connect = useActionOrThrow('settings.delegate.connectProvider')
  const submitCode = useActionOrThrow('settings.delegate.submitCode')
  const removeDelegate = useActionOrThrow('settings.delegate.remove')

  /** The stored provider of this vendor, when the vault has one. */
  const provider = ref<Provider | null>(null)
  const loading = ref(true)
  const connecting = ref(false)
  /** A submitted code is being exchanged: the button shows it, since the program may take a while. */
  const submitting = ref(false)
  const awaitingCode = ref(false)
  const progressUrl = ref<string | null>(null)
  const progressCode = ref<string | null>(null)
  const codeInput = ref('')
  /** "Refresh models" (spec 012 FR-022): re-fetches the models and their capabilities, no new sign-in. */
  const refreshing = ref(false)
  /** The sign-in of a vendor needs more room than a row has: it opens in a dialog of its own. */
  const signInOpen = ref(false)
  /** A vendor that signs in with the account's own credentials asks for the e-mail address first. */
  const emailOpen = ref(false)
  const emailInput = ref('')
  const removing = ref(false)
  /** The vendors that are not offered until their approvals are verified (spec 096 FR-010). */
  const unverifiedApprovals = ref<DelegateVendor[]>([])

  let unlisten: UnlistenFn | null = null

  const label = computed(() => t(`chat.model.delegate.${vendor}`))
  const asksForEmail = vendor === 'abacusai'
  const approvalsUnverified = computed(() =>
    unverifiedApprovals.value.includes(vendor),
  )

  /** A connect step failed; shown as a toast. */
  function connectFailed(reason: string) {
    toast.error(`${t('settings.cliDelegate.error')}: ${reason}`)
  }

  /** A `quiet` reload (after a change from elsewhere) keeps the shown provider until the new one is read. */
  async function reloadAsync(quiet = false) {
    if (!quiet) loading.value = true
    try {
      provider.value =
        (await listAsync()).find(
          (p) => p.kind === 'cli_delegate' && p.adapter === vendor,
        ) ?? null
    } catch (e) {
      toast.error(`${t('errors.prefLoadFailed')}: ${errString(e)}`)
    } finally {
      loading.value = false
    }
  }

  function resetSignIn() {
    awaitingCode.value = false
    signInOpen.value = false
    progressUrl.value = null
    progressCode.value = null
    codeInput.value = ''
  }

  /**
   * Re-fetches the connected provider's models. The chat page re-reads its model lists on mount, so
   * this needs no store coupling; on failure the stored capabilities stay untouched (the backend
   * keeps the old cache when a refresh fails).
   */
  async function onRefreshModels() {
    if (!provider.value) return
    refreshing.value = true
    try {
      await refreshModels({ providerId: provider.value.id })
    } catch (e) {
      toast.error(`${t('settings.cliDelegate.refreshFailed')}: ${errString(e)}`)
    } finally {
      refreshing.value = false
    }
  }

  /** The backend's code for a sign-in the person ended by closing the dialog. */
  function isSigninCancelled(e: unknown): boolean {
    return (
      typeof e === 'object' &&
      e !== null &&
      'reason' in e &&
      typeof e.reason === 'string' &&
      e.reason.startsWith('delegate.signin_cancelled')
    )
  }

  /** The backend's code for a sign-in code the program did not accept (`providers/connect.rs`). */
  function isCodeRejected(e: unknown): boolean {
    return (
      typeof e === 'object' &&
      e !== null &&
      'reason' in e &&
      typeof e.reason === 'string' &&
      e.reason.startsWith('cli_delegate.code_rejected')
    )
  }

  async function onConnect() {
    resetSignIn()
    if (asksForEmail) {
      emailOpen.value = true
      return
    }
    connecting.value = true
    try {
      const result = (await connect({ vendor, name: label.value })) as {
        status: string
      }
      if (result.status === 'awaiting_code') {
        awaitingCode.value = true
        signInOpen.value = true
      } else {
        await reloadAsync()
        connecting.value = false
      }
    } catch (e) {
      connectFailed(errString(e))
      connecting.value = false
    }
  }

  async function onSubmitEmail() {
    const email = emailInput.value.trim()
    if (!email || connecting.value) return
    emailOpen.value = false
    connecting.value = true
    try {
      await connect({ vendor, name: label.value, email })
      await reloadAsync()
    } catch (e) {
      // Closing the sign-in dialog ends the wait; that is the person's own choice, not a failure.
      if (!isSigninCancelled(e)) connectFailed(errString(e))
    } finally {
      resetSignIn()
      emailInput.value = ''
      connecting.value = false
    }
  }

  async function onSubmitCode() {
    if (!codeInput.value.trim() || submitting.value) return
    submitting.value = true
    try {
      await submitCode({ code: codeInput.value, name: label.value })
      await reloadAsync()
      awaitingCode.value = false
      connecting.value = false
      signInOpen.value = false
    } catch (e) {
      // A failed submit ends the flow: after a code that was not accepted the program waits for a
      // new sign-in, so the next try starts with "Connect" and a new link.
      resetSignIn()
      connecting.value = false
      if (isCodeRejected(e)) {
        toast.error(t('settings.cliDelegate.codeRejected'))
      } else {
        connectFailed(errString(e))
      }
    } finally {
      submitting.value = false
    }
  }

  /** Removes the vendor's program from this vault and cuts its connection. */
  async function onRemove() {
    removing.value = true
    try {
      await removeDelegate({ vendor })
      await reloadAsync(true)
      await cliTools.refreshAsync()
    } catch (e) {
      toast.error(errString(e), { id: `cli-tool-remove-${vendor}` })
      await Promise.all([reloadAsync(true), cliTools.refreshAsync()])
    } finally {
      removing.value = false
    }
  }

  // Closing the sign-in dialog while the service waits for the person ends that wait.
  if (asksForEmail) {
    watch(signInOpen, async (open) => {
      if (open || !connecting.value) return
      try {
        await cancelConnectCliDelegateAsync(vendor)
      } catch {
        // Nothing waits any more: the flow has ended by itself.
      }
    })
  }

  onMounted(async () => {
    await reloadAsync()
    try {
      unverifiedApprovals.value = await unverifiedApprovalsAsync()
    } catch {
      unverifiedApprovals.value = []
    }
    // The tools of this vault: a connect needs the vault's own installation (spec 094 FR-004).
    void cliTools.startAsync()
    unlisten = await onDelegateConnectProgress(async (event) => {
      if (event.vendor !== vendor) return
      if (
        event.status === 'awaiting_browser' ||
        event.status === 'awaiting_code'
      ) {
        progressUrl.value = event.url ?? null
        progressCode.value = event.code ?? null
        signInOpen.value = true
      } else if (event.status === 'success') {
        // Claude can complete on its own once the browser round-trip finishes, without any
        // submitCliDelegateCodeAsync call ever resolving: this event is the only signal for that case.
        awaitingCode.value = false
        signInOpen.value = false
        if (!asksForEmail) {
          connecting.value = false
          await reloadAsync()
        }
      } else if (event.status === 'error') {
        awaitingCode.value = false
        signInOpen.value = false
        // The sign-in of an account vendor reports its failure with the rejected call itself.
        if (event.message && !asksForEmail) {
          connectFailed(event.message)
          connecting.value = false
        }
      }
    })
  })

  onVaultTablesChanged(['providers'], () => reloadAsync(true))

  onBeforeUnmount(() => {
    unlisten?.()
    if (asksForEmail && connecting.value) {
      void cancelConnectCliDelegateAsync(vendor).catch(() => {
        // The flow may already have ended while this view was closing.
      })
    }
    cliTools.stop()
  })

  return {
    vendor,
    label,
    cliTools,
    provider,
    loading,
    connecting,
    submitting,
    awaitingCode,
    progressUrl,
    progressCode,
    codeInput,
    refreshing,
    signInOpen,
    emailOpen,
    emailInput,
    removing,
    approvalsUnverified,
    asksForEmail,
    reloadAsync,
    onConnect,
    onSubmitEmail,
    onSubmitCode,
    onRefreshModels,
    onRemove,
  }
}
