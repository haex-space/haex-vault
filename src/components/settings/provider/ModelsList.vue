<script setup lang="ts">
/**
 * The models of one provider (spec 121 FR-020 to FR-024), the same list in a subscription
 * provider's view and in an endpoint's: a summary with the counts, "Enable all" and "Disable all"
 * (for what the filter shows), a filter field, the models (favorites first, then the other shown
 * models by kind, the hidden ones in a group of their own) and "Add model". The star is the
 * favorite of the model picker (120), the switch shows or hides the model in every offer; a hidden
 * model stays in the list. The parent owns the list and reloads on `changed`.
 */
import { toast } from 'vue-sonner'
import type { ProviderModel } from '~/composables/useProviders'
import {
  filterModels,
  idsToSwitch,
  modelCounts,
  modelSections,
  type ModelSectionKey,
} from '~/lib/providers/modelList'

const props = defineProps<{
  providerId: string
  /** Prefix of the test ids: the vendor key or the endpoint's id. */
  hook: string
  models: readonly ProviderModel[]
  /** The models belong to an OpenAI-compatible endpoint (capability statements). */
  endpoint: boolean
  /** Offer "Refresh models" in the summary (the vendor's view; an endpoint has it in its status row). */
  refreshable?: boolean
  refreshing?: boolean
}>()

const emit = defineEmits<{ changed: []; refresh: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const { favorites, loaded: favoritesLoaded, toggleAsync } = useModelFavorites()
const setHidden = useActionOrThrow('settings.provider.setModelsHidden')

const query = ref('')
const busy = ref(false)
/** The unsaved effort-levels text per model: it outlives a row moving to another section. */
const levelDrafts = reactive<Record<string, string | undefined>>({})

const favoriteSet = computed(() => new Set(favorites.value))
const counts = computed(() => modelCounts(props.models, favoriteSet.value))
const filtered = computed(() => filterModels(props.models, query.value))
const sections = computed(() =>
  modelSections(filtered.value, favoriteSet.value),
)
const allHidden = computed(
  () => counts.value.total > 0 && counts.value.hidden === counts.value.total,
)

function labelOf(key: ModelSectionKey): string {
  if (key.section === 'favorites')
    return t('settings.providers.models.favorites')
  if (key.section === 'hidden')
    return t('settings.providers.models.hiddenGroup')
  return t(`settings.modelServers.kind.${key.kind}`)
}

function hookOf(key: ModelSectionKey): string {
  return key.section === 'kind' ? `kind-${key.kind}` : key.section
}

async function hideAsync(ids: string[], hidden: boolean) {
  if (ids.length === 0 || busy.value) return
  busy.value = true
  try {
    await setHidden({ providerId: props.providerId, modelIds: ids, hidden })
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
  emit('changed')
}
</script>

<template>
  <div class="flex flex-col gap-6" :data-testid="`provider-models-${hook}`">
    <SettingsGroup :label="t('settings.providers.view.models')">
      <SettingsRow
        icon="lucide:sparkles"
        :title="t('settings.providers.view.models')"
        data-testid="provider-models-summary"
      >
        <template #description>
          <span data-testid="provider-models-counts">
            {{ t('settings.modelServers.models', counts.total) }} ·
            {{
              t('settings.providers.models.favoritesCount', counts.favorites)
            }}
            ·
            {{ t('settings.providers.models.hiddenCount', counts.hidden) }}
          </span>
        </template>
        <UiButton
          v-if="refreshable"
          type="button"
          variant="outline"
          :disabled="refreshing"
          :data-testid="`cli-delegate-refresh-${hook}`"
          @click="emit('refresh')"
        >
          {{
            refreshing
              ? t('settings.cliDelegate.refreshing')
              : t('settings.cliDelegate.refreshModels')
          }}
        </UiButton>
        <UiButton
          v-if="counts.total > 0"
          type="button"
          variant="outline"
          :disabled="busy || idsToSwitch(filtered, false).length === 0"
          data-testid="provider-models-enable-all"
          @click="hideAsync(idsToSwitch(filtered, false), false)"
        >
          {{ t('settings.providers.models.enableAll') }}
        </UiButton>
        <UiButton
          v-if="counts.total > 0"
          type="button"
          variant="outline"
          :disabled="busy || idsToSwitch(filtered, true).length === 0"
          data-testid="provider-models-disable-all"
          @click="hideAsync(idsToSwitch(filtered, true), true)"
        >
          {{ t('settings.providers.models.disableAll') }}
        </UiButton>
      </SettingsRow>
      <SettingsRow
        v-if="allHidden"
        :title="t('settings.providers.models.allHidden')"
        data-testid="provider-models-all-hidden"
      />
      <SettingsRow
        v-if="counts.total === 0"
        :title="t('settings.modelServers.noModels')"
      />
      <SettingsRow
        v-if="counts.total > 0"
        icon="lucide:search"
        :title="t('settings.providers.models.filter')"
        label-for="provider-models-filter"
      >
        <SettingsField>
          <UiInput
            id="provider-models-filter"
            v-model="query"
            type="search"
            autocomplete="off"
            :placeholder="t('settings.providers.models.filterPlaceholder')"
            :aria-label="t('settings.providers.models.filter')"
            data-testid="provider-models-filter"
          />
        </SettingsField>
      </SettingsRow>
    </SettingsGroup>

    <p
      v-if="counts.total > 0 && filtered.length === 0"
      class="px-1 text-sm text-muted-foreground"
      data-testid="provider-models-no-match"
    >
      {{ t('settings.providers.models.noMatch') }}
    </p>
    <template v-if="endpoint && counts.total > 0">
      <p class="px-1 text-sm text-muted-foreground">
        {{ t('settings.modelServers.statementsIntro') }}
      </p>
    </template>
    <SettingsGroup
      v-for="section in sections"
      :key="hookOf(section.key)"
      :label="labelOf(section.key)"
      :data-testid="`provider-models-${hookOf(section.key)}`"
    >
      <SettingsProviderModelListRow
        v-for="model in section.models"
        :key="model.id"
        :model="model"
        :favorite="favoriteSet.has(model.id)"
        :stars-locked="!favoritesLoaded"
        :endpoint="endpoint"
        :switch-locked="busy"
        v-model:levels-draft="levelDrafts[model.id]"
        @star="toggleAsync(model.id)"
        @hide="hideAsync([model.id], $event)"
        @changed="emit('changed')"
      />
    </SettingsGroup>

    <SettingsProviderAddModelForm
      :provider-id="providerId"
      :models="models"
      @added="emit('changed')"
    />
  </div>
</template>
