<script setup lang="ts">
/**
 * "Allgemein → Berechtigungen" (spec 127, US3): what the system lets HaexVault do, to look up and to
 * change later. `general/permissions/for/:feature` is the same page with that setting's permissions
 * on top. A desktop has no such permissions; opened by address the page says so (research R11).
 */
import { permissionFeature } from '~/lib/permissions/registry'

const router = useTabRouter()
const { entries, busy, requestAsync, openSettingsAsync } = usePermissions()

const feature = computed(() =>
  permissionFeature(router.route.params.feature as string | undefined),
)
</script>

<template>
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
</template>
