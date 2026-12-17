<script setup lang="ts">
import { isolationKey, usable } from '~/lib/cli-tools'
import { providerIcon } from '~/lib/models/providerIcon'
import type { RowState } from '~/lib/providers/rowState'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The first group of a vendor's view, labelled with the provider's name (spec 121 FR-007): how it
 * stands (the same line as its row), what else is to know about the version in use, how far its
 * processes are kept inside the vault (spec 094 FR-021), and, while it is true, that its approvals
 * are not yet verified (spec 096 FR-010).
 */
const props = defineProps<{
  vendor: string
  title: string
  state: RowState
  status?: CliToolStatus
  approvalsUnverified: boolean
}>()

const { t } = useI18n()
const text = useProviderText()

const icon = computed(() => {
  const found = providerIcon(props.vendor, props.title)
  return 'icon' in found ? found.icon : 'lucide:server'
})
</script>

<template>
  <SettingsGroup :label="title">
    <SettingsRow
      :icon="icon"
      :title="t('settings.providers.view.status')"
      :data-testid="`settings-row-cli-tool-${vendor}`"
    >
      <template #description>
        <SettingsProviderStateLine :vendor="vendor" :state="state" />
      </template>
    </SettingsRow>
    <SettingsRow
      v-for="(note, index) in state.notes"
      :key="index"
      :title="text.render(note)"
      :data-testid="`cli-tool-note-${vendor}`"
    />
    <SettingsRow
      v-if="status && usable(status)"
      :title="t(isolationKey(status))"
      :data-testid="`cli-tool-isolation-${vendor}`"
    />
    <SettingsRow
      v-if="approvalsUnverified && status && usable(status)"
      :title="t('errors.delegate.approvals_unverified', { name: title })"
      :data-testid="`delegate-approvals-unverified-${vendor}`"
    />
  </SettingsGroup>
</template>
