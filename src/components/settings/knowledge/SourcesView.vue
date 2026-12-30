<script setup lang="ts">
/**
 * "KI → Wissensbasis → Erlaubte Quellen" (spec 130): the sources the knowledge base may fetch
 * from (haex-brain FR-028), one list for the whole vault. None is permitted until the user adds
 * it. A permitted suggestion is removed where it was permitted, an own address beside the form, so
 * no source is listed twice.
 */
import { addSources, ownSources } from '~/lib/settings/knowledge'

const { t } = useI18n()
const { view, changeAsync } = useKnowledgeSettings()

const own = computed(() =>
  view.value
    ? ownSources(view.value.settings.permittedSources, view.value.catalog)
    : [],
)

function permitAsync(addresses: string[]) {
  return changeAsync(
    (settings) => ({
      ...settings,
      permittedSources:
        addSources(settings.permittedSources, addresses) ??
        settings.permittedSources,
    }),
    (settings) => !addSources(settings.permittedSources, addresses),
  )
}

function removeSource(source: string) {
  void changeAsync((settings) => ({
    ...settings,
    permittedSources: settings.permittedSources.filter((s) => s !== source),
  }))
}
</script>

<template>
  <section
    v-if="view"
    class="flex flex-col gap-3"
    data-testid="knowledge-sources-view"
  >
    <p class="px-1 text-sm text-muted-foreground">
      {{ t('settings.knowledge.sources.hint') }}
    </p>
    <SettingsKnowledgeSourceSuggestions
      :topics="view.catalog"
      :permitted="view.settings.permittedSources"
      @add="permitAsync"
      @remove="removeSource"
    />
    <SettingsKnowledgeSourceAddForm
      :permitted="view.settings.permittedSources"
      :add="(address: string) => permitAsync([address])"
    >
      <SettingsRow
        v-for="source in own"
        :key="source"
        inline
        :title="source"
        class="break-all"
        data-testid="knowledge-source"
      >
        <UiButtonDelete
          :label="t('settings.knowledge.sources.remove', { source })"
          data-testid="knowledge-source-remove"
          @click="removeSource(source)"
        />
      </SettingsRow>
    </SettingsKnowledgeSourceAddForm>
  </section>
</template>
