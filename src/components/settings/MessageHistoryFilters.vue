<script setup lang="ts">
/**
 * The filters of "Meldungen" (spec 117 US3): kinds and sources (none chosen means all) and a
 * search over title, text and origin. They live in a store, so they are as the person left them
 * when the page opens again in the same session; the search reaches the store after a short pause
 * in typing.
 */
import { Search } from '@lucide/vue'
import { useDebounceFn } from '@vueuse/core'
import type { MessageHistoryKind } from '@bindings/MessageHistoryKind'
import type { MessageHistorySource } from '@bindings/MessageHistorySource'

const SEARCH_PAUSE_MS = 300
const KINDS: MessageHistoryKind[] = ['error', 'warning', 'success', 'info']
const SOURCES: MessageHistorySource[] = ['toast', 'log', 'extension']

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const filters = useMessageHistoryFiltersStore()

const text = ref(filters.text)
const commitSearch = useDebounceFn((value: string) => {
  filters.text = value
}, SEARCH_PAUSE_MS)
watch(text, (value) => commitSearch(value))
// A reset clears the field at once.
watch(
  () => filters.text,
  (value) => {
    if (value !== text.value) text.value = value
  },
)
watch(
  () => filters.resetVersion,
  () => {
    commitSearch.cancel()
    text.value = filters.text
  },
)

// The choices offered are exactly these values.
function setKinds(chosen: string[]) {
  filters.kinds = chosen as MessageHistoryKind[]
}
function setSources(chosen: string[]) {
  filters.sources = chosen as MessageHistorySource[]
}

const kindLabel = (kind: string) => t(`settings.messageHistory.kinds.${kind}`)
const sourceLabel = (source: string) =>
  t(`settings.messageHistory.filters.sourceNames.${source}`)
</script>

<template>
  <SettingsGroup
    :label="t('settings.messageHistory.filters.title')"
    data-testid="message-history-filters"
  >
    <SettingsRow
      :title="t('settings.messageHistory.filters.kinds')"
      label-for="message-history-kinds"
    >
      <SettingsMultiSelect
        id="message-history-kinds"
        :model-value="filters.kinds"
        :options="KINDS"
        :label="kindLabel"
        :all-label="t('settings.messageHistory.filters.all')"
        data-testid="message-history-kinds"
        @update:model-value="setKinds"
      />
    </SettingsRow>
    <SettingsRow
      :title="t('settings.messageHistory.filters.sources')"
      label-for="message-history-sources"
    >
      <SettingsMultiSelect
        id="message-history-sources"
        :model-value="filters.sources"
        :options="SOURCES"
        :label="sourceLabel"
        :all-label="t('settings.messageHistory.filters.all')"
        data-testid="message-history-sources"
        @update:model-value="setSources"
      />
    </SettingsRow>
    <SettingsRow
      :title="t('settings.messageHistory.filters.search')"
      label-for="message-history-search"
    >
      <SettingsField>
        <UiInput
          id="message-history-search"
          v-model="text"
          type="search"
          :placeholder="t('settings.messageHistory.filters.searchPlaceholder')"
          :labels="fieldLabels.input.value"
          :prepend-icon="Search"
          clearable
          class="[&_input::-webkit-search-cancel-button]:hidden"
          data-testid="message-history-search"
        />
      </SettingsField>
    </SettingsRow>
  </SettingsGroup>
</template>
