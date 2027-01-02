<script setup lang="ts">
/**
 * "Mit einer Vault verknüpfen" on the landing page (spec 024, user story 5, FR-023 to FR-025): the
 * new installation enters the code a main device shows, gives this device a name and the new vault
 * its own passphrase. The vault is created here and stays only when the link finishes; nothing is
 * created before the user chose to link, so there is no vault to leave behind (FR-025). The
 * passphrase never leaves this device. A main device that uses its own Nostr-Relays or iroh-Relays
 * cannot tell a new installation about them, so the form takes them: only the ones added here are
 * listed, the built-in ones are always in use and need no row.
 *
 * Spec 127 (user story 5): the sheet has three steps. `start` offers the scan and, quieter, the entry
 * by hand; `form` asks for what is left, after a scan only the passphrase; then the link runs. When
 * it is finished the backend opens the vault with the passphrase it was started with, and the
 * person is inside without entering it again. Nothing is started by a scan alone (spec 085).
 */
import { toast } from 'vue-sonner'
import { errorKey, openErrorKey } from '~/lib/onboarding/errorKey'
import { isLinkTextInput, serversTakenOver } from '~/lib/sync/linkForm'
import type { LinkJoinState } from '@bindings/LinkJoinState'

interface Props {
  open: boolean
  /** A paused link the person went on with from the start page (spec 106): the sheet follows it
   * instead of asking for a code. */
  resumed?: LinkJoinState | null
  /** A start-page resume is in flight; keep status events until its initial snapshot arrives. */
  resuming?: boolean
}

const props = withDefaults(defineProps<Props>(), {
  resumed: null,
  resuming: false,
})
const emit = defineEmits<{
  'update:open': [value: boolean]
  /** The link finished and its vault is open. */
  opened: [name: string]
  /** The link finished, but its vault could not be opened: it is unlocked like any other. */
  linked: [name: string]
}>()

const { t } = useI18n()
const {
  joinStartAsync,
  joinCancelAsync,
  joinOpenAsync,
  suggestedDeviceNameAsync,
  onJoinState,
  parseTextAsync,
} = useDeviceLink()

/** What shows while no link runs. */
const step = ref<'start' | 'form'>('start')
/** The data are entered by hand: the form has a field for the code. */
const byHand = ref(false)

const code = ref('')
const vaultName = ref('')
const defaultDeviceName = t('onboarding.firstOpen.device.defaultName')
const deviceName = ref(defaultDeviceName)
const passphrase = ref('')
const passphraseConfirm = ref('')
const vaultNameError = ref<string | undefined>(undefined)
const deviceNameError = ref<string | undefined>(undefined)
watch(vaultName, () => (vaultNameError.value = undefined))
watch(deviceName, () => (deviceNameError.value = undefined))
/** The servers added here, and the ones of both kinds, built-in or added, switched off. */
const nostrRelays = ref<string[]>([])
const irohRelays = ref<string[]>([])
const disabledRelays = ref<string[]>([])
const submitting = ref(false)
/** The finished link's vault is being opened, which goes on when the sheet is closed. */
const openingLinked = ref(false)
/** The servers came with a link text, not from the person's own input. */
const serversFromLink = ref(false)
/** The accordion with the servers is open. */
const serversOpen = ref(false)
/** The camera preview of a desktop is showing. */
const scannerOpen = ref(false)
const {
  state,
  running,
  stateKind,
  transferProgress,
  paused,
  reconnecting,
  remoteId,
} = useLinkJoinState(props, onJoinState)
const {
  fields,
  discardPendingRead,
  readLinkText,
  onFocusOut,
  onScan,
  acceptScanned,
} = useLinkFormText(
  {
    code,
    vaultName,
    nostrRelays,
    irohRelays,
    disabledRelays,
    serversFromLink,
    serversOpen,
    scannerOpen,
  },
  parseTextAsync,
)

// The name the system knows is a better suggestion than the general one; a failed read keeps that.
onMounted(async () => {
  try {
    const suggested = await suggestedDeviceNameAsync()
    if (suggested && deviceName.value === defaultDeviceName)
      deviceName.value = suggested
  } catch (e: unknown) {
    console.error('[link] reading the name of this device failed', e)
  }
})

