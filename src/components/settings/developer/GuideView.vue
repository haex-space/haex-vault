<script setup lang="ts">
/**
 * What a person who has not seen the project does for a first run (spec 111, SC-006) and which way
 * of sending fits which report (FR-023): the steps are shown on the page, nothing is hidden behind
 * documentation.
 */
import { FIRST_RUN_STEPS } from '~/lib/selftest'

const { t } = useI18n()
</script>

<template>
  <SettingsGroup :label="t('settings.selfTest.guide.title')">
    <li class="flex flex-col gap-3 px-4 py-3" data-testid="selftest-guide">
      <p class="text-sm text-muted-foreground">
        {{ t('settings.selfTest.guide.intro') }}
      </p>
      <ol class="list-decimal space-y-1 pl-5 text-sm">
        <li
          v-for="step in FIRST_RUN_STEPS"
          :key="step.id"
          :data-testid="`selftest-guide-${step.id}`"
        >
          {{ t(step.key) }}
        </li>
      </ol>
      <h3 class="text-sm font-semibold">
        {{ t('settings.selfTest.guide.sendTitle') }}
      </h3>
      <ul class="list-disc space-y-1 pl-5 text-sm">
        <li data-testid="selftest-guide-send-public">
          {{ t('settings.selfTest.guide.sendPublic') }}
        </li>
        <li data-testid="selftest-guide-send-private">
          {{ t('settings.selfTest.guide.sendPrivate') }}
        </li>
      </ul>
    </li>
  </SettingsGroup>
</template>
