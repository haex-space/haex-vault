import type { UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type {
  DelegateConnectProgressEvent,
  DelegateVendor,
  Provider,
} from '~/composables/useProviders'
import { signInEnd } from '~/lib/providers/signInEnd'

interface DelegateSignInState {
  connecting: boolean
  submitting: boolean
  awaitingCode: boolean
  progressUrl: string | null
  progressCode: string | null
  codeInput: string
  signInOpen: boolean
  emailOpen: boolean
  emailInput: string
  /** The accounts there were when a sign-in for a new one began. */
  before: string[]
  /** The account this device reported as signed in by that sign-in. */
  finishedId?: string
}

/** Per account (or the new one of a vendor), what listens for the end of its sign-in while its view may be closed. */
const signInListeners = new Map<string, UnlistenFn>()

/**
 * Everything one CLI vendor's view needs (spec 121 research R3), drawn out of the old list component
 * that held it for all three vendors in six maps: the stored provider of the vendor, the state of a
 * sign-in (link, code, e-mail), and the actions connect, submit the code or e-mail, refresh the
 * models and remove. The tools of the vault come with it (`cliTools`, spec 094) so that the view
 * reads the install and the connection from one place.
 *
 * With `accountId` the view is that account's; without it the view is the vendor's, where a sign-in
 * adds an account and the view is then replaced by the new account's.
 *
 * Call it once per open view: it listens to the connect progress of the app while it is mounted and
 * cancels a waiting Abacus sign-in when the view goes away. A failed step is a toast; the new state
 * is the feedback of a success (there is no success line).
 */
export function useDelegateVendor(vendor: DelegateVendor, accountId?: string) {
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
  const removeProgram = useActionOrThrow('settings.delegate.removeProgram')
  const signOut = useActionOrThrow('settings.provider.signOut')

  const router = useTabRouter()
  /** The accounts of this vendor the vault holds, and the one of this view. */
  const accounts = ref<Provider[]>([])
  const provider = computed(
    () => accounts.value.find((account) => account.id === accountId) ?? null,
  )
  const loading = ref(true)
  // Keep the active challenge when the person leaves and reopens this vendor's route.
  const signIn = useState<DelegateSignInState>(
    `delegate-sign-in:${vendor}:${accountId ?? 'new'}`,
    () => ({
      connecting: false,
      submitting: false,
      awaitingCode: false,
      progressUrl: null,
      progressCode: null,
      codeInput: '',
      signInOpen: false,
      emailOpen: false,
      emailInput: '',
      before: [],
    }),
  )
  const connecting = toRef(signIn.value, 'connecting')
  /** A submitted code is being exchanged: the button shows it, since the program may take a while. */
  const submitting = toRef(signIn.value, 'submitting')
  const awaitingCode = toRef(signIn.value, 'awaitingCode')
  const progressUrl = toRef(signIn.value, 'progressUrl')
  const progressCode = toRef(signIn.value, 'progressCode')
  const codeInput = toRef(signIn.value, 'codeInput')
  /** "Refresh models" (spec 012 FR-022): re-fetches the models and their capabilities, no new sign-in. */
  const refreshing = ref(false)
  /** The sign-in of a vendor needs more room than a row has: it opens in a dialog of its own. */
  const signInOpen = toRef(signIn.value, 'signInOpen')
  /** A vendor that signs in with the account's own credentials asks for the e-mail address first. */
  const emailOpen = toRef(signIn.value, 'emailOpen')
  const emailInput = toRef(signIn.value, 'emailInput')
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
      accounts.value = (await listAsync()).filter(
        (p) => p.kind === 'cli_delegate' && p.adapter === vendor,
      )
    } catch (e) {
      toast.error(`${t('errors.prefLoadFailed')}: ${errString(e)}`)
    } finally {
      loading.value = false
    }
  }

  const listenerKey = `${vendor}:${accountId ?? 'new'}`

  function stopListening() {
    signInListeners.get(listenerKey)?.()
    signInListeners.delete(listenerKey)
  }

  /**
   * Follows a sign-in to its end, also when it ends after the view was left. For a new account it
   * remembers which one was written. Only this device's own report counts, not a synced row.
   */
  async function watchSignInAsync() {
    const state = signIn.value
    state.before = accounts.value.map((account) => account.id)
    state.finishedId = undefined
    stopListening()
    const stop = await onDelegateConnectProgress((event) => {
      if (event.vendor !== vendor) return
      const end = signInEnd(event, accountId, state.before)
      if (end?.kind === 'added') state.finishedId = end.id
      else if (end) {
        resetSignIn()
        connecting.value = false
      }
    })
    signInListeners.set(listenerKey, stop)
  }

  /** The new account of a sign-in that finished while no view was open: its page replaces this one. */
  function openFinishedSignIn() {
    const { connecting: open, finishedId } = signIn.value
    if (!accountId && open && finishedId) finishNewAccount(finishedId)
  }

  function finishNewAccount(id: string) {
    signIn.value.finishedId = undefined
    stopListening()
    resetSignIn()
    connecting.value = false
    router.replace(`/ai/providers/${id}`)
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
      await watchSignInAsync()
      const result = (await connect({
        vendor,
        name: label.value,
        providerId: accountId,
      })) as {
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
      await watchSignInAsync()
      await connect({
        vendor,
        name: label.value,
        providerId: accountId,
        email,
      })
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
      await submitCode({ code: codeInput.value })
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

  /**
   * Signs the vendor out (spec 121 FR-010): the credentials and cached models go, the program and
   * the provider stay. The row says "not signed in" afterwards; a refusal (a request or a sign-in
   * is running) is a toast and nothing changes.
   */
  async function onSignOut() {
    if (!provider.value) return
    removing.value = true
    try {
      await signOut({ providerId: provider.value.id })
    } catch (e) {
      toast.error(errString(e), { id: `cli-delegate-sign-out-${vendor}` })
    } finally {
      await reloadAsync(true)
      removing.value = false
    }
  }

  /** Removes this account: its sign-in and its models. The program stays. */
  async function onRemove() {
    if (!accountId) return
    removing.value = true
    try {
      await removeDelegate({ providerId: accountId })
      router.replace('/ai/providers')
    } catch (e) {
      toast.error(errString(e), { id: `cli-delegate-remove-${vendor}` })
      await reloadAsync(true)
    } finally {
      removing.value = false
    }
  }

  /** Removes the vendor's program from this vault. The accounts stay. */
  async function onRemoveProgram() {
    removing.value = true
    try {
      await removeProgram({ vendor })
    } catch (e) {
      toast.error(errString(e), { id: `cli-tool-remove-${vendor}` })
    } finally {
      await cliTools.refreshAsync()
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

  let disposed = false

  async function onProgress(event: DelegateConnectProgressEvent) {
    if (event.vendor !== vendor) return
    // The sign-in of a new account names its account only once it has succeeded.
    if (!accountId && event.status === 'success') {
      const end = signInEnd(event, accountId, signIn.value.before)
      if (signIn.value.connecting && end?.kind === 'added') {
        finishNewAccount(end.id)
      }
      return
    }
    if (event.providerId !== accountId) return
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
  }

  // Only the newest of overlapping reads counts: an older one may answer last.
  let unverifiedRead = 0
  async function loadUnverifiedAsync() {
    const read = ++unverifiedRead
    let answer: Awaited<ReturnType<typeof unverifiedApprovalsAsync>> = []
    try {
      answer = await unverifiedApprovalsAsync()
    } catch {
      // Nothing known: nothing is marked.
    }
    if (read === unverifiedRead) unverifiedApprovals.value = answer
  }
  // The answer depends on the version in use and on the agent profile (spec 122 FR-010).
  watch(() => cliTools.statusOf(vendor)?.installedVersion, loadUnverifiedAsync)
  onVaultTablesChanged(['haex_agent_profile*'], loadUnverifiedAsync)

  onMounted(async () => {
    // Acquire both subscriptions before awaiting reads, so a connection cannot emit its initial
    // progress before this view starts listening. Late completions are released after disposal.
    const startPromise = cliTools.startAsync()
    void startPromise.then(
      () => {
        if (disposed) cliTools.stop()
      },
      (error) => {
        if (!disposed) connectFailed(errString(error))
      },
    )
    void onDelegateConnectProgress(onProgress).then(
      (stop) => {
        if (disposed) stop()
        else unlisten = stop
      },
      (error) => {
        if (!disposed) connectFailed(errString(error))
      },
    )

    await reloadAsync()
    if (disposed) return
    openFinishedSignIn()
    await loadUnverifiedAsync()
  })

  onVaultTablesChanged(['providers'], async () => {
    await reloadAsync(true)
    // Removed elsewhere, on another device say: there is nothing left to show.
    if (accountId && !disposed && !provider.value) {
      router.replace('/ai/providers')
    }
  })

  onBeforeUnmount(() => {
    disposed = true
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
    accounts,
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
    onSignOut,
    onRemove,
    onRemoveProgram,
  }
}
