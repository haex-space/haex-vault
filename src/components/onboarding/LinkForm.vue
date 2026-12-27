<script setup lang="ts">
/**
 * The second step of linking this device (spec 127, FR-018): the new vault. After a scan the names
 * are filled in and the passphrase is all that is left, so it has the focus; entered by hand, the
 * code comes first. The servers of a main device that uses its own (spec 024, spec 085) stay in a
 * closed accordion.
 */
import { linkFormFocus } from '~/lib/sync/linkForm'

const props = defineProps<{
  /** The data are entered by hand, so the code has a field. */
  byHand: boolean
  /** How many servers the link text brought. */
  takenOver: number
  /** The name of the vault cannot be used; shown under its field. */
  vaultNameError?: string
  /** The name of this device is missing; shown under its field. */
  deviceNameError?: string
}>()
const emit = defineEmits<{ submit: [] }>()

const code = defineModel<string>('code', { required: true })
const vaultName = defineModel<string>('vaultName', { required: true })
const deviceName = defineModel<string>('deviceName', { required: true })
const passphrase = defineModel<string>('passphrase', { required: true })
const passphraseConfirm = defineModel<string>('passphraseConfirm', {
  required: true,
})
const nostrRelays = defineModel<string[]>('nostrRelays', { required: true })
const irohRelays = defineModel<string[]>('irohRelays', { required: true })
const disabledRelays = defineModel<string[]>('disabledRelays', {
  required: true,
})
const serversFromLink = defineModel<boolean>('serversFromLink', {
  required: true,
})
/** The accordion with the servers is open. */
const serversOpen = defineModel<boolean>('serversOpen', { required: true })

const { t } = useI18n()
const fieldLabels = useFieldLabels()

/** Shown under the repeat field (red) once it holds something that differs from the passphrase. */
const confirmError = computed(() =>
  passphraseConfirm.value && passphraseConfirm.value !== passphrase.value
    ? t('onboarding.create.passphraseMismatch')
    : undefined,
)

const form = ref<HTMLFormElement | null>(null)
// `autofocus` works only for what the page loads with, and this step comes later.
onMounted(async () => {
  await nextTick()
  const field = linkFormFocus({
    byHand: props.byHand,
    vaultName: vaultName.value,
    vaultNameRefused: props.vaultNameError !== undefined,
  })
  form.value?.querySelector<HTMLElement>(`#${field}`)?.focus()
})
</script>

<template>
  <form
    id="link-form"
    ref="form"
    class="space-y-4 px-6 py-2"
    @submit.prevent="emit('submit')"
  >
    <UiInput
      v-if="byHand"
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
      id="link-vault-name"
      v-model="vaultName"
      :label="t('onboarding.link.vaultName')"
      :labels="fieldLabels.input.value"
      :error="vaultNameError"
      data-testid="link-vault-name"
    />
    <UiInput
      id="link-device-name"
      v-model="deviceName"
      :label="t('onboarding.link.deviceName')"
      :labels="fieldLabels.input.value"
      :error="deviceNameError"
      data-testid="link-device-name"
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
      :open="serversOpen"
      @toggle="serversOpen = ($event.target as HTMLDetailsElement).open"
    >
      <summary
        class="flex cursor-pointer list-none items-center gap-3 px-4 py-3 outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"
        data-testid="link-servers"
      >
        <span
          v-if="serversFromLink"
          class="min-w-0 flex-1 text-sm text-muted-foreground"
          data-testid="link-servers-summary"
        >
          {{ t('onboarding.link.serversTaken', { count: takenOver }) }}
        </span>
        <span v-else class="min-w-0 flex-1 text-sm font-medium">
          {{ t('onboarding.link.servers') }}
        </span>
        <Icon
          name="lucide:chevron-down"
          class="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180"
          :aria-hidden="true"
        />
      </summary>
      <div
        v-if="serversOpen"
        class="flex flex-col gap-4 border-t px-4 py-4"
        data-testid="link-servers-lists"
      >
        <OnboardingLinkServerSettings
          v-model:nostr-relays="nostrRelays"
          v-model:iroh-relays="irohRelays"
          v-model:disabled-relays="disabledRelays"
          v-model:from-link="serversFromLink"
        />
      </div>
    </details>
  </form>
</template>