/** Counts the resets, so that what ends later can tell whether the sheet is still the same. */
let sheetRun = 0

/** Back to the first step. The name of this device stays: it does not depend on the code. */
function reset() {
  sheetRun += 1
  discardPendingRead()
  step.value = 'start'
  byHand.value = false
  code.value = ''
  vaultName.value = ''
  passphrase.value = ''
  passphraseConfirm.value = ''
  vaultNameError.value = undefined
  deviceNameError.value = undefined
  nostrRelays.value = []
  irohRelays.value = []
  disabledRelays.value = []
  serversFromLink.value = false
  serversOpen.value = false
  scannerOpen.value = false
  state.value = null
}

function onManual() {
  // A scan still being read must not fill the form the person types into.
  discardPendingRead()
  scannerOpen.value = false
  byHand.value = true
  step.value = 'form'
}

async function onScanned(text: string): Promise<boolean> {
  const taken = await acceptScanned(text)
  if (taken) step.value = 'form'
  return taken
}

// Closing the sheet ends a link in progress; its vault is removed (FR-025).
let closeRequested = false
let cancelOnClose: Promise<void> | undefined

watch(
  () => props.open,
  (isOpen) => {
    closeRequested = !isOpen
    if (isOpen) return
    if (running.value) {
      cancelOnClose = joinCancelAsync().finally(() => {
        cancelOnClose = undefined
        if (!props.open) reset()
      })
      return
    }
    reset()
  },
)

const canSubmit = computed(
  () =>
    code.value.trim().length > 0 &&
    vaultName.value.length > 0 &&
    passphrase.value.length >= 8 &&
    passphrase.value === passphraseConfirm.value &&
    !submitting.value,
)

async function onSubmit() {
  if (!canSubmit.value) return
  if (isLinkTextInput(code.value)) {
    if (!(await readLinkText())) return
  }
  if (deviceName.value.trim() === '') {
    deviceNameError.value = t('onboarding.link.deviceNameMissing')
    return
  }
  submitting.value = true
  // Shown from the first moment, so an event that arrives before `joinStartAsync` returns is not lost.
  state.value = { state: 'searching' }
  try {
    const started = await joinStartAsync({
      code: code.value,
      vaultName: vaultName.value,
      deviceName: deviceName.value.trim(),
      passphrase: passphrase.value,
      servers:
        nostrRelays.value.length ||
        irohRelays.value.length ||
        disabledRelays.value.length
          ? {
              nostrRelays: nostrRelays.value,
              irohRelays: irohRelays.value,
              disabled: disabledRelays.value,
            }
          : undefined,
    })
    if (closeRequested) {
      await cancelOnClose
      await joinCancelAsync()
      return
    }
    // An event may already have moved on; only the first state is replaced.
    if (state.value?.state === 'searching') state.value = started
    // The passphrase is only needed to create the vault; do not keep it in the form.
    passphrase.value = ''
    passphraseConfirm.value = ''
  } catch (e: unknown) {
    state.value = null
    const { kind, reason } = (e as { kind?: string; reason?: string }) ?? {}
    if (kind === 'NameConflict') {
      vaultNameError.value = t('onboarding.link.vaultNameTaken')
      return
    }
    // An invalid server says which one; every other kind has its own text.
    toast.error(
      kind === 'InvalidInput' && reason
        ? reason
        : t(`errors.${errorKey(e)}`, t('errors.openFailed')),
    )
  } finally {
    submitting.value = false
  }
}

async function onCancel() {
  await joinCancelAsync()
}

/**
 * The link is finished: into the vault, without asking for the passphrase again (FR-019). If that
 * fails, the vault is there all the same and opens like any other.
 */
async function openLinkedAsync(name: string) {
  const run = sheetRun
  openingLinked.value = true
  try {
    const info = await joinOpenAsync()
    emit('opened', info.name)
  } catch (e: unknown) {
    const key = openErrorKey(e) ?? errorKey(e)
    toast.error(t(`errors.${key}`, t('errors.openFailed')), { id: 'link-open' })
    emit('linked', name)
  } finally {
    openingLinked.value = false
  }
  // Closed and opened again while the vault opened: that sheet is not this one's to close.
  if (run === sheetRun) emit('update:open', false)
}

