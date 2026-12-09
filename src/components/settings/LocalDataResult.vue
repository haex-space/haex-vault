<script setup lang="ts">
/**
 * What a deletion did (spec 112, FR-012): the space it freed, and when the vault file did not shrink
 * or something stayed, why — never a plain "done" for a deletion that is only partly done.
 */
import { formatKindSize, type DeletionResult } from '~/lib/localData'

defineProps<{
  /** The name of the kind that was deleted. */
  title: string
  result: DeletionResult
}>()

const { t } = useI18n()
</script>

<template>
  <SettingsGroup data-testid="local-data-result">
    <SettingsRow
      :title="t('settings.localData.resultTitle', { name: title })"
      :description="
        t('settings.localData.resultFreed', {
          size: formatKindSize(result.freedBytes),
        })
      "
    >
      <ShadcnBadge :variant="result.complete ? 'secondary' : 'outline'">
        {{
          result.complete
            ? t('settings.localData.resultComplete')
            : t('settings.localData.resultPartial')
        }}
      </ShadcnBadge>
    </SettingsRow>
    <SettingsRow
      v-if="result.needsBytes !== null"
      :title="
        t('settings.localData.resultNeedsRoom', {
          size: formatKindSize(result.needsBytes),
        })
      "
      data-testid="local-data-result-needs-room"
    />
    <SettingsRow
      v-for="item in result.left"
      :key="item.what"
      :title="t('settings.localData.resultLeft', { what: item.what })"
      :description="item.why"
      data-testid="local-data-result-left"
    />
    <SettingsRow
      v-if="result.measurementError !== null"
      :title="t('settings.localData.resultMeasurement')"
      :description="result.measurementError"
      data-testid="local-data-result-measurement"
    />
  </SettingsGroup>
</template>
