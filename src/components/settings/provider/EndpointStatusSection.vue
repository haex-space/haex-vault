<script setup lang="ts">
/**
 * The first group of an OpenAI-compatible endpoint's view, labelled with its name (spec 121
 * FR-007, FR-017, FR-019): how it stands (the same line as its row), "Refresh models" and the
 * delete button and the provider's switch in that one row, then the display name, the address and the access key. Removing
 * keeps asking and says what goes with the server: its models, the grants to extensions and the
 * membership of its models in agent profiles.
 */
import type { Provider } from '~/composables/useProviders'
import { endpointState } from '~/lib/providers/rowState'

const props = defineProps<{
  server: Provider
  modelCount: number
  refreshing: boolean
}>()

const emit = defineEmits<{ refresh: []; remove: [] }>()

const { t } = useI18n()
const removeOpen = ref(false)

const state = computed(() =>
  endpointState({
    baseUrl: props.server.baseUrl,
    modelCount: props.modelCount,
    enabled: props.server.enabled,
  }),
)

function confirmRemove() {
  removeOpen.value = false
  emit('remove')
}
</script>

<template>
  <SettingsGroup :label="server.name">
    <SettingsRow
      icon="lucide:server"
      :title="t('settings.providers.view.status')"
      :data-testid="`settings-row-endpoint-${server.id}`"
    >
      <template #description>
        <SettingsProviderStateLine :vendor="server.id" :state="state" />
      </template>
      <UiButton
        type="button"
        variant="outline"
        :disabled="refreshing || !server.enabled"
        data-testid="model-server-refresh"
        @click="emit('refresh')"
      >
        {{
          refreshing
            ? t('settings.modelServers.refreshing')
            : t('settings.modelServers.refresh')
        }}
      </UiButton>
      <UiButtonDelete
        :label="t('settings.modelServers.remove')"
        data-testid="model-server-remove"
        @click="removeOpen = true"
      />
      <SettingsProviderEnabledSwitch
        :provider-id="server.id"
        :enabled="server.enabled"
        :name="server.name"
      />
    </SettingsRow>
    <SettingsProviderDisplayNameRow
      :provider-id="server.id"
      :display-name="server.displayName"
      :default-name="server.defaultName"
    />
    <SettingsProviderEndpointConnectionRows :server="server" />

    <ShadcnAlertDialog
      :open="removeOpen"
      @update:open="(value: boolean) => (removeOpen = value)"
    >
      <ShadcnAlertDialogContent>
        <ShadcnAlertDialogHeader>
          <ShadcnAlertDialogTitle>{{
            t('settings.modelServers.removeTitle', { name: server.name })
          }}</ShadcnAlertDialogTitle>
          <ShadcnAlertDialogDescription>
            {{ t('settings.modelServers.removeBody') }}
          </ShadcnAlertDialogDescription>
        </ShadcnAlertDialogHeader>
        <ShadcnAlertDialogFooter>
          <ShadcnAlertDialogCancel>{{
            t('settings.modelServers.cancel')
          }}</ShadcnAlertDialogCancel>
          <UiButton
            variant="destructive"
            data-testid="model-server-remove-confirm"
            @click="confirmRemove"
          >
            {{ t('settings.modelServers.remove') }}
          </UiButton>
        </ShadcnAlertDialogFooter>
      </ShadcnAlertDialogContent>
    </ShadcnAlertDialog>
  </SettingsGroup>
</template>
