<script setup lang="ts">
/**
 * What extensions keep running without a window (spec 110 FR-031, research R15): shells, folder
 * and mailbox watches, lobbies and model jobs, per extension, with its start time. The user ends
 * one item or all of an extension; the host ends it through the registry that owns it. Shows
 * nothing while nothing runs.
 */
import { toast } from 'vue-sonner'
import type { ActivityKind } from '@bindings/ActivityKind'
import type { ActivityItem } from '~/lib/extensions/backgroundActivity'

const { t, locale } = useI18n()
const { errString } = useErrorString()
const store = useExtensionBackgroundActivityStore()
const extensions = useExtensionsStore()

const groups = computed(() =>
  store.entries().map(([extensionId, state]) => ({
    extensionId,
    name:
      extensions.list.find((e) => e.id === extensionId)?.title ?? extensionId,
    items: state.items,
  })),
)

function started(item: ActivityItem): string {
  return new Date(item.startedAt).toLocaleString(locale.value)
}

async function endAsync(extensionId: string, kind?: ActivityKind, id?: string) {
  try {
    await store.endAsync(extensionId, kind, id)
  } catch (error) {
    toast.error(errString(error))
  }
}
</script>

<template>
  <template v-if="groups.length > 0">
    <SettingsGroup
      v-for="group in groups"
      :key="group.extensionId"
      :label="t('settings.extensions.background.title', { name: group.name })"
    >
      <SettingsRow
        v-for="item in group.items"
        :key="`${item.kind}:${item.id}`"
        :title="t(`extensions.frame.activityKind.${item.kind}`, 1)"
        :description="`${item.id} · ${started(item)}`"
        data-testid="extension-background-item"
      >
        <UiButton
          variant="outline"
          size="sm"
          @click="endAsync(group.extensionId, item.kind, item.id)"
        >
          {{ t('settings.extensions.background.end') }}
        </UiButton>
      </SettingsRow>
      <SettingsRow
        :title="t('settings.extensions.background.endAll')"
        data-testid="extension-background-end-all"
      >
        <UiButton
          variant="destructive"
          size="sm"
          @click="endAsync(group.extensionId)"
        >
          {{ t('settings.extensions.background.endAllButton') }}
        </UiButton>
      </SettingsRow>
    </SettingsGroup>
  </template>
</template>
