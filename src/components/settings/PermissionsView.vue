<script setup lang="ts">
/**
 * "Allgemein → Berechtigungen" (spec 127, US3): what the system lets HaexVault do, to look up and to
 * change later. `general/permissions/for/:feature` is the same page with that setting's permissions
 * on top. A desktop has no such permissions; opened by address the page says so (research R11).
 */
import { useElementVisibility } from '@vueuse/core'
import { permissionFeature } from '~/lib/permissions/registry'

const { t } = useI18n()
const router = useTabRouter()
const { entries, failed, busy, readAsync, requestAsync, openSettingsAsync } =
  usePermissions()

const feature = computed(() =>
  permissionFeature(router.route.params.feature as string | undefined),
)

// A tab that is not shown stays mounted, so showing it again is no new mount (FR-010).
const root = useTemplateRef<HTMLElement>('root')
watch(useElementVisibility(root), (visible) => {
  if (visible) void readAsync()
})
</script>

<template>
  <div ref="root">
    <template v-if="entries">
      <SettingsNotOnThisDevice v-if="entries.length === 0" />
      <PermissionsList
        v-else
        :entries="entries"
        :feature="feature"
        :busy="busy"
        @request="requestAsync"
        @open-settings="openSettingsAsync"
      />
    </template>
    <div
      v-else-if="failed"
      class="flex flex-col items-start gap-2"
      data-testid="permissions-failed"
    >
      <p class="text-sm text-muted-foreground">
        {{ t('permissions.readFailed') }}
      </p>
      <!-- action-exempt: reads the states again, which the page does by itself too. -->
      <UiButton type="button" variant="outline" @click="readAsync">
        {{ t('permissions.retry') }}
      </UiButton>
    </div>
    <p
      v-else
      class="flex items-center gap-2 text-sm text-muted-foreground"
      role="status"
    >
      <Icon name="lucide:loader-circle" class="size-4 animate-spin" />
      {{ t('permissions.loading') }}
    </p>
  </div>
</template>
