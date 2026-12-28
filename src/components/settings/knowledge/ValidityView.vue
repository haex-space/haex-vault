<script setup lang="ts">
/**
 * "KI → Wissensbasis → Gültigkeit je Aussageart" (spec 130): after how many days a claim of each
 * type is checked again (haex-brain T069).
 */
import { parseCount } from '~/lib/settings/knowledge'
import type { KnowledgeSettingsView } from '~/types/bindings/KnowledgeSettingsView'

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const { view, drafts, errors, changeAsync } = useKnowledgeSettings(draftsFor)

function draftsFor({ settings, claimTypes }: KnowledgeSettingsView) {
  return Object.fromEntries(
    claimTypes.map(({ claimType }) => [
      claimType,
      settings.freshness[claimType]?.toString() ?? '',
    ]),
  )
}

/** An empty field gives the claim type back to the built-in policy. */
function commitFreshness(claimType: string) {
  const typed = (drafts.value[claimType] ?? '').trim()
  const days = typed === '' ? null : parseCount(typed)
  if (typed !== '' && days === null) {
    errors.value[claimType] = t('settings.knowledge.invalidCount')
    return
  }
  errors.value[claimType] = undefined
  void changeAsync(
    (settings) => {
      const others = Object.entries(settings.freshness).filter(
        ([type]) => type !== claimType,
      )
      const freshness = Object.fromEntries(
        days === null ? others : [...others, [claimType, days]],
      )
      return { ...settings, freshness }
    },
    (settings) => (settings.freshness[claimType] ?? null) === days,
  )
}
</script>

<template>
  <section
    v-if="view"
    class="flex flex-col gap-3"
    data-testid="knowledge-validity-view"
  >
    <SettingsGroup data-testid="knowledge-freshness">
      <SettingsRow
        v-for="{ claimType, defaultDays } in view.claimTypes"
        :key="claimType"
        :title="t(`settings.knowledge.claimTypes.${claimType}`)"
        :description="
          defaultDays === null
            ? t('settings.knowledge.freshness.never')
            : t('settings.knowledge.freshness.defaultDays', {
                days: defaultDays,
              })
        "
        :label-for="`knowledge-freshness-${claimType}`"
      >
        <SettingsField size="xs">
          <UiInput
            :id="`knowledge-freshness-${claimType}`"
            v-model="drafts[claimType]"
            type="text"
            inputmode="numeric"
            :placeholder="t('settings.knowledge.freshness.placeholder')"
            :error="errors[claimType]"
            :labels="fieldLabels.input.value"
            :data-testid="`knowledge-freshness-${claimType}`"
            @input="errors[claimType] = undefined"
            @blur="commitFreshness(claimType)"
            @keydown.enter.prevent="commitFreshness(claimType)"
          />
        </SettingsField>
      </SettingsRow>
    </SettingsGroup>
    <p class="px-1 text-xs text-muted-foreground">
      {{ t('settings.knowledge.freshness.hint') }}
    </p>
    <p class="px-1 text-xs text-muted-foreground">
      {{ t('settings.knowledge.freshness.hint') }}
    </p>
  </section>
</template>
