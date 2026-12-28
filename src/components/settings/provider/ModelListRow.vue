<script setup lang="ts">
/**
 * One model in the list of a provider's view (spec 121 FR-020, FR-023): the star of the picker's
 * favorites (yellow when set), the name with a badge for what the model produces and the identifier
 * the provider knows it under, and the switch that shows or hides it in every offer. A model the
 * person added can be renamed (saved when the field is left) and removed; for a model of an endpoint
 * the capability statements sit below (055 FR-019).
 * Only a text model can be starred: the picker offers no other.
 */
import { toast } from 'vue-sonner'
import type { ProviderModel } from '~/composables/useProviders'
import { kindOf } from '~/lib/models/servers'
import { remoteId } from '~/lib/providers/modelList'

const props = defineProps<{
  model: ProviderModel
  favorite: boolean
  starsLocked: boolean
  /** The model belongs to an OpenAI-compatible endpoint: its capabilities can be stated. */
  endpoint: boolean
  /** A visibility change of the list is still being stored: the switch waits, so none is lost. */
  switchLocked?: boolean
}>()

/** The unsaved effort-levels text of this model, owned by the list (see ModelCapabilityControls). */
const levelsDraft = defineModel<string | undefined>('levelsDraft')

const emit = defineEmits<{
  star: []
  hide: [hidden: boolean]
  changed: []
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const rename = useActionOrThrow('settings.provider.renameModel')
const remove = useActionOrThrow('settings.provider.removeModel')

const name = ref(props.model.name)
watch(
  () => props.model.name,
  (next) => {
    name.value = next
  },
)
const busy = ref(false)

const kind = computed(() => kindOf(props.model.capabilities))
const starrable = computed(() => kind.value === 'text')
const identifier = computed(() => remoteId(props.model.id))
const showsCapabilities = computed(() => props.endpoint)

async function runAsync(action: () => Promise<unknown>) {
  if (busy.value) return
  busy.value = true
  try {
    await action()
  } catch (error) {
    toast.error(errString(error))
    name.value = props.model.name
  } finally {
    busy.value = false
  }
  emit('changed')
}

function commitName() {
  const next = name.value.trim()
  if (next === '' || next === props.model.name) {
    name.value = props.model.name
    return
  }
  return runAsync(() => rename({ modelId: props.model.id, name: next }))
}
</script>

<template>
  <SettingsRow
    :description="
      model.userAdded
        ? `${identifier} · ${t('settings.providers.models.added')}`
        : identifier === model.name
          ? undefined
          : identifier
    "
    data-testid="provider-model-row"
    :data-model="model.name"
    :data-kind="kind"
  >
    <template #title>
      <span class="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span class="min-w-0 break-words">{{ model.name }}</span>
        <ShadcnBadge variant="outline">
          {{ t(`settings.modelServers.kind.${kind}`) }}
        </ShadcnBadge>
      </span>
    </template>
    <UiButtonIcon
      v-if="starrable"
      :label="
        t(
          favorite
            ? 'chat.composer.modelPicker.unstar'
            : 'chat.composer.modelPicker.star',
          { name: model.name },
        )
      "
      size="icon-sm"
      hover="none"
      :aria-pressed="favorite"
      :disabled="starsLocked"
      class="text-muted-foreground hover:text-foreground disabled:opacity-40"
      :data-testid="`provider-model-star-${model.name}`"
      @click="emit('star')"
    >
      <Icon
        name="lucide:star"
        class="size-4"
        :class="favorite ? 'text-favorite [&_path]:fill-current' : ''"
        :aria-hidden="true"
      />
    </UiButtonIcon>
    <UiButtonDelete
      v-if="model.userAdded"
      :label="t('settings.providers.models.remove', { name: model.name })"
      :disabled="busy"
      :data-testid="`provider-model-remove-${model.name}`"
      @click="runAsync(() => remove({ modelId: model.id }))"
    />
    <ShadcnSwitch
      :model-value="!model.hidden"
      :disabled="switchLocked"
      :aria-label="t('settings.providers.models.offer', { name: model.name })"
      :data-testid="`provider-model-switch-${model.name}`"
      @update:model-value="emit('hide', $event !== true)"
    />
    <template v-if="model.userAdded || showsCapabilities" #below>
      <div class="flex flex-col gap-3">
        <SettingsField v-if="model.userAdded">
          <UiInput
            :id="`provider-model-name-${model.id}`"
            v-model="name"
            :label="t('settings.providers.models.name')"
            :labels="fieldLabels.input.value"
            label-bg="var(--muted)"
            maxlength="200"
            autocomplete="off"
            :disabled="busy"
            :data-testid="`provider-model-name-${model.name}`"
            @blur="commitName"
            @keydown.enter.prevent="commitName"
          />
        </SettingsField>
        <SettingsProviderModelCapabilityControls
          v-if="showsCapabilities"
          v-model:draft="levelsDraft"
          :model="model"
          @changed="emit('changed')"
        />
      </div>
    </template>
  </SettingsRow>
</template>
