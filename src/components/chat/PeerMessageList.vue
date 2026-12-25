<script setup lang="ts">
/**
 * The messages of a contact conversation (spec 072 US2, FR-021, FR-024): ordered by `sortAt`, the
 * other side's with picture, own ones with their delivery state. A failed message names
 * its reason and can be sent again. _Read_ only appears while read receipts are on (Rust leaves
 * it out otherwise, FR-024). _Sent_ means a Nostr-Relay accepted it, _delivered_ that a device of
 * the recipient confirmed it; a message no relay accepted for a day is still tried, and its reason
 * says so (spec 095 US4 scenario 3, T033). A message with share cards shows them in place of its text,
 * which says the same for versions that do not know cards (spec 125).
 */
import type { ChatPeerAttachment } from '@bindings/ChatPeerAttachment'
import type { ChatPeerMessage } from '@bindings/ChatPeerMessage'
import type { ChatPeerShare } from '@bindings/ChatPeerShare'
import { textFile } from '~/lib/chat/longText'
import {
  dayLabel,
  dayStarts,
  messageDateTime,
  messageTime,
} from '~/lib/chat/messageTime'

const props = defineProps<{
  messages: ChatPeerMessage[]
  peerName: string
  peerPhoto: string | null
  /** The share card whose device is being asked. */
  askingShare: string | null
}>()

const emit = defineEmits<{
  resend: [messageId: string]
  /** Fetch the file of this attachment now (a long text's file, FR-012a). */
  download: [attachmentId: string]
  /** The viewer shows this file; "Speichern unter" and "Mit System-App öffnen" act on it. */
  view: [file: ChatPeerAttachment]
  save: [file: ChatPeerAttachment]
  openSystem: [attachmentId: string]
  shareOpen: [share: ChatPeerShare]
  shareCopy: [share: ChatPeerShare]
  shareEnd: [share: ChatPeerShare]
}>()

const { t, d, locale } = useI18n()
const now = useSharedNow()

const sorted = computed(() =>
  [...props.messages].sort((a, b) =>
    a.sortAt === b.sortAt ? a.id.localeCompare(b.id) : a.sortAt - b.sortAt,
  ),
)

/** A day heading appears once at the beginning of each day in the visible timeline. */
const newDays = computed(() =>
  dayStarts(
    sorted.value.map((message) => ({
      id: message.id,
      createdAt: message.sortAt,
    })),
  ),
)

function reason(code: string | null) {
  const key = `chat.delivery.reason.${code ?? 'unknown'}`
  return t(key)
}
</script>

<template>
  <ol class="flex flex-col gap-3" data-testid="chat-peer-messages">
    <li
      v-for="message in sorted"
      :key="message.id"
      class="flex flex-col gap-1"
      :data-testid="message.own ? 'chat-peer-message-own' : 'chat-peer-message'"
      :data-delivery="message.delivery ?? undefined"
    >
      <div
        v-if="newDays.has(message.id)"
        class="mx-auto mb-1 flex w-full items-center gap-2 text-xs text-muted-foreground"
      >
        <span class="h-px flex-1 bg-border" />
        <span>
          {{
            dayLabel(message.sortAt, now, {
              today: t('chat.day.today'),
              yesterday: t('chat.day.yesterday'),
              date: (date) => d(date, { dateStyle: 'medium' }),
            })
          }}
        </span>
        <span class="h-px flex-1 bg-border" />
      </div>
      <div
        class="flex items-end gap-2"
        :class="message.own ? 'justify-end' : 'justify-start'"
      >
        <ContactsAvatar
          v-if="!message.own"
          :name="peerName"
          :photo="peerPhoto"
          size="sm"
          class="shrink-0"
        />
        <div
          class="flex max-w-[75%] flex-col gap-1 rounded-2xl px-3 py-2"
          :class="
            message.own
              ? 'rounded-br-sm bg-primary text-primary-foreground'
              : 'rounded-bl-sm bg-muted'
          "
        >
          <ChatPeerMessageText
            v-if="
              message.shares.length === 0 &&
              (message.text || textFile(message.attachments))
            "
            :text="message.text ?? ''"
            :file="textFile(message.attachments)"
            @download="emit('download', $event)"
          />
          <ChatShareCard
            v-for="share in message.shares"
            :key="share.id"
            :share="share"
            :own="message.own"
            :peer-name="peerName"
            :busy="askingShare !== null"
            @open="emit('shareOpen', share)"
            @copy="emit('shareCopy', share)"
            @end="emit('shareEnd', share)"
          />
          <ChatAttachmentBubble
            v-for="file in message.attachments.filter((a) => !a.inline)"
            :key="file.id"
            :file="file"
            :own="message.own"
            @download="emit('download', $event)"
            @view="emit('view', $event)"
            @save="emit('save', $event)"
            @open-system="emit('openSystem', $event)"
          />
          <span
            class="flex items-center justify-end gap-1 text-[0.7rem] opacity-70"
          >
            <span :title="messageDateTime(message.sentAt, locale)">
              {{ messageTime(message.sentAt, locale) }}
            </span>
            <ChatDeliveryMark
              v-if="message.own && message.delivery"
              :state="message.delivery"
              class="h-3.5 w-3.5"
              data-testid="chat-peer-delivery"
            />
          </span>
          <div
            v-if="message.own && message.delivery === 'failed'"
            class="flex flex-wrap items-center justify-end gap-2 text-xs"
          >
            <span>{{ reason(message.failedReason) }}</span>
            <UiButton
              v-if="message.failedReason !== 'blocked'"
              type="button"
              size="sm"
              variant="secondary"
              data-testid="chat-peer-resend"
              @click="emit('resend', message.id)"
            >
              {{ t('chat.delivery.resend') }}
            </UiButton>
          </div>
        </div>
      </div>
    </li>
  </ol>
</template>
