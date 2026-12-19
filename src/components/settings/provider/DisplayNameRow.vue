<script setup lang="ts">
/**
 * The name a provider is shown under (spec 121 FR-014): a field that shows the default as its
 * placeholder, saved when it loses focus or on Enter, without a save button (FR-015). An empty
 * field clears the name. The provider keeps its id, so grants and memberships are unaffected. A
 * name that is too long is refused under the field; any other failure is a toast.
 */
import { toast } from 'vue-sonner'

/** The most characters of a display name (`DISPLAY_NAME_MAX_CHARS` in `provider_settings.rs`). */
const MAX_CHARS = 80

const props = defineProps<{
  providerId: string
  /** The name the person chose, or none. */
  displayName: string | null
  /** What the provider is shown as without one. */
  defaultName: string
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const setDisplayName = useActionOrThrow('settings.provider.setDisplayName')

const value = ref(props.displayName ?? '')
const busy = ref(false)

watch(
  () => props.displayName,
  (name) => {
    value.value = name ?? ''
  },
)

/** Unicode scalar values, as the backend counts them (a UTF-16 length would refuse 41 emoji). */
const tooLong = computed(() => [...value.value.trim()].length > MAX_CHARS)

/** Enter that confirms an IME candidate must not save the half-composed name. */
function onEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  void commitAsync()
}

async function commitAsync() {
  const name = value.value.trim()
  if (tooLong.value || busy.value || name === (props.displayName ?? '')) return
  busy.value = true
  try {
    await setDisplayName({ providerId: props.providerId, displayName: name })
  } catch (error) {
    toast.error(errString(error))
    value.value = props.displayName ?? ''
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <SettingsRow
    icon="lucide:tag"
    :title="t('settings.providers.view.displayName')"
    label-for="provider-display-name"
  >
    <SettingsField>
      <UiInput
        id="provider-display-name"
        v-model="value"
        type="text"
        :placeholder="defaultName"
        :error="
          tooLong
            ? t('settings.providers.view.displayNameTooLong', {
                max: MAX_CHARS,
              })
            : undefined
        "
        :labels="fieldLabels.input.value"
        :disabled="busy"
        data-testid="provider-display-name"
        @blur="commitAsync"
        @keydown.enter="onEnter"
      />
    </SettingsField>
  </SettingsRow>
</template>
