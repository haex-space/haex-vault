<script setup lang="ts">
import type { DelegateVendor } from '~/composables/useProviders'
import { installing, usable } from '~/lib/cli-tools'
import { vendorState } from '~/lib/providers/rowState'
import { formatSpeed } from '~/lib/transferSpeed'

/**
 * The view of one subscription provider (spec 121 US2): status, setup, account and models, with
 * every control the provider's row had before (FR-008). The state it reads and the actions it runs
 * are those of `useDelegateVendor`; this view lays them out and owns the sign-in dialogs.
 */
const props = defineProps<{ vendor: DelegateVendor }>()

const { t } = useI18n()
const { capabilities } = useDeviceCapabilities()
const delegate = useDelegateVendor(props.vendor)
const { cliTools } = delegate

const status = computed(() => cliTools.statusOf(props.vendor))
const progress = computed(() => cliTools.progress[props.vendor])

const speed = useTransferSpeed(() =>
  progress.value?.phase === 'downloading' ? progress.value.bytesDone : null,
)

const state = computed(() =>
  vendorState({
    status: status.value,
    progress: progress.value,
    speedText: speed.value === null ? null : formatSpeed(speed.value),
    connected: Boolean(delegate.provider.value),
    connecting: delegate.connecting.value,
    approvalsUnverified: delegate.approvalsUnverified.value,
  }),
)

const connectBlocked = computed(
  () => capabilities.value?.cliDelegates === false,
)
const runtimeReady = computed(() =>
  status.value
    ? usable(status.value) && !installing(status.value)
    : Boolean(delegate.provider.value),
)
const showView = computed(
  () =>
    Boolean(status.value) ||
    Boolean(delegate.provider.value) ||
    cliTools.statusFailed.value,
)
</script>

<template>
  <div class="flex flex-col gap-6" :data-testid="`provider-view-${vendor}`">
    <SettingsNotOnThisDevice v-if="connectBlocked" />
    <div v-if="delegate.loading.value" class="text-sm text-muted-foreground">
      {{ t('onboarding.wizard.loadingDeviceInfo') }}
    </div>
    <template v-else-if="showView">
      <SettingsProviderStatusSection
        :vendor="vendor"
        :title="delegate.label.value"
        :state="state"
        :status="status"
        :approvals-unverified="delegate.approvalsUnverified.value"
      />
      <SettingsProviderRuntimeSection
        :vendor="vendor"
        :title="delegate.label.value"
        :status="status"
        :progress="progress"
        :connected="Boolean(delegate.provider.value)"
        :connecting="delegate.connecting.value"
        :removing="delegate.removing.value"
        @install="cliTools.installAsync(vendor)"
        @revert="cliTools.revertAsync(vendor)"
        @cancel="cliTools.cancelAsync(vendor)"
        @remove="delegate.onRemove()"
      />
      <SettingsProviderAccountSection
        :vendor="vendor"
        :status="status"
        :connected="Boolean(delegate.provider.value)"
        :connecting="delegate.connecting.value"
        :connect-blocked="connectBlocked"
        @connect="delegate.onConnect()"
        @show-sign-in="delegate.signInOpen.value = true"
      />
      <SettingsProviderModelsSection
        :vendor="vendor"
        :provider-id="delegate.provider.value?.id ?? null"
        :refreshing="delegate.refreshing.value"
        :runtime-ready="runtimeReady"
        @refresh="delegate.onRefreshModels()"
      />
    </template>

    <SettingsDelegateEmailDialog
      v-if="delegate.asksForEmail"
      v-model:open="delegate.emailOpen.value"
      v-model:email="delegate.emailInput.value"
      :title="
        t('settings.cliDelegate.signInTitle', { name: delegate.label.value })
      "
      :submitting="delegate.connecting.value"
      @submit="delegate.onSubmitEmail()"
    />
    <SettingsDelegateSignInDialog
      v-model:open="delegate.signInOpen.value"
      v-model:code="delegate.codeInput.value"
      :title="
        t('settings.cliDelegate.signInTitle', { name: delegate.label.value })
      "
      :url="delegate.progressUrl.value"
      :device-code="delegate.progressCode.value"
      :awaiting-code="delegate.awaitingCode.value"
      :submitting="delegate.submitting.value"
      @submit="delegate.onSubmitCode()"
    />
  </div>
</template>
