<script setup lang="ts">
/**
 * "KI → Wissensbasis" (haex-brain T069): the settings of the knowledge base, one set for the whole
 * vault (the project of haex-brain FR-028 is the vault): how often a rejected proposal is revised
 * and after how many days the archive report is stale. The permitted sources, the validity per
 * claim type (spec 130) and what is stored have views of their own. A wrong number says why under its field.
 */
import { parseCount } from '~/lib/settings/knowledge'
import type { KnowledgeSettingsView } from '~/types/bindings/KnowledgeSettingsView'

/** The views below this one. */
const PAGES = ['sources', 'validity', 'stored'] as const

/** The number fields of the limits and the setting each one writes. */
const COUNT_FIELDS = {
  revisions: 'maxRevisionAttempts',
  archiveAge: 'archiveReportMaxAgeDays',
} as const
type CountField = keyof typeof COUNT_FIELDS
const COUNT_FIELD_NAMES = Object.keys(COUNT_FIELDS) as CountField[]

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const { view, drafts, errors, changeAsync } = useKnowledgeSettings(draftsFor)

function draftsFor({ settings }: KnowledgeSettingsView) {
  return {
    revisions: String(settings.maxRevisionAttempts),
    archiveAge: String(settings.archiveReportMaxAgeDays),
  }
}

function commitCount(field: CountField) {
  const count = parseCount(drafts.value[field] ?? '')
  if (count === null) {
    errors.value[field] = t('settings.knowledge.invalidCount')
    return
  }
  errors.value[field] = undefined
  const key = COUNT_FIELDS[field]
  void changeAsync(
    (settings) => ({ ...settings, [key]: count }),
    (settings) => settings[key] === count,
  )
}
</script>

<template>
  <section
    v-if="view"
    class="flex flex-col gap-3"
    data-testid="knowledge-settings"
  >
    <SettingsGroup>
      <SettingsRow
        v-for="page in PAGES"
        :key="page"
        :title="t(`settings.locations.ai.knowledge.${page}.title`)"
        :description="t(`settings.locations.ai.knowledge.${page}.description`)"
        :to="`/ai/knowledge/${page}`"
        :data-testid="`knowledge-open-${page}`"
      />
    </SettingsGroup>

    <SettingsGroup :label="t('settings.knowledge.limits')">
      <SettingsRow
        v-for="field in COUNT_FIELD_NAMES"
        :key="field"
        :title="t(`settings.knowledge.${field}.title`)"
        :description="t(`settings.knowledge.${field}.hint`)"
        :label-for="`knowledge-${field}`"
      >
        <SettingsField size="xs">
          <UiInput
            :id="`knowledge-${field}`"
            v-model="drafts[field]"
            type="text"
            inputmode="numeric"
            :error="errors[field]"
            :labels="fieldLabels.input.value"
            :data-testid="`knowledge-${field}`"
            @input="errors[field] = undefined"
            @blur="commitCount(field)"
            @keydown.enter.prevent="commitCount(field)"
          />
        </SettingsField>
      </SettingsRow>
    </SettingsGroup>
  </section>
</template>
