<script setup lang="ts">
/**
 * Copies from other devices that the closing of the vault interrupted (spec 125 FR-016), above the
 * transfer bar: each goes on with "Fortsetzen", as a transfer of this tab, or goes with "Verwerfen".
 */
import { toast } from 'vue-sonner'
import { formatFileSize } from '~/lib/passwords/format'

defineProps<{ tabId: string }>()

const { t } = useI18n()
const { errString } = useErrorString()
const store = useFilesTransfersStore()

onMounted(() => void run(() => store.loadInterruptedAsync()))

async function run(work: () => Promise<void>) {
  try {
    await work()
  } catch (cause) {
    toast.error(errString(cause))
  }
}
</script>

<template>
  <div
    v-if="store.interrupted.length"
    class="flex shrink-0 flex-col gap-1 border-t bg-background px-3 py-2"
    data-testid="files-interrupted"
  >
    <div
      v-for="copy in store.interrupted"
      :key="copy.id"
      class="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm"
    >
      <Icon
        name="lucide:circle-pause"
        class="size-4 shrink-0 text-muted-foreground"
      />
      <div class="flex min-w-0 flex-1 basis-40 flex-col">
        <span class="truncate font-medium">{{ copy.name }}</span>
        <span class="truncate text-xs text-muted-foreground"
          >{{ t('files.transfer.interrupted') }} ·
          {{ formatFileSize(copy.bytesDone) }} /
          {{ formatFileSize(copy.bytesTotal) }}</span
        >
      </div>
      <UiButton
        size="sm"
        variant="outline"
        :disabled="store.settling.includes(copy.id)"
        data-testid="files-interrupted-continue"
        @click="run(() => store.continueAsync(copy, tabId))"
      >
        {{ t('files.transfer.resume') }}
      </UiButton>
      <UiButton
        size="sm"
        variant="ghost"
        :disabled="store.settling.includes(copy.id)"
        data-testid="files-interrupted-discard"
        @click="run(() => store.discardAsync(copy))"
      >
        {{ t('files.transfer.discard') }}
      </UiButton>
    </div>
  </div>
</template>
