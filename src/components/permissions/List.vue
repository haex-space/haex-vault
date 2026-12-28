<script setup lang="ts">
/**
 * The permissions of the system with their reasons (spec 127, FR-009, contracts/ui.md): groups
 * needed for a setting, recommended, optional and allowed. The view that shows it owns the states
 * (`usePermissions`), so that its own buttons see them too.
 */
import type { SystemPermission } from '@bindings/SystemPermission'
import type { SystemPermissionState } from '@bindings/SystemPermissionState'
import {
  PERMISSION_FEATURES,
  permissionSections,
  type PermissionFeature,
  type PermissionSectionId,
} from '~/lib/permissions/registry'

const props = defineProps<{
  entries: readonly {
    permission: SystemPermission
    state: SystemPermissionState
  }[]
  /** The setting that led here; its missing permissions stand on top. */
  feature?: PermissionFeature
  busy: SystemPermission | null
}>()

const emit = defineEmits<{
  /** The system can still ask. */
  request: [permission: SystemPermission]
  /** Only the system's settings help. */
  openSettings: []
}>()

const { t } = useI18n()

const sections = computed(() =>
  permissionSections(props.entries, props.feature),
)

function label(id: PermissionSectionId): string {
  if (id !== 'needed') return t(`permissions.groups.${id}`)
  return t('permissions.groups.needed', {
    setting: t(PERMISSION_FEATURES[props.feature!].settingKey),
  })
}

function asks(state: SystemPermissionState): boolean {
  return state === 'undecided' || state === 'refused'
}

// action-exempt: the answer to a system permission is the person's own, never an agent's.
function onAct(permission: SystemPermission, state: SystemPermissionState) {
  if (asks(state)) emit('request', permission)
  else emit('openSettings')
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <SettingsGroup
      v-for="section in sections"
      :key="section.id"
      :label="label(section.id)"
      :data-testid="`permissions-group-${section.id}`"
    >
      <SettingsRow
        v-for="row in section.rows"
        :key="row.description.id"
        :icon="row.description.icon"
        :title="t(row.description.nameKey)"
        :description="t(row.description.reasonKey)"
        :data-testid="`permission-${row.description.id}`"
        :data-state="row.state"
      >
        <span
          v-if="row.state === 'granted'"
          class="flex items-center gap-1 text-sm text-muted-foreground"
        >
          <Icon name="lucide:check" class="size-4 shrink-0" />
          {{ t('permissions.granted') }}
        </span>
        <UiButton
          v-else
          type="button"
          variant="outline"
          :loading="busy === row.description.id"
          :disabled="busy !== null"
          :data-testid="`permission-${row.description.id}-action`"
          @click="onAct(row.description.id, row.state)"
        >
          {{
            asks(row.state)
              ? t('permissions.allow')
              : t('permissions.allowInSettings')
          }}
        </UiButton>
      </SettingsRow>
    </SettingsGroup>
  </div>
</template>
