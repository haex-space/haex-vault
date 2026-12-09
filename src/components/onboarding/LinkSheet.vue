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
 * Spec 085: the main device's QR code (or the link it copies) carries the code, the vault's name
 * and those servers. A scan on a phone, a scan with the webcam, a paste or typing it fills the
 * form, and only the name of this device and the passphrase are left; the server blocks fold to
 * one line then. Nothing is started by a scan alone.
 *
 * Scanning is the way in, so the form shows the scan button, the vault's name and the passphrase
 * only. The code, the name of this device and the servers sit in one accordion, closed at first:
 * they are what a person without a camera, or with servers of their own, needs.
 */
import { toast } from 'vue-sonner'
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
  /** The link finished; the vault exists and can be unlocked. */
  linked: [name: string]
}>()

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const { joinStartAsync, joinCancelAsync, onJoinState, parseTextAsync } =
  useDeviceLink()

const code = ref('')
const vaultName = ref('')
const deviceName = ref(t('onboarding.firstOpen.device.defaultName'))
const passphrase = ref('')
const passphraseConfirm = ref('')
/** The servers added here, and the ones of both kinds, built-in or added, switched off. */
const nostrRelays = ref<string[]>([])
const irohRelays = ref<string[]>([])
const disabledRelays = ref<string[]>([])
const submitting = ref(false)
/** The servers came with a link text; the blocks fold to one line until the user opens them. */
const serversFromLink = ref(false)
const serversOpen = ref(false)
/** The accordion with the code, the name of this device and the servers is open. */
const moreOpen = ref(false)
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
    moreOpen,
    scannerOpen,
  },
  parseTextAsync,
)

