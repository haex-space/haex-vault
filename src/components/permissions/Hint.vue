<script setup lang="ts">
/**
 * Spec 127 (FR-015): directly above a setting that is on and lacks its permission. It names the
 * permission, leads to it and can be dismissed for this vault on this device (research R10).
 */
import { toast } from 'vue-sonner'
import {
  hintPermissions,
  hintPrefKey,
  PERMISSIONS,
  type PermissionFeature,
} from '~/lib/permissions/registry'
import type { PrefScope } from '~/composables/usePreferences'

// Shown only while the setting is on (`v-if` at its place): a setting that is off reads nothing.
const props = defineProps<{ feature: PermissionFeature }>()

const { t } = useI18n()
const { errString } = useErrorString()
const { entries } = usePermissions({ reportUnread: false })
const { getPrefAsync, setPrefAsync } = usePreferences()
const { currentDeviceInfoAsync } = useDevice()
const openApp = useAction('wm.app.open')

/** `undefined` until read, so a dismissed hint does not show for a moment. */
const dismissed = ref<string | null>()
const scope = ref<PrefScope>()

const missing = computed(() =>
  dismissed.value !== undefined
    ? hintPermissions(entries.value ?? [], props.feature, dismissed.value)
    : [],
)
const names = computed(() =>
  PERMISSIONS.filter((each) => missing.value.includes(each.id))
    .map((each) => t(each.nameKey))
    .join(', '),
)

function open() {
  void openApp({
    appId: 'system.settings',
    at: `/general/permissions/for/${props.feature}`,
  })
}

async function dismissAsync() {
  if (!scope.value) return
  const value = JSON.stringify(missing.value)
  try {
    // action-exempt: which hints the person no longer wants to see is their own choice.
    await setPrefAsync(scope.value, hintPrefKey(props.feature), value)
    dismissed.value = value
  } catch (error) {
    toast.error(errString(error))
  }
}

/** A value that cannot be read counts as not dismissed. */
async function readAsync() {
  try {
    scope.value ??= {
      kind: 'device',
      uuid: (await currentDeviceInfoAsync()).vaultDeviceUuid,
    }
    dismissed.value = await getPrefAsync(
      scope.value,
      hintPrefKey(props.feature),
    )
  } catch (error) {
    toast.error(errString(error), { id: 'permissions-hint' })
    dismissed.value = null
  }
}

onMounted(readAsync)
// Another window of the settings may have dismissed it.
onVaultTablesChanged(['preferences'], () => readAsync())
</script>

<template>
  <SettingsGroup
    v-if="missing.length > 0"
    :data-testid="`permission-hint-${feature}`"
  >
    <SettingsRow
      icon="lucide:shield-alert"
      :title="t('permissions.hint.title', { name: names })"
      :description="t(`permissions.hint.effect.${feature}`)"
    >
      <UiButton
        type="button"
        size="sm"
        variant="outline"
        :data-testid="`permission-hint-${feature}-open`"
        @click="open"
      >
        {{ t('permissions.hint.open') }}
      </UiButton>
      <!-- Without this device's id there is nowhere to keep a dismissal. -->
      <UiButton
        v-if="scope"
        type="button"
        size="sm"
        variant="ghost"
        :data-testid="`permission-hint-${feature}-dismiss`"
        @click="dismissAsync"
      >
        {{ t('permissions.hint.dismiss') }}
      </UiButton>
    </SettingsRow>
  </SettingsGroup>
</template>
