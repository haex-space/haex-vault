<script setup lang="ts">
/**
 * The view "Hintergrunddienste" (spec 110 FR-031, research R15): what extensions keep running
 * without a window. One closed section per extension says how much runs; opened, it
 * lists the items by kind with their start time. The user ends one item, all of a kind or all of
 * the extension; the host ends it through the registry that owns it.
 */
import { toast } from 'vue-sonner'
import type { ActivityKind } from '@bindings/ActivityKind'
import {
  groupByKind,
  type ActivityItem,
} from '~/lib/extensions/backgroundActivity'

const { t, locale } = useI18n()
const { errString } = useErrorString()
const store = useExtensionBackgroundActivityStore()
const extensions = useExtensionsStore()

const sections = computed(() =>
  store
    .entries()
    .map(([extensionId, state]) => {
      const kinds = groupByKind(state.items).map((group) => ({
        ...group,
        label: t(
          `extensions.frame.activityKind.${group.kind}`,
          group.items.length,
        ),
      }))
      return {
        extensionId,
        name:
          extensions.list.find((e) => e.id === extensionId)?.title ??
          extensionId,
        // One short phrase: naming several kinds would push the name out of a narrow window.
        summary:
          kinds.length === 1
            ? kinds[0]!.label
            : t(
                'settings.extensions.background.running',
                { n: state.items.length },
                state.items.length,
              ),
        kinds,
      }
    })
    .sort((a, b) => a.name.localeCompare(b.name, locale.value)),
)

function since(item: ActivityItem): string {
  return t('settings.extensions.background.since', {
    time: new Date(item.startedAt).toLocaleString(locale.value),
  })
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
  <section class="flex flex-col gap-3">
    <p
      v-if="sections.length === 0"
      class="px-1 text-sm text-muted-foreground"
      data-testid="extension-background-none"
    >
      {{ t('settings.extensions.background.none') }}
    </p>
    <SettingsAccordion
      v-for="section in sections"
      :key="section.extensionId"
      :title="section.name"
      :summary="section.summary"
      :data-extension-id="section.extensionId"
      data-testid="extension-background-extension"
    >
      <SettingsRow
        :title="t('settings.extensions.background.endAll')"
        data-testid="extension-background-end-all"
      >
        <UiButton
          type="button"
          variant="destructive"
          size="sm"
          @click="endAsync(section.extensionId)"
        >
          {{ t('settings.extensions.background.endAllButton') }}
        </UiButton>
      </SettingsRow>
      <template v-for="group in section.kinds" :key="group.kind">
        <!-- With one kind the summary and "end all" above already say and do this. -->
        <SettingsRow
          v-if="section.kinds.length > 1"
          data-testid="extension-background-kind"
        >
          <template #title>
            <span class="text-sm font-semibold">{{ group.label }}</span>
          </template>
          <UiButton
            v-if="group.items.length > 1"
            type="button"
            variant="outline"
            size="sm"
            @click="endAsync(section.extensionId, group.kind)"
          >
            {{ t('settings.extensions.background.endKind') }}
          </UiButton>
        </SettingsRow>
        <SettingsRow
          v-for="item in group.items"
          :key="`${item.kind}:${item.id}`"
          :description="since(item)"
          data-testid="extension-background-item"
        >
          <template #title>
            <span class="break-all">{{ item.id }}</span>
          </template>
          <UiButton
            type="button"
            variant="outline"
            size="sm"
            @click="endAsync(section.extensionId, item.kind, item.id)"
          >
            {{ t('settings.extensions.background.end') }}
          </UiButton>
        </SettingsRow>
      </template>
    </SettingsAccordion>
  </section>
</template>
