<script setup lang="ts">
/**
 * The messages waiting for the agent in the open conversation (spec 072 US9, FR-093), as chips above
 * the input field, in the order they were typed. Each chip shows the start of its text and how many
 * files it carries, has an X, and a "Jetzt senden" button where a message can be handed to the
 * running turn; a chip handed over and not yet stored says "Wird eingefügt". Presentational: the
 * queue is `useMessageQueue`'s. No success messages here: a chip simply goes when its message does.
 */
import type { QueueEntry } from '~/lib/chat/messageQueue'

defineProps<{
  entries: QueueEntry[]
  /** Injection is offered for this conversation's running turn (FR-102, FR-106). */
  injectionOffered: boolean
}>()

const emit = defineEmits<{
  sendNow: [key: string]
  withdraw: [key: string]
}>()

const { t } = useI18n()

/** The start of a message, on one line. */
function preview(text: string): string {
  const line = text.replace(/\s+/g, ' ').trim()
  return line.length > 80 ? `${line.slice(0, 80)}…` : line
}
</script>

<template>
  <ul
    v-if="entries.length"
    class="mb-2 flex min-w-0 flex-col gap-1.5"
    :aria-label="t('chat.queue.label')"
    data-testid="chat-queue"
  >
    <li
      v-for="entry in entries"
      :key="entry.key"
      class="flex min-w-0 items-center gap-2 rounded-xl border border-border/70 bg-muted/20 py-1 pl-3 pr-1 text-xs"
      :class="{ 'opacity-70': entry.promoting }"
      :data-testid="
        entry.promoting ? 'chat-queue-inserting' : 'chat-queue-entry'
      "
    >
      <span class="min-w-0 flex-1 truncate" :title="entry.text">{{
        preview(entry.text)
      }}</span>
      <span
        v-if="entry.attachments.length"
        class="shrink-0 text-muted-foreground"
        >{{ t('chat.queue.attachments', entry.attachments.length) }}</span
      >
      <span v-if="entry.promoting" class="shrink-0 text-muted-foreground">{{
        t('chat.queue.inserting')
      }}</span>
      <UiButton
        v-else-if="injectionOffered"
        type="button"
        size="sm"
        variant="ghost"
        data-testid="chat-queue-send-now"
        @click="emit('sendNow', entry.key)"
      >
        {{ t('chat.queue.sendNow') }}
      </UiButton>
      <UiButtonClose
        class="size-6 shrink-0 rounded-full"
        icon-class="size-3"
        size="icon-sm"
        :label="t('chat.queue.withdraw')"
        data-testid="chat-queue-withdraw"
        @click="emit('withdraw', entry.key)"
      />
    </li>
  </ul>
</template>