function reset() {
  discardPendingRead()
  code.value = ''
  vaultName.value = ''
  deviceName.value = t('onboarding.firstOpen.device.defaultName')
  passphrase.value = ''
  passphraseConfirm.value = ''
  nostrRelays.value = []
  irohRelays.value = []
  disabledRelays.value = []
  serversFromLink.value = false
  serversOpen.value = false
  moreOpen.value = false
  scannerOpen.value = false
  state.value = null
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

/** Shown under the repeat field (red) once it holds something that differs from the passphrase. */
const confirmError = computed(() =>
  passphraseConfirm.value && passphraseConfirm.value !== passphrase.value
    ? t('onboarding.create.passphraseMismatch')
    : undefined,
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
  submitting.value = true
  // Shown from the first moment, so an event that arrives before `joinStartAsync` returns is not lost.
  state.value = { state: 'searching' }
  try {
    const started = await joinStartAsync({
      code: code.value,
      vaultName: vaultName.value,
      deviceName:
        deviceName.value.trim() || t('onboarding.firstOpen.device.defaultName'),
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
    // The backend names error kinds in PascalCase; the texts are keyed in camelCase.
    const { kind, reason } = (e as { kind?: string; reason?: string }) ?? {}
    const key = kind
      ? kind.charAt(0).toLowerCase() + kind.slice(1)
      : 'openFailed'
    // An invalid server says which one; every other kind has its own text.
    toast.error(
      kind === 'InvalidInput' && reason
        ? reason
        : t(`errors.${key}`, t('errors.openFailed')),
    )
  } finally {
    submitting.value = false
  }
}

async function onCancel() {
  await joinCancelAsync()
}

/** Back to the form after a failure. */
function onRetry() {
  state.value = null
}

function onOpenVault() {
  if (state.value?.state !== 'done') return
  const name = state.value.vaultName
  emit('update:open', false)
  emit('linked', name)
}
</script>

<template>
  <UiDrawerModal
    :open="props.open"
    :title="t('onboarding.link.title')"
    @update:open="$emit('update:open', $event)"
  >
    <template #content>
      <form
        v-if="state === null"
        id="link-form"
        class="space-y-4 px-6 py-2"
        @submit.prevent="onSubmit"
        @focusout="onFocusOut"
      >
        <UiButton
          v-if="!scannerOpen"
          type="button"
          variant="outline"
          class="w-full"
          data-testid="link-scan"
          @click="onScan"
        >
          <Icon name="lucide:scan-qr-code" class="size-4" />
          {{ t('onboarding.link.scan') }}
        </UiButton>
        <OnboardingLinkScanner
          v-if="scannerOpen"
          :accept="acceptScanned"
          @close="scannerOpen = false"
        />
        <p class="text-sm text-muted-foreground">
          {{ t('onboarding.link.intro') }}
        </p>
        <UiInput
          id="link-vault-name"
          v-model="vaultName"
          :label="t('onboarding.link.vaultName')"
          :labels="fieldLabels.input.value"
          autofocus
          data-testid="link-vault-name"
        />
        <div class="space-y-1.5">
          <UiInputPassword
            id="link-passphrase"
            v-model="passphrase"
            :label="t('onboarding.link.passphrase')"
            :labels="fieldLabels.password.value"
          />
          <p class="text-xs text-muted-foreground">
            {{ t('onboarding.link.passphraseHint') }}
          </p>
        </div>
        <UiInputPassword
          id="link-passphrase-confirm"
          v-model="passphraseConfirm"
          :label="t('onboarding.create.passphraseConfirm')"
          :error="confirmError"
          :labels="fieldLabels.password.value"
        />
        <details
          class="group rounded-xl border"
          :open="moreOpen"
          @toggle="moreOpen = ($event.target as HTMLDetailsElement).open"
        >
          <summary
            class="flex cursor-pointer list-none items-center gap-3 px-4 py-3 outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"
            data-testid="link-more"
          >
            <span class="min-w-0 flex-1 text-sm font-medium">
              {{ t('onboarding.link.more') }}
            </span>
            <Icon
              name="lucide:chevron-down"
              class="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180"
              :aria-hidden="true"
            />
          </summary>
          <div class="flex flex-col gap-4 border-t px-4 py-4">
            <UiInput
              id="link-code"
              v-model="code"
              :label="t('onboarding.link.code')"
              :labels="fieldLabels.input.value"
              autocomplete="off"
              spellcheck="false"
              class="font-mono uppercase"
              :placeholder="t('onboarding.link.codePlaceholder')"
              data-testid="link-code"
            />
            <UiInput
              id="link-device-name"
              v-model="deviceName"
              :label="t('onboarding.link.deviceName')"
              :labels="fieldLabels.input.value"
              data-testid="link-device-name"
            />
            <OnboardingLinkServerSettings
              v-model:nostr-relays="nostrRelays"
              v-model:iroh-relays="irohRelays"
              v-model:disabled-relays="disabledRelays"
              v-model:from-link="serversFromLink"
              v-model:open="serversOpen"
              :taken-over="serversTakenOver(fields())"
            />
          </div>
        </details>
      </form>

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
          <Icon name="lucide:circle-check" class="size-8 text-primary" />
        </template>
        <template v-else-if="stateKind === 'failed'">
          <Icon name="lucide:circle-alert" class="size-8 text-destructive" />
        </template>
      </div>
    </template>
    <template #footer>
      <UiButton
        v-if="state === null"
        form="link-form"
        type="submit"
        :disabled="!canSubmit"
        :loading="submitting"
        class="w-full"
        data-testid="link-submit"
      >
        {{ t('onboarding.link.submit') }}
      </UiButton>
      <UiButton
        v-else-if="running && !paused"
        variant="outline"
        class="w-full"
        @click="onCancel"
      >
        {{ t('onboarding.link.cancel') }}
      </UiButton>
      <UiButton
        v-else-if="state.state === 'done'"
        class="w-full"
        data-testid="link-open-vault"
        @click="onOpenVault"
      >
        {{ t('onboarding.link.openVault') }}
      </UiButton>
      <!-- Paused: the button to give up is part of the paused view itself. -->
      <template v-else-if="paused" />
      <UiButton v-else class="w-full" @click="onRetry">
        {{ t('onboarding.link.retry') }}
      </UiButton>
    </template>
  </UiDrawerModal>
</template>
