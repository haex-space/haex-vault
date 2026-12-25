<script setup lang="ts">
/**
 * A file the sender shares instead of sending a copy (spec 125 FR-005, FR-006, FR-010). The recipient
 * opens or copies it from the sender's device, so the hint that it must be online always shows; the
 * sender sees whether the access still exists and can end it. The card asks no device by itself
 * (FR-008).
 */
import type { ChatPeerShare } from '@bindings/ChatPeerShare'
import { mimeIcon } from '~/lib/files/mimeIcon'
import { formatFileSize } from '~/lib/passwords/format'

const props = defineProps<{
  share: ChatPeerShare
  /** Written by this vault. */
  own: boolean
  /** The name of the other side. */
  peerName: string
  /** The sender's device is being asked for this file. */
  busy: boolean
}>()

const emit = defineEmits<{ open: []; copy: []; end: [] }>()

const { t } = useI18n()
const name = computed(() => props.share.name ?? t('chat.file.unnamed'))
const state = computed(() => {
  if (props.share.active) return t('chat.share.active')
  return t(props.share.ending ? 'chat.share.ending' : 'chat.share.ended')
})
</script>

<template>
  <div
    class="flex min-w-0 flex-col gap-2 rounded-lg bg-background/10 px-2 py-1.5"
    data-testid="chat-share-card"
    :data-active="share.active ?? undefined"
  >
    <div class="flex min-w-0 items-center gap-2">
      <Icon
        :name="mimeIcon(share.mime)"
        class="h-6 w-6 shrink-0"
        aria-hidden="true"
      />
      <div class="min-w-0 flex-1">
        <p
          class="truncate text-sm"
          :title="name"
          data-testid="chat-share-card-name"
        >
          {{ name }}
        </p>
        <p class="text-xs opacity-80">
          {{ formatFileSize(share.size) }}
          <span v-if="own" data-testid="chat-share-card-state">
            ·
            {{ state }}
          </span>
        </p>
      </div>
    </div>
    <p
      v-if="!own"
      class="text-xs opacity-80"
      data-testid="chat-share-card-hint"
    >
      {{ t('chat.share.onlineHint', { name: peerName }) }}
    </p>
    <div v-if="!own || share.active" class="flex flex-wrap justify-end gap-2">
      <template v-if="!own">
        <UiButton
          type="button"
          size="sm"
          variant="secondary"
          :disabled="busy"
          data-testid="chat-share-card-open"
          @click="emit('open')"
        >
          {{ t('chat.share.open') }}
        </UiButton>
        <UiButton
          type="button"
          size="sm"
          variant="secondary"
          :disabled="busy"
          data-testid="chat-share-card-copy"
          @click="emit('copy')"
        >
          {{ t('chat.share.copy') }}
        </UiButton>
      </template>
      <UiButton
        v-else
        type="button"
        size="sm"
        variant="secondary"
        data-testid="chat-share-card-end"
        @click="emit('end')"
      >
        {{ t('chat.share.end') }}
      </UiButton>
    </div>
  </div>
</template>
