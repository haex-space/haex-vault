<script setup lang="ts">
import { addChoices, type AddChoice } from '~/lib/providers/addChoices'
import { providerIcon } from '~/lib/models/providerIcon'

/**
 * The last group of the providers list (spec 121 US5, FR-025): one row "Add provider" that opens
 * the choices below it: each vendor not connected yet on this device (its view opens at the
 * install and sign-in actions; nothing is stored before the person acts there) and the
 * OpenAI-compatible server, which opens a short form. Nothing is created before the form is
 * confirmed.
 */
const props = defineProps<{
  /** The vendors the list shows, in list order. */
  vendors: readonly string[]
  connected: (vendor: string) => boolean
  vendorTitle: (vendor: string) => string
}>()

const { t } = useI18n()

type Step = 'closed' | 'choose' | 'endpoint'
const step = ref<Step>('closed')

const choices = computed<AddChoice[]>(() =>
  addChoices({ vendors: props.vendors, connected: props.connected }),
)

/** While the form is open the row does nothing: the form closes with its own Cancel, or when it is done. */
function toggle() {
  if (step.value === 'endpoint') return
  step.value = step.value === 'closed' ? 'choose' : 'closed'
}

function iconOf(vendor: string): string {
  const found = providerIcon(vendor, vendor)
  return 'icon' in found ? found.icon : 'lucide:server'
}
</script>

<template>
  <SettingsGroup>
    <SettingsRow
      icon="lucide:plus"
      :title="t('settings.providers.add.title')"
      :description="t('settings.providers.add.description')"
      navigates
      data-testid="provider-add"
      @select="toggle"
    />
    <template v-if="step === 'choose'">
      <template
        v-for="choice in choices"
        :key="choice.kind === 'vendor' ? choice.vendor : 'endpoint'"
      >
        <SettingsRow
          v-if="choice.kind === 'vendor'"
          :icon="iconOf(choice.vendor)"
          :title="vendorTitle(choice.vendor)"
          :description="t('settings.providers.add.vendor')"
          :to="`/ai/providers/${choice.vendor}`"
          :data-testid="`provider-add-vendor-${choice.vendor}`"
        />
        <SettingsRow
          v-else
          icon="lucide:server"
          :title="t('settings.providers.add.endpoint')"
          :description="t('settings.providers.add.endpointHint')"
          navigates
          data-testid="provider-add-choose-endpoint"
          @select="step = 'endpoint'"
        />
      </template>
    </template>
    <SettingsProviderAddEndpointForm
      v-else-if="step === 'endpoint'"
      @done="step = 'closed'"
    />
  </SettingsGroup>
</template>
