<script setup lang="ts">
/**
 * "Ticket öffnen" for one entry of "Meldungen" (spec 117 US4, FR-010–FR-012). The draft of
 * `message_history_ticket` is shown in full and exactly as it leaves (FR-010a): the title, the body
 * the link carries and, when the link is shortened, the full text for the clipboard. Nothing
 * leaves before the person chooses a way: "Öffentliches Ticket" opens the form (copying the full
 * text first when the link is shortened), "Kopieren" copies the full text, and a security finding
 * goes to the repository's private report instead, never into a public ticket.
 */
import { invoke } from '@tauri-apps/api/core'
import { openUrl } from '@tauri-apps/plugin-opener'
import { toast } from 'vue-sonner'
import type { MessageHistoryEntry } from '@bindings/MessageHistoryEntry'
import type { MessageHistoryTicket } from '@bindings/MessageHistoryTicket'

const props = defineProps<{
  entry: MessageHistoryEntry
  /** Puts a text on the clipboard; throws when it could not. */
  copy: (text: string) => Promise<void>
}>()

const { t } = useI18n()
const { errString } = useErrorString()

const ticket = ref<MessageHistoryTicket | null>(null)
const preparing = ref(false)
let request = 0

// Another entry drops the draft of the last.
watch(
  () => props.entry,
  () => {
    request++
    ticket.value = null
    preparing.value = false
  },
)

async function prepareAsync() {
  const current = ++request
  preparing.value = true
  try {
    const { source, key, at } = props.entry
    const draft = await invoke<MessageHistoryTicket>('message_history_ticket', {
      entry: { source, key, at },
    })
    if (current === request) ticket.value = draft
  } catch (error) {
    if (current === request) toast.error(errString(error))
  } finally {
    if (current === request) preparing.value = false
  }
}

async function openPublicAsync() {
  const draft = ticket.value
  if (!draft) return
  try {
    if (draft.shortened) {
      await props.copy(draft.body)
      toast.info(t('settings.messageHistory.ticket.pasteHint'))
    }
    await openUrl(draft.link)
  } catch (error) {
    toast.error(errString(error))
  }
}

async function copyAsync() {
  const draft = ticket.value
  if (!draft) return
  try {
    await props.copy(draft.body)
    toast.success(t('settings.messageHistory.ticket.copied'))
  } catch (error) {
    toast.error(errString(error))
  }
}

async function reportSecurityAsync() {
  const draft = ticket.value
  if (!draft) return
  try {
    await props.copy(draft.body)
    toast.info(t('settings.messageHistory.ticket.securityCopied'))
    await openUrl(draft.securityLink)
  } catch (error) {
    toast.error(errString(error))
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <div v-if="!ticket">
      <UiButton
        size="sm"
        variant="outline"
        type="button"
        :disabled="preparing"
        data-testid="message-history-ticket"
        @click="prepareAsync"
      >
        {{ t('settings.messageHistory.ticket.open') }}
      </UiButton>
    </div>

    <template v-else>
      <SettingsGroup
        :label="t('settings.messageHistory.ticket.preview')"
        data-testid="message-history-ticket-preview"
      >
        <li class="flex flex-col gap-1 px-4 py-3">
          <span class="text-xs text-muted-foreground">
            {{ t('settings.messageHistory.ticket.title') }}
          </span>
          <span
            class="text-sm break-words"
            data-testid="message-history-ticket-title"
            >{{ ticket.title }}</span
          >
        </li>
        <li class="flex flex-col gap-1 px-4 py-3">
          <span class="text-xs text-muted-foreground">
            {{ t('settings.messageHistory.ticket.linkBody') }}
          </span>
          <pre
            class="max-h-64 overflow-auto font-mono text-xs break-words whitespace-pre-wrap"
            data-testid="message-history-ticket-link-body"
            >{{ ticket.linkBody }}</pre>
        </li>
        <li v-if="ticket.shortened" class="flex flex-col gap-1 px-4 py-3">
          <span class="text-xs text-muted-foreground">
            {{ t('settings.messageHistory.ticket.shortened') }}
          </span>
          <pre
            class="max-h-64 overflow-auto font-mono text-xs break-words whitespace-pre-wrap"
            data-testid="message-history-ticket-body"
            >{{ ticket.body }}</pre>
        </li>
      </SettingsGroup>

      <p
        class="text-sm text-muted-foreground"
        data-testid="message-history-ticket-ways"
      >
        {{ t('settings.messageHistory.ticket.ways') }}
      </p>

      <div class="flex flex-wrap gap-2">
        <UiButton
          size="sm"
          type="button"
          data-testid="message-history-ticket-public"
          @click="openPublicAsync"
        >
          {{ t('settings.messageHistory.ticket.public') }}
        </UiButton>
        <UiButton
          size="sm"
          variant="outline"
          type="button"
          data-testid="message-history-ticket-copy"
          @click="copyAsync"
        >
          {{ t('settings.messageHistory.ticket.copy') }}
        </UiButton>
        <UiButton
          size="sm"
          variant="outline"
          type="button"
          data-testid="message-history-ticket-security"
          @click="reportSecurityAsync"
        >
          {{ t('settings.messageHistory.ticket.security') }}
        </UiButton>
      </div>
    </template>
  </div>
</template>
