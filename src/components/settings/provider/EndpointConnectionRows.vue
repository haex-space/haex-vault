<script setup lang="ts">
/**
 * The address and the access key of an OpenAI-compatible endpoint (spec 121 FR-016 to FR-018). Both
 * apply when the field is left or on Enter, without a save button (FR-015); a wrong address stays
 * under its field and is not sent. The key is write-only: the row says whether one is stored, the
 * field is always empty, and a new key replaces the old one. A change is followed by a read of the
 * models (`useEndpointConnection`).
 */
import type { Provider } from '~/composables/useProviders'
import { addressProblem } from '~/lib/models/servers'

const props = defineProps<{ server: Provider }>()

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const { changeAsync } = useEndpointConnection(() => props.server.name)

const address = ref(props.server.baseUrl ?? '')
const newKey = ref('')
const busy = ref(false)
/** Only a field the person has been in shows its problem: no red line before the first edit. */
const addressTouched = ref(false)

watch(
  () => props.server.baseUrl,
  (url) => {
    address.value = url ?? ''
  },
)

/** Enter that confirms an IME candidate must not apply the half-composed text. */
function onEnter(event: KeyboardEvent, commit: () => Promise<void>) {
  if (event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  void commit()
}

const problem = computed(() => addressProblem(address.value))

async function commitAddressAsync() {
  addressTouched.value = true
  const url = address.value.trim()
  if (busy.value || problem.value !== null || url === props.server.baseUrl)
    return
  busy.value = true
  const stored = await changeAsync({
    providerId: props.server.id,
    baseUrl: url,
  })
  if (!stored) address.value = props.server.baseUrl ?? ''
  addressTouched.value = false
  busy.value = false
}

async function commitKeyAsync() {
  const key = newKey.value.trim()
  if (busy.value || key === '') return
  busy.value = true
  await changeAsync({ providerId: props.server.id, apiKey: key })
  newKey.value = ''
  busy.value = false
}

async function clearKeyAsync() {
  if (busy.value) return
  busy.value = true
  await changeAsync({ providerId: props.server.id, clearKey: true })
  busy.value = false
}
</script>

<template>
  <SettingsRow
    icon="lucide:link"
    :title="t('settings.modelServers.address')"
    label-for="model-server-address"
  >
    <SettingsField>
      <UiInput
        id="model-server-address"
        v-model="address"
        type="url"
        autocomplete="off"
        placeholder="http://192.168.1.20:11434/v1"
        :labels="fieldLabels.input.value"
        :disabled="busy"
        :error="
          addressTouched && problem
            ? t(`settings.modelServers.addressProblem.${problem}`)
            : undefined
        "
        data-testid="model-server-address"
        @blur="commitAddressAsync"
        @keydown.enter="onEnter($event, commitAddressAsync)"
      />
    </SettingsField>
  </SettingsRow>
  <SettingsRow
    icon="lucide:key-round"
    :title="t('settings.modelServers.keyTitle')"
    :description="
      server.hasCredentials
        ? t('settings.modelServers.keyStored')
        : t('settings.modelServers.keyNone')
    "
    label-for="model-server-key"
    data-testid="model-server-key-row"
  >
    <SettingsField>
      <UiInputPassword
        id="model-server-key"
        v-model="newKey"
        :label="t('settings.modelServers.keyReplace')"
        :labels="fieldLabels.password.value"
        autocomplete="off"
        :disabled="busy"
        data-testid="model-server-key"
        @blur="commitKeyAsync"
        @keydown.enter="onEnter($event, commitKeyAsync)"
      />
    </SettingsField>
    <UiButton
      v-if="server.hasCredentials"
      type="button"
      variant="outline"
      :disabled="busy"
      data-testid="model-server-key-clear"
      @click="clearKeyAsync"
    >
      {{ t('settings.modelServers.keyClear') }}
    </UiButton>
  </SettingsRow>
</template>
