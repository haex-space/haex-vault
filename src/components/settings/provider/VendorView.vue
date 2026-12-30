<script setup lang="ts">
import type { DelegateVendor } from '~/composables/useProviders'
import { installing, usable } from '~/lib/cli-tools'
import { vendorState } from '~/lib/providers/rowState'
import { formatSpeed } from '~/lib/transferSpeed'

/**
 * The view of one subscription provider (spec 121 US2): status (with every action on the provider) and models, with
 * every control the provider's row had before (FR-008). The state it reads and the actions it runs
 * are those of `useDelegateVendor`; this view lays them out and owns the sign-in dialogs.
 */
const props = defineProps<{
  vendor: DelegateVendor
  /** The account of the view; without it the view is the vendor's, where one is added. */
  accountId?: string
}>()

const { t } = useI18n()
const { capabilities } = useDeviceCapabilities()
const delegate = useDelegateVendor(props.vendor, props.accountId)
const { cliTools } = delegate

const status = computed(() => cliTools.statusOf(props.vendor))
const progress = computed(() => cliTools.progress[props.vendor])

// Opening the view asks the vendor (spec 122 FR-012), never the opening of the vault.
let asked = false
watchEffect(() => {
  if (asked || !status.value?.checksUpdates) return
  asked = true
  void cliTools.checkAsync(props.vendor, false)
})

const speed = useTransferSpeed(() =>
  progress.value?.phase === 'downloading' ? progress.value.bytesDone : null,
)

/** The account's name, else the vendor's. */
const title = computed(
  () => delegate.provider.value?.name ?? delegate.label.value,
)

/** Signed in: a stored provider that still has its credentials (a signed-out one keeps its row). */
const connected = computed(() =>
  Boolean(delegate.provider.value?.hasCredentials),
)

const state = computed(() =>
  vendorState({
    enabled: delegate.provider.value?.enabled,
    status: status.value,
    progress: progress.value,
    speedText: speed.value === null ? null : formatSpeed(speed.value),
    connected: connected.value,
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
    : connected.value,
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
        :vendor-name="delegate.label.value"
        :account-names="delegate.accounts.value.map((account) => account.name)"
        :title="title"
        :default-name="
          delegate.provider.value?.defaultName ?? delegate.label.value
        "
        :provider-id="delegate.provider.value?.id ?? null"
        :display-name="delegate.provider.value?.displayName ?? null"
        :enabled="delegate.provider.value?.enabled"
        :state="state"
        :status="status"
        :progress="progress"
        :approvals-unverified="delegate.approvalsUnverified.value"
        :connected="connected"
        :connecting="delegate.connecting.value"
        :removing="delegate.removing.value"
        :connect-blocked="connectBlocked"
        @install="
          (version, acceptUntested) =>
            cliTools.installAsync(vendor, version, acceptUntested)
        "
        @check="cliTools.checkAsync(vendor, true)"
        @revert="cliTools.revertAsync(vendor)"
        @cancel="cliTools.cancelAsync(vendor)"
        @connect="delegate.onConnect()"
        @show-sign-in="delegate.signInOpen.value = true"
        @sign-out="delegate.onSignOut()"
        @remove="delegate.onRemove()"
        @remove-program="delegate.onRemoveProgram()"
      />
      <SettingsProviderModelsSection
        :vendor="vendor"
        :provider-id="connected ? (delegate.provider.value?.id ?? null) : null"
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
