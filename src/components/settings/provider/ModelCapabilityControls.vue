<script setup lang="ts">
/**
 * What a model of an OpenAI-compatible server does not say about itself (spec 055 FR-019, spec 121
 * FR-023): whether it takes images and which effort levels it knows, as the person states it. What
 * the server does say is shown as it is and needs no choice; a statement holds through every later
 * read of the models; "Nicht angegeben" and an empty field withdraw it. Writes run the catalog
 * action `settings.servers.setModelCapabilities`; the parent reloads on `changed`.
 */
import { toast } from 'vue-sonner'
import type { ProviderModel } from '~/composables/useProviders'
import type { SettingsSelectOption } from '~/components/settings/Select.vue'
import {
  acceptsImagesOf,
  imagesChoice,
  imagesReported,
  kindOf,
  LEVEL_SUGGESTION,
  levelsText,
  parseLevels,
  showsLevels,
  suggestsLevels,
  type ImagesChoice,
} from '~/lib/models/servers'

const props = defineProps<{ model: ProviderModel }>()
const emit = defineEmits<{ changed: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const setCapabilities = useActionOrThrow(
  'settings.servers.setModelCapabilities',
)

/**
 * The unsaved text of the levels field. The list owns it (`v-model:draft`) so it survives the row
 * moving to another section; `undefined` means no edit is pending and the field shows the saved levels.
 */
const draft = defineModel<string | undefined>('draft')
const savedLevels = computed(() =>
  levelsText(props.model.capabilities?.user?.effortLevels),
)
const levels = computed({
  get: () => draft.value ?? savedLevels.value,
  set: (text: string) => {
    draft.value = text
  },
})
// Only a change of what is stored ends a draft: a reload that brings the same levels (a favorite
// toggled elsewhere in the list) must not discard what the person is typing.
watch(savedLevels, () => {
  draft.value = undefined
})

const imagesOptions = computed<SettingsSelectOption[]>(() =>
  (['unstated', 'yes', 'no'] as const).map((value) => ({
    value,
    label: t(`settings.modelServers.images.${value}`),
  })),
)

const levelsChanged = computed(() => levels.value !== savedLevels.value)

/** Stores both statements of the model at once: a field left out is not stated. */
async function stateAsync(images: ImagesChoice, text: string) {
  const acceptsImages = acceptsImagesOf(images)
  const effortLevels = parseLevels(text)
  try {
    await setCapabilities({
      modelId: props.model.id,
      ...(acceptsImages === null ? {} : { acceptsImages }),
      ...(effortLevels === null ? {} : { effortLevels }),
    })
  } catch (error) {
    toast.error(errString(error))
  }
  emit('changed')
}

function setImagesAsync(choice: string) {
  return stateAsync(
    choice as ImagesChoice,
    levelsText(props.model.capabilities?.user?.effortLevels),
  )
}

function setLevelsAsync() {
  return stateAsync(imagesChoice(props.model.capabilities?.user), levels.value)
}

/** The levels apply when the field is left or on Enter, like the other text settings. */
function commitLevelsAsync() {
  if (levelsChanged.value) return setLevelsAsync()
}

/** Enter that confirms an IME candidate must not apply the half-composed text. */
function onEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  void commitLevelsAsync()
}

/** One click takes the common levels for a model that reasons; the field stays editable. */
function suggestLevelsAsync() {
  levels.value = levelsText(LEVEL_SUGGESTION)
  return setLevelsAsync()
}

const reported = computed(() => imagesReported(props.model.capabilities))
</script>

<template>
  <div class="flex flex-wrap items-end gap-2">
    <template v-if="kindOf(model.capabilities) === 'text'">
      <span
        v-if="reported !== null"
        class="text-sm text-muted-foreground"
        :data-testid="`model-server-images-${model.name}`"
      >
        {{
          t(
            reported
              ? 'settings.modelServers.imagesReportedYes'
              : 'settings.modelServers.imagesReportedNo',
          )
        }}
      </span>
      <SettingsSelect
        v-else
        :model-value="imagesChoice(model.capabilities?.user)"
        :options="imagesOptions"
        :aria-label="t('settings.modelServers.imagesOf', { name: model.name })"
        class="w-48"
        :data-testid="`model-server-images-${model.name}`"
        @update:model-value="setImagesAsync($event)"
      />
    </template>
    <template v-if="showsLevels(model.capabilities)">
      <div class="min-w-48 flex-1">
        <UiInput
          :id="`model-server-levels-${model.id}`"
          v-model="levels"
          :label="t('settings.modelServers.levels')"
          :labels="fieldLabels.input.value"
          label-bg="var(--muted)"
          autocomplete="off"
          placeholder="low, medium, high"
          :data-testid="`model-server-levels-${model.name}`"
          @blur="commitLevelsAsync"
          @keydown.enter="onEnter"
        />
      </div>
      <UiButton
        v-if="!levelsChanged && suggestsLevels(model.capabilities)"
        type="button"
        variant="outline"
        :data-testid="`model-server-suggest-levels-${model.name}`"
        @click="suggestLevelsAsync"
      >
        {{ levelsText(LEVEL_SUGGESTION) }}
      </UiButton>
    </template>
  </div>
</template>
