<script setup lang="ts">
/**
 * What is attached to the message being composed (spec 011 FR-013), as chips in the first row of
 * the input box. An image's chip opens its preview (FR-020); the others only show their name. The
 * row sits above the text so the controls below stay where they are, whatever is attached.
 */
import type { ComposerAttachment } from '~/components/chat/ComposerAttachments.vue'

defineProps<{
  attachments: ComposerAttachment[]
}>()

const emit = defineEmits<{
  remove: [id: string]
}>()

const { t } = useI18n()

const previewing = ref<ComposerAttachment | null>(null)
const previewOpen = computed({
  get: () => previewing.value !== null,
  set: (open: boolean) => {
    if (!open) previewing.value = null
  },
})
</script>

<template>
  <div
    class="flex min-w-0 flex-wrap items-center gap-1.5 border-b border-border px-3 pb-3 pt-3"
    data-testid="chat-attachments"
  >
    <div
      v-for="attachment in attachments"
      :key="attachment.id"
      class="flex max-w-full shrink-0 items-center gap-1 rounded-lg border border-border/70 bg-muted/20 py-1 pl-2 pr-1 text-xs"
      :class="{ 'text-destructive': !attachment.info.usable }"
      :title="attachment.info.reason ?? attachment.info.name"
      data-testid="chat-attachment"
    >
      <template v-if="!attachment.info.usable">
        <Icon
          name="lucide:circle-alert"
          class="size-3 shrink-0"
          aria-hidden="true"
        />
        <span class="sr-only">{{ attachment.info.reason }}</span>
      </template>
      <UiButton
        v-if="attachment.info.kind === 'image'"
        variant="link"
        class="block h-auto max-w-[12rem] truncate rounded p-0 text-xs font-normal text-current underline-offset-2"
        :aria-label="
          t('chat.composer.attachments.preview', { name: attachment.info.name })
        "
        @click="previewing = attachment"
      >
        {{ attachment.info.name }}
      </UiButton>
      <span v-else class="max-w-[12rem] truncate">{{
        attachment.info.name
      }}</span>
      <UiButtonClose
        class="size-5 rounded-full"
        icon-class="size-3"
        :label="
          t('chat.composer.attachments.remove', { name: attachment.info.name })
        "
        size="icon-sm"
        @click="emit('remove', attachment.id)"
      />
    </div>
    <ChatComposerAttachmentPreview
      v-model:open="previewOpen"
      :attachment="previewing"
    />
  </div>
</template>
