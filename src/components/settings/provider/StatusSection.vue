<script setup lang="ts">
import {
  installable,
  installing,
  isolationKey,
  progressFraction,
  revertible,
  startable,
  untestedOffer,
  updatable,
  usable,
} from '~/lib/cli-tools'
import { providerIcon } from '~/lib/models/providerIcon'
import type { CliToolProgress } from '~/types/bindings/CliToolProgress'
import type { RowState } from '~/lib/providers/rowState'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The first group of a vendor's view, labelled with the provider's name (spec 121 FR-007): how it
 * stands (the same line as its row, with its size before an install) and every action on the
 * provider itself in that one row: install with its progress, cancel, update, go back from an
 * update that has not run yet (spec 094), sign-in, removal and, last, the switch of the stored provider. Nothing updates silently; the new
 * state is the feedback of every click. Below: where it runs, what else is to know about the version in use, how far its processes are kept inside the vault
 * (spec 094 FR-021), and, while it is true, that its approvals are not yet verified (spec 096
 * FR-010). While the program is not installed there is no sign-in to offer.
 */
const props = defineProps<{
  vendor: string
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
}>()

const { t, locale } = useI18n()
const text = useProviderText()
const removeOpen = ref(false)
const signOutOpen = ref(false)
const untestedOpen = ref(false)

/** The newer version that needs a confirmation before it is installed (spec 122 FR-008). */
const untested = computed(() =>
  props.status ? untestedOffer(props.status) : null,
)
/** The newest tested version, when it is not the one in use. */
const tested = computed(() => {
  const version = props.status?.latestListedVersion
  return version && version !== props.status?.installedVersion ? version : null
})
/** The update button: an untested version asks first, a tested one installs. */
function update() {
  if (untested.value) untestedOpen.value = true
  else emit('install')
}
const checkedAt = computed(() => {
  const seconds = props.status?.checkedAt
  return seconds ? new Date(seconds * 1000).toLocaleString(locale.value) : null
})

const icon = computed(() => {
  const found = providerIcon(props.vendor, props.title)
  return 'icon' in found ? found.icon : 'lucide:server'
})

/** The width of a running install, for the backdrop of the row. */
const percent = computed(() => {
  const fraction = progressFraction(props.progress)
  return fraction === null ? null : fraction * 100
})

/** The sign-in is offered once the program can run. */
const canSignIn = computed(() =>
  props.status
    ? usable(props.status) &&
      startable(props.status.rating) &&
      !installing(props.status)
    : props.connected,
)

/**
 * There is something to remove: a program in any state of its files, or a stored provider. A
 * signed-out provider is not `connected` but keeps its row, which can still be removed.
 */
const removable = computed(() => {
  const status = props.status
  const stored = Boolean(props.providerId)
  if (!status) return stored || props.connected
  return (
    !installing(status) &&
    (usable(status) || status.state === 'needs_reinstall' || stored)
  )
})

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
      <template v-if="status && installing(status)" #backdrop>
        <UiProgress :value="percent" variant="backdrop" />
      </template>
      <template #description>
        <SettingsProviderStateLine :vendor="vendor" :state="state" />
      </template>
      <UiButtonIcon
        v-if="status && installing(status)"
        :label="t('settings.cliTools.cancel')"
        :data-testid="`cli-tool-cancel-${vendor}`"
        @click="emit('cancel')"
      >
        <Icon name="lucide:x" class="size-4" />
      </UiButtonIcon>
      <template v-else>
        <UiButtonIcon
          v-if="status && installable(status)"
          :label="t('settings.cliTools.install')"
          :data-testid="`cli-tool-install-${vendor}`"
          @click="emit('install')"
        >
          <Icon name="lucide:download" class="size-4" />
        </UiButtonIcon>
        <UiButtonIcon
          v-if="status && updatable(status)"
          :label="t('settings.cliTools.update')"
          :data-testid="`cli-tool-update-${vendor}`"
          @click="update"
        >
          <Icon name="lucide:circle-arrow-up" class="size-4" />
        </UiButtonIcon>
        <UiButtonIcon
          v-else-if="status && revertible(status)"
          :label="
            t('settings.cliTools.revert', { version: status.previousVersion })
          "
          :data-testid="`cli-tool-revert-${vendor}`"
          @click="emit('revert')"
        >
          <Icon name="lucide:undo-2" class="size-4" />
        </UiButtonIcon>
        <UiButtonIcon
          v-if="status && installable(status) && untested"
          :label="t('settings.cliTools.installUntested', { version: untested })"
          :data-testid="`cli-tool-install-untested-${vendor}`"
          @click="untestedOpen = true"
        >
          <Icon name="lucide:circle-arrow-up" class="size-4" />
        </UiButtonIcon>
        <UiButtonIcon
          v-if="status?.checksUpdates"
          :label="t('settings.cliTools.checkUpdates')"
          :data-testid="`cli-tool-check-${vendor}`"
          @click="emit('check')"
        >
          <Icon name="lucide:refresh-cw" class="size-4" />
        </UiButtonIcon>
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
        v-if="removable"
        :label="t('settings.cliTools.remove')"
        :loading="removing"
        :disabled="removing || connecting"
        :data-testid="`cli-tool-remove-${vendor}`"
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
      v-for="(note, index) in state.notes"
      :key="index"
      :title="text.render(note)"
      :data-testid="`cli-tool-note-${vendor}`"
    />
    <SettingsRow
      v-if="status && usable(status)"
      :title="
        status.rating === 'untested'
          ? t('settings.cliTools.isolation.notMeasured')
          : t(isolationKey(status))
      "
      :data-testid="`cli-tool-isolation-${vendor}`"
    />
    <SettingsRow
      v-if="status && usable(status) && status.rating !== 'tested' && tested"
      :title="t('settings.cliTools.useTested', { version: tested })"
    >
      <UiButtonIcon
        :label="t('settings.cliTools.useTested', { version: tested })"
        :disabled="installing(status)"
        :data-testid="`cli-tool-use-tested-${vendor}`"
        @click="emit('install')"
      >
        <Icon name="lucide:shield-check" class="size-4" />
      </UiButtonIcon>
    </SettingsRow>
    <SettingsRow
      v-if="status && checkedAt"
      :title="t('settings.cliTools.checkedAt', { time: checkedAt })"
    />
    <SettingsProviderUntestedVersionDialog
      v-if="untested"
      v-model:open="untestedOpen"
      :name="title"
      :version="untested"
      :installed="status?.installedVersion ?? null"
      :tested="tested"
      @install="emit('install', untested, true)"
      @install-tested="emit('install')"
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
            t('settings.cliTools.removeTitle', { name: title })
          }}</ShadcnAlertDialogTitle>
          <ShadcnAlertDialogDescription>
            {{ t('settings.cliTools.removeBody') }}
          </ShadcnAlertDialogDescription>
        </ShadcnAlertDialogHeader>
        <ShadcnAlertDialogFooter>
          <ShadcnAlertDialogCancel>{{
            t('settings.cliTools.cancel')
          }}</ShadcnAlertDialogCancel>
          <UiButton
            variant="destructive"
            :data-testid="`cli-tool-remove-confirm-${vendor}`"
            @click="confirmRemove"
          >
            {{ t('settings.cliTools.remove') }}
          </UiButton>
        </ShadcnAlertDialogFooter>
      </ShadcnAlertDialogContent>
    </ShadcnAlertDialog>
  </SettingsGroup>
</template>
