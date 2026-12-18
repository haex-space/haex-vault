<script setup lang="ts">
/**
 * "Add model" (spec 121 FR-023): a model identifier the provider has not listed (a new model before
 * the next refresh, a model an endpoint serves without listing it) and an optional name. An
 * identifier that is empty or already listed is explained under its field and nothing is sent;
 * the new model shows in the list, and the form empties.
 */
import { toast } from 'vue-sonner'
import { addProblem } from '~/lib/providers/modelList'

const props = defineProps<{
  providerId: string
  /** The models listed now: an identifier among them is refused. */
  models: readonly { id: string }[]
}>()

const emit = defineEmits<{ added: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const addModel = useActionOrThrow('settings.provider.addModel')

const identifier = ref('')
const name = ref('')
const busy = ref(false)
/** Only after the first try does an empty field show its problem. */
const tried = ref(false)

const problem = computed(() => addProblem(identifier.value, props.models))
const shown = computed(() =>
  problem.value === 'listed' || (tried.value && problem.value !== null)
    ? problem.value
    : null,
)

async function addAsync() {
  tried.value = true
  if (problem.value !== null || busy.value) return
  busy.value = true
  // What was sent: a field the person edited while the request ran is not theirs to lose.
  const sentIdentifier = identifier.value
  const sentName = name.value
  try {
    await addModel({
      providerId: props.providerId,
      modelId: sentIdentifier.trim(),
      ...(sentName.trim() === '' ? {} : { name: sentName.trim() }),
    })
    if (identifier.value === sentIdentifier) {
      identifier.value = ''
      tried.value = false
    }
    if (name.value === sentName) name.value = ''
    emit('added')
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <SettingsGroup :label="t('settings.providers.models.addTitle')">
    <div class="flex flex-col gap-4 p-4" data-testid="provider-model-add-form">
      <p class="text-sm text-muted-foreground">
        {{ t('settings.providers.models.addHint') }}
      </p>
      <UiInput
        id="provider-model-add-id"
        v-model="identifier"
        :label="t('settings.providers.models.addIdentifier')"
        :labels="fieldLabels.input.value"
        label-bg="var(--muted)"
        maxlength="200"
        autocomplete="off"
        :error="
          shown ? t(`settings.providers.models.addProblem.${shown}`) : undefined
        "
        data-testid="provider-model-add-id"
        @keydown.enter.prevent="addAsync"
      />
      <UiInput
        id="provider-model-add-name"
        v-model="name"
        :label="t('settings.providers.models.addName')"
        :labels="fieldLabels.input.value"
        label-bg="var(--muted)"
        maxlength="200"
        autocomplete="off"
        data-testid="provider-model-add-name"
        @keydown.enter.prevent="addAsync"
      />
      <div class="flex justify-end">
        <UiButton
          type="button"
          :disabled="busy"
          data-testid="provider-model-add"
          @click="addAsync"
        >
          {{ t('settings.providers.models.addButton') }}
        </UiButton>
      </div>
    </div>
  </SettingsGroup>
</template>
