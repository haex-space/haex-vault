<script setup lang="ts">
import { installing, startable, usable } from '~/lib/cli-tools'
import { providerIcon } from '~/lib/models/providerIcon'
import type { CliToolProgress } from '~/types/bindings/CliToolProgress'
import type { RowState } from '~/lib/providers/rowState'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The account's part of a vendor's view (spec 121 FR-007, spec 128 US3): how it stands, sign-in,
 * sign-out, removal of the account and the switch of the stored provider. Below it the group of the
 * program, which every account of the vendor shares.
 */
const props = defineProps<{
  vendor: string
  /** What the vendor is called: the program's name. */
  vendorName: string
  /** The accounts of the vendor in this vault. */
  accountNames: readonly string[]
  title: string
  state: RowState
  status?: CliToolStatus
  progress?: CliToolProgress
  approvalsUnverified: boolean
  /** The stored provider of this vendor, if any: only a stored provider can be renamed. */
  providerId?: string | null
  displayName?: string | null
  /** The stored provider is on; absent or true means on. */
  enabled?: boolean
  /** What the provider is called without a display name. */
  defaultName: string
  connected: boolean
  connecting: boolean
  removing: boolean
  /** The device cannot run delegates, so there is nothing to sign in to. */
  connectBlocked: boolean
}>()

const emit = defineEmits<{
  install: [version?: string, acceptUntested?: boolean]
  check: []
  revert: []
  cancel: []
  connect: []
  showSignIn: []
  signOut: []
  remove: []
  removeProgram: []
}>()

const { t } = useI18n()
const removeOpen = ref(false)
const signOutOpen = ref(false)

const icon = computed(() => {
  const found = providerIcon(props.vendor, props.title)
  return 'icon' in found ? found.icon : 'lucide:server'
})

/** The sign-in is offered once the program can run. */
const canSignIn = computed(() =>
  props.status
    ? usable(props.status) &&
      startable(props.status.rating) &&
      !installing(props.status)
    : props.connected,
)

function confirmSignOut() {
  signOutOpen.value = false
  emit('signOut')
}

function confirmRemove() {
  removeOpen.value = false
  emit('remove')
}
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
      <template v-if="canSignIn">
        <UiButtonIcon
          v-if="connecting"
          :label="t('settings.cliDelegate.showSignIn')"
          @click="emit('showSignIn')"
        >
          <Icon name="lucide:app-window" class="size-4" />
        </UiButtonIcon>
        <UiButtonIcon
          v-else-if="!connected"
          :label="t('settings.cliDelegate.connect')"
          :disabled="connectBlocked"
          :data-testid="`cli-delegate-connect-${vendor}`"
          @click="emit('connect')"
        >
          <Icon name="lucide:log-in" class="size-4" />
        </UiButtonIcon>
      </template>
      <UiButtonIcon
        v-if="connected"
        :label="t('settings.cliDelegate.signOut')"
        :disabled="connecting || removing"
        :data-testid="`cli-delegate-sign-out-${vendor}`"
        @click="signOutOpen = true"
      >
        <Icon name="lucide:log-out" class="size-4" />
      </UiButtonIcon>
      <UiButtonDelete
        v-if="providerId"
        :label="t('settings.cliDelegate.removeAccount')"
        :loading="removing"
        :disabled="removing || connecting"
        :data-testid="`cli-delegate-remove-${vendor}`"
        @click="removeOpen = true"
      />
      <SettingsProviderEnabledSwitch
        v-if="providerId"
        :provider-id="providerId"
        :enabled="enabled"
        :name="title"
      />
    </SettingsRow>
    <SettingsRow
      icon="lucide:laptop"
      :title="t('settings.providers.view.environment')"
      :description="t('settings.providers.view.environmentThisDevice')"
    />
    <SettingsProviderDisplayNameRow
      v-if="providerId"
      :provider-id="providerId"
      :display-name="displayName ?? null"
      :default-name="defaultName"
    />
    <SettingsRow
      v-if="approvalsUnverified && status && usable(status)"
      :title="t('errors.delegate.approvals_unverified', { name: title })"
      :data-testid="`delegate-approvals-unverified-${vendor}`"
    />

    <ShadcnAlertDialog
      :open="signOutOpen"
      @update:open="(value: boolean) => (signOutOpen = value)"
    >
      <ShadcnAlertDialogContent>
        <ShadcnAlertDialogHeader>
          <ShadcnAlertDialogTitle>{{
            t('settings.cliDelegate.signOutTitle', { name: title })
          }}</ShadcnAlertDialogTitle>
          <ShadcnAlertDialogDescription>
            {{ t('settings.cliDelegate.signOutBody') }}
          </ShadcnAlertDialogDescription>
        </ShadcnAlertDialogHeader>
        <ShadcnAlertDialogFooter>
          <ShadcnAlertDialogCancel>{{
            t('settings.cliTools.cancel')
          }}</ShadcnAlertDialogCancel>
          <UiButton
            variant="destructive"
            :data-testid="`cli-delegate-sign-out-confirm-${vendor}`"
            @click="confirmSignOut"
          >
            {{ t('settings.cliDelegate.signOut') }}
          </UiButton>
        </ShadcnAlertDialogFooter>
      </ShadcnAlertDialogContent>
    </ShadcnAlertDialog>

    <ShadcnAlertDialog
      :open="removeOpen"
      @update:open="(value: boolean) => (removeOpen = value)"
    >
      <ShadcnAlertDialogContent>
        <ShadcnAlertDialogHeader>
          <ShadcnAlertDialogTitle>{{
            t('settings.cliDelegate.removeAccountTitle', { name: title })
          }}</ShadcnAlertDialogTitle>
          <ShadcnAlertDialogDescription>
            {{ t('settings.cliDelegate.removeAccountBody') }}
          </ShadcnAlertDialogDescription>
        </ShadcnAlertDialogHeader>
        <ShadcnAlertDialogFooter>
          <ShadcnAlertDialogCancel>{{
            t('settings.cliTools.cancel')
          }}</ShadcnAlertDialogCancel>
          <UiButton
            variant="destructive"
            :data-testid="`cli-delegate-remove-confirm-${vendor}`"
            @click="confirmRemove"
          >
            {{ t('settings.cliDelegate.removeAccount') }}
          </UiButton>
        </ShadcnAlertDialogFooter>
      </ShadcnAlertDialogContent>
    </ShadcnAlertDialog>
  </SettingsGroup>
  <SettingsProviderProgramSection
    :vendor="vendor"
    :name="vendorName"
    :account-names="accountNames"
    :state="state"
    :status="status"
    :progress="progress"
    :busy="connecting || removing"
    @install="
      (version, acceptUntested) => emit('install', version, acceptUntested)
    "
    @check="emit('check')"
    @revert="emit('revert')"
    @cancel="emit('cancel')"
    @remove="emit('removeProgram')"
  />
</template>
