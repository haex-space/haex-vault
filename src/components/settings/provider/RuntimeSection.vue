<script setup lang="ts">
import {
  formatBytes,
  installable,
  installing,
  progressFraction,
  revertible,
  updatable,
} from '~/lib/cli-tools'
import type { CliToolProgress } from '~/types/bindings/CliToolProgress'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The "Setup" group of a vendor's view (spec 121 FR-007, FR-008): where the provider runs (this
 * device) and its program in the vault (spec 094): install with its size and progress, cancel,
 * update and go back from an update that has not run yet. The program row appears only while it has
 * something to offer; removing the program is in the status row. Nothing here updates silently;
 * the new state is the feedback of every click.
 */
const props = defineProps<{
  vendor: string
  status?: CliToolStatus
  progress?: CliToolProgress
}>()

const emit = defineEmits<{
  install: []
  revert: []
  cancel: []
}>()

const { t } = useI18n()

const percent = computed(() => {
  const fraction = progressFraction(props.progress)
  return fraction === null ? null : fraction * 100
})

/** The size is shown before the install, so the click is an informed one. */
const sizeNote = computed(() => {
  const status = props.status
  if (!status) return null
  const { downloadBytes, unpackedBytes } = status
  if (!installable(status) || downloadBytes === null) return null
  return t('settings.cliTools.size', {
    download: formatBytes(downloadBytes),
    disk: formatBytes(unpackedBytes ?? downloadBytes),
  })
})

/** The row has something to offer: an install, a way to stop one, an update or a way back. */
const offers = computed(() => {
  const status = props.status
  return Boolean(
    status &&
    (installing(status) ||
      installable(status) ||
      updatable(status) ||
      revertible(status)),
  )
})
</script>

<template>
  <SettingsGroup :label="t('settings.providers.view.setup')">
    <SettingsRow
      icon="lucide:laptop"
      :title="t('settings.providers.view.environment')"
      :description="t('settings.providers.view.environmentThisDevice')"
    />
    <SettingsRow
      v-if="offers"
      icon="lucide:package"
      :title="t('settings.providers.view.runtime')"
      :description="sizeNote ?? undefined"
      :data-testid="`cli-tool-runtime-${vendor}`"
    >
      <template v-if="status && installing(status)" #backdrop>
        <UiProgress :value="percent" variant="backdrop" />
      </template>
      <UiButton
        v-if="status && installing(status)"
        type="button"
        variant="outline"
        :data-testid="`cli-tool-cancel-${vendor}`"
        @click="emit('cancel')"
      >
        {{ t('settings.cliTools.cancel') }}
      </UiButton>
      <template v-else>
        <UiButton
          v-if="status && installable(status)"
          type="button"
          variant="outline"
          :data-testid="`cli-tool-install-${vendor}`"
          @click="emit('install')"
        >
          {{ t('settings.cliTools.install') }}
        </UiButton>
        <UiButton
          v-if="status && updatable(status)"
          type="button"
          variant="outline"
          :data-testid="`cli-tool-update-${vendor}`"
          @click="emit('install')"
        >
          {{ t('settings.cliTools.update') }}
        </UiButton>
        <UiButton
          v-else-if="status && revertible(status)"
          type="button"
          variant="outline"
          :data-testid="`cli-tool-revert-${vendor}`"
          @click="emit('revert')"
        >
          {{
            t('settings.cliTools.revert', { version: status.previousVersion })
          }}
        </UiButton>
      </template>
    </SettingsRow>
  </SettingsGroup>
</template>