watch(state, (now, before) => {
  if (now?.state === 'done' && before?.state !== 'done')
    void openLinkedAsync(now.vaultName)
})

/** What the drawer is about; a new title makes a step read as a new drawer. */
const title = computed(() => {
  if (state.value !== null) return t('onboarding.link.progressTitle')
  return step.value === 'start'
    ? t('onboarding.link.title')
    : t('onboarding.link.formTitle')
})

defineExpose({ openingLinked })
</script>

<template>
  <UiDrawerModal
    :open="props.open"
    :title="title"
    @update:open="$emit('update:open', $event)"
  >
    <template #content>
      <OnboardingLinkStart
        v-if="state === null && step === 'start'"
        v-model:scanner-open="scannerOpen"
        :accept="onScanned"
        @scan="onScan"
        @manual="onManual"
      />
      <OnboardingLinkForm
        v-else-if="state === null"
        v-model:code="code"
        v-model:vault-name="vaultName"
        v-model:device-name="deviceName"
        v-model:passphrase="passphrase"
        v-model:passphrase-confirm="passphraseConfirm"
        v-model:nostr-relays="nostrRelays"
        v-model:iroh-relays="irohRelays"
        v-model:disabled-relays="disabledRelays"
        v-model:servers-from-link="serversFromLink"
        v-model:servers-open="serversOpen"
        :by-hand="byHand"
        :taken-over="serversTakenOver(fields())"
        :vault-name-error="vaultNameError"
        :device-name-error="deviceNameError"
        @submit="onSubmit"
        @focusout="onFocusOut"
      />

      <div
        v-else
        class="flex flex-col items-center gap-3 px-6 py-6 text-center"
        role="status"
        data-testid="link-progress"
        :data-state="stateKind"
      >
        <template v-if="running">
          <LinkTransfer
            v-if="stateKind === 'transferring' || paused"
            :progress="transferProgress"
            :remote-id="remoteId"
            :paused="paused"
            :reconnecting="reconnecting"
            :label="t('onboarding.link.state.transferring')"
            @cancel="onCancel"
          />
          <template v-else>
            <Icon name="lucide:loader-circle" class="size-8 animate-spin" />
            <p class="font-medium">
              {{ t(`onboarding.link.state.${stateKind}`) }}
            </p>
          </template>
          <p
            v-if="stateKind === 'searching'"
            class="text-sm text-muted-foreground"
          >
            {{ t('onboarding.link.searchingHint') }}
          </p>
        </template>
        <template v-else-if="stateKind === 'done'">
          <Icon name="lucide:loader-circle" class="size-8 animate-spin" />
          <p class="font-medium">{{ t('onboarding.link.opening') }}</p>
        </template>
        <template v-else-if="stateKind === 'failed'">
          <Icon name="lucide:circle-alert" class="size-8 text-destructive" />
        </template>
      </div>
    </template>
    <!-- No footer where there is nothing to choose: on the first step, while a paused link shows its own
         button to give up, and while the vault opens. -->
    <template
      v-if="
        state === null
          ? step === 'form'
          : (running && !paused) || stateKind === 'failed'
      "
      #footer
    >
      <template v-if="state === null">
        <UiButton
          form="link-form"
          type="submit"
          :disabled="!canSubmit"
          :loading="submitting"
          class="w-full sm:order-2 sm:flex-1"
          data-testid="link-submit"
        >
          {{ t('onboarding.link.submit') }}
        </UiButton>
        <UiButton
          type="button"
          variant="outline"
          class="w-full sm:order-1 sm:w-auto"
          data-testid="link-form-back"
          @click="reset"
        >
          {{ t('onboarding.link.back') }}
        </UiButton>
      </template>
      <UiButton
        v-else-if="running"
        variant="outline"
        class="w-full"
        @click="onCancel"
      >
        {{ t('onboarding.link.cancel') }}
      </UiButton>
      <!-- A code is good for one link only, so a new try begins with a new one. -->
      <UiButton v-else class="w-full" data-testid="link-retry" @click="reset">
        {{ t('onboarding.link.retry') }}
      </UiButton>
    </template>
  </UiDrawerModal>
</template>
