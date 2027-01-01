<script setup lang="ts">
/**
 * Says on a page, its history and its editor that the page is in the trash, and restores it
 * (spec 133, FR-011).
 */
defineProps<{ page: string }>()

const { t } = useI18n()
const { restoring, restoreAsync } = useWikiRestore()
</script>

<template>
  <div
    class="flex flex-wrap items-center gap-3 rounded-xl bg-muted p-4 text-sm"
    role="status"
    data-testid="wiki-trashed"
  >
    <Icon name="lucide:trash-2" class="size-4 shrink-0" />
    <p class="min-w-0 flex-1 basis-60">{{ t('wiki.trash.notice') }}</p>
    <UiButton
      type="button"
      variant="outline"
      size="sm"
      :loading="restoring !== null"
      data-testid="wiki-restore"
      @click="restoreAsync(page)"
    >
      {{ t('wiki.trash.restore') }}
    </UiButton>
  </div>
</template>
