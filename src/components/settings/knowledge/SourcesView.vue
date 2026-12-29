<script setup lang="ts">
/**
 * "KI → Wissensbasis → Erlaubte Quellen" (spec 130): the sources the knowledge base may fetch
 * from (haex-brain FR-028), one list for the whole vault. None is permitted until the user adds it.
 */
import { addSource } from '~/lib/settings/knowledge'

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const { view, changeAsync } = useKnowledgeSettings()

const sourceDraft = ref('')
const canAdd = computed(
  () =>
    view.value !== null &&
    addSource(view.value.settings.permittedSources, sourceDraft.value) !== null,
)

async function addSourceAsync() {
  const typed = sourceDraft.value
  if (!canAdd.value) return
  const added = await changeAsync((settings) => ({
    ...settings,
    permittedSources:
      addSource(settings.permittedSources, typed) ?? settings.permittedSources,
  }))
  if (added && sourceDraft.value === typed) sourceDraft.value = ''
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
    <SettingsGroup data-testid="knowledge-sources">
      <SettingsRow
        v-if="view.settings.permittedSources.length === 0"
        :title="t('settings.knowledge.sources.none')"
        :description="t('settings.knowledge.sources.noneHint')"
        data-testid="knowledge-sources-none"
      />
      <SettingsRow
        v-for="source in view.settings.permittedSources"
        :key="source"
        :title="source"
        data-testid="knowledge-source"
      >
        <UiButtonDelete
          :label="t('settings.knowledge.sources.remove', { source })"
          data-testid="knowledge-source-remove"
          @click="removeSource(source)"
        />
      </SettingsRow>
      <div class="flex flex-col gap-2 p-4">
        <div class="flex flex-wrap items-end gap-2">
          <UiInput
            id="knowledge-source-new"
            v-model="sourceDraft"
            class="min-w-0 flex-1"
            :label="t('settings.knowledge.sources.add')"
            :labels="fieldLabels.input.value"
            label-bg="var(--muted)"
            autocomplete="off"
            placeholder="https://developer.mozilla.org"
            data-testid="knowledge-source-new"
            @keydown.enter.prevent="addSourceAsync"
          />
          <UiButton
            type="button"
            :disabled="!canAdd"
            data-testid="knowledge-source-add"
            @click="addSourceAsync"
          >
            {{ t('settings.knowledge.sources.addButton') }}
          </UiButton>
        </div>
        <p class="text-xs text-muted-foreground">
          {{ t('settings.knowledge.sources.hint') }}
        </p>
      </div>
    </SettingsGroup>
  </section>
</template>
