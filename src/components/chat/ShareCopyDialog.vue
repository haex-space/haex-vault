<script setup lang="ts">
/** "Kopieren nach…" of a share card (spec 125 FR-006): picks the folder the file is copied to. */
import { toast } from 'vue-sonner'
import type { SourceRef } from '@bindings/SourceRef'
import type { Sources } from '@bindings/Sources'
import type { PickedFolder } from '~/components/files/FolderPicker.vue'

defineProps<{ name: string }>()
const emit = defineEmits<{
  copy: [target: { source: SourceRef; path: string }]
  close: []
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const { sourcesAsync } = useFiles()
const sources = ref<Sources | null>(null)
const target = ref<PickedFolder | null>(null)

async function loadAsync() {
  try {
    sources.value = await sourcesAsync()
  } catch (error) {
    toast.error(errString(error))
  }
}
void loadAsync()
const { granted, requestAsync } = useFilesAllAccess(() => void loadAsync())

function copy() {
  if (target.value)
    emit('copy', { source: target.value.source, path: target.value.path })
}
</script>

<template>
  <UiDrawerModal
    open
    :title="t('chat.share.copyTitle', { file: name })"
    @update:open="(open: boolean) => open || emit('close')"
  >
    <template #content>
      <div class="flex flex-col gap-3 px-6 py-2" data-testid="chat-share-copy">
        <!-- Storages can be picked without it; only this device's folders need it (Android). -->
        <FilesAllFilesAccess v-if="granted === false" @request="requestAsync" />
        <FilesFolderPicker
          v-model="target"
          :sources="sources"
          name="share-copy"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2">
        <UiButton
          type="button"
          variant="outline"
          data-testid="chat-share-copy-cancel"
          @click="emit('close')"
        >
          {{ t('chat.cancel') }}
        </UiButton>
        <UiButton
          type="button"
          :disabled="!target"
          data-testid="chat-share-copy-confirm"
          @click="copy"
        >
          {{ t('chat.share.copyHere') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
