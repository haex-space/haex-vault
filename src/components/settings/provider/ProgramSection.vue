<script setup lang="ts">
import {
  installable,
  installing,
  isolationKey,
  progressFraction,
  revertible,
  untestedOffer,
  updatable,
  usable,
} from '~/lib/cli-tools'
import type { CliToolProgress } from '~/types/bindings/CliToolProgress'
import type { RowState } from '~/lib/providers/rowState'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The program of a vendor's view (spec 094, spec 128 US3): install with its progress, cancel,
 * update, go back from an update that has not run yet, and removal. Every account of the vendor
 * uses it, so removing it asks by naming them. Nothing updates silently; the new state is the
 * feedback of every click. Below: what else is to know about the version in use and how far its
 * processes are kept inside the vault (FR-021).
 */
const props = defineProps<{
  vendor: string
  name: string
  accountNames: readonly string[]
  state: RowState
  status?: CliToolStatus
  progress?: CliToolProgress
  /** A sign-in or a removal of the view is under way. */
  busy: boolean
}>()

const emit = defineEmits<{
  install: [version?: string, acceptUntested?: boolean]
  check: []
  revert: []
  cancel: []
  remove: []
}>()

const { t, locale } = useI18n()
const text = useProviderText()
const removeOpen = ref(false)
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

/** The width of a running install, for the backdrop of the row. */
const percent = computed(() => {
  const fraction = progressFraction(props.progress)
  return fraction === null ? null : fraction * 100
})

/** There is a program to remove, in any state of its files. */
const removable = computed(() => {
  const status = props.status
  return (
    status !== undefined &&
    !installing(status) &&
    (usable(status) ||
      status.state === 'needs_reinstall' ||
      // An unsupported device keeps the files of a program another one installed.
      props.accountNames.length > 0)
  )
})

/** Removing the program says which accounts cannot be used here without it. */
const removeBody = computed(() => {
  const body = t('settings.cliTools.removeBody')
  return props.accountNames.length > 0
    ? `${body} ${t('settings.cliTools.removeAccounts', { accounts: props.accountNames.join(', ') })}`
    : body
})

function confirmRemove() {
  removeOpen.value = false
  emit('remove')
}
</script>

<template>
  <SettingsGroup v-if="status" :label="t('settings.cliTools.title', { name })">
    <SettingsRow
      icon="lucide:package"
      :title="t('settings.cliTools.program')"
      :description="t('settings.cliTools.programNote', { name })"
      :data-testid="`cli-tool-program-${vendor}`"
    >
      <template v-if="status && installing(status)" #backdrop>
        <UiProgress :value="percent" variant="backdrop" />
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
      <UiButtonDelete
        v-if="removable"
        :label="t('settings.cliTools.remove')"
        :disabled="busy"
        :data-testid="`cli-tool-remove-${vendor}`"
        @click="removeOpen = true"
      />
    </SettingsRow>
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
      :name="name"
      :version="untested"
      :installed="status?.installedVersion ?? null"
      :tested="tested"
      @install="emit('install', untested, true)"
      @install-tested="emit('install')"
    />
    <ShadcnAlertDialog
      :open="removeOpen"
      @update:open="(value: boolean) => (removeOpen = value)"
    >
      <ShadcnAlertDialogContent>
        <ShadcnAlertDialogHeader>
          <ShadcnAlertDialogTitle>{{
            t('settings.cliTools.removeTitle', { name })
          }}</ShadcnAlertDialogTitle>
          <ShadcnAlertDialogDescription>
            {{ removeBody }}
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
