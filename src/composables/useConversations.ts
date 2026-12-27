import { invoke } from '@tauri-apps/api/core'
import { computed, ref } from 'vue'
import { toast } from 'vue-sonner'
import type { ChatConversation } from '@bindings/ChatConversation'
import type { ChatConversationKind } from '@bindings/ChatConversationKind'
import type { ContactHeader } from '@bindings/ContactHeader'
import type { ChatPeerMessage } from '@bindings/ChatPeerMessage'
import type { ChatPeerProtection } from '@bindings/ChatPeerProtection'
import type { OpenSystemOutcome } from '@bindings/OpenSystemOutcome'
import type { ChatAttachmentOpened } from '@bindings/ChatAttachmentOpened'
import type { ChatAttachmentSize } from '@bindings/ChatAttachmentSize'
import type { TextContent } from '@bindings/TextContent'

/** A contact or group conversation with the name and photo the list shows (spec 072 US1). */
export interface PeerConversationEntry extends ChatConversation {
  /** Contact name, else the name on the stored card, else the group title. */
  displayName: string
  /** Photo hash of the contact, if any. */
  photo: string | null
}

/** Thin `invoke` wrappers of the conversation commands (spec 072, contracts/ipc.md). */
export function useConversationCommands() {
  return {
    listAsync: (filter?: {
      kind?: ChatConversationKind
      requests?: boolean
      blocked?: boolean
    }) =>
      invoke<ChatConversation[]>('chat_conversations_list', {
        args: filter ?? null,
      }),
    openDirectAsync: (contactId: string) =>
      invoke<{ threadId: string }>('chat_conversation_open_direct', {
        args: { contactId },
      }),
    openNoteAsync: () =>
      invoke<{ threadId: string }>('chat_conversation_open_note'),
    muteAsync: (threadId: string, muted: boolean) =>
      invoke<null>('chat_conversation_mute', { args: { threadId, muted } }),
    deleteAsync: (threadId: string) =>
      invoke<null>('chat_conversation_delete', { args: { threadId } }),
    // Spec 099: requests of strangers; accepting reads the card in, declining blocks.
    requestCardAsync: (threadId: string) =>
      invoke<{ cardText: string }>('chat_request_card', { args: { threadId } }),
    requestAnswerAsync: (threadId: string, answer: 'decline') =>
      invoke<null>('chat_request_answer', { args: { threadId, answer } }),
    // Spec 072 US2: messages of contact conversations.
    sendAsync: (
      threadId: string,
      text: string,
      idempotencyKey: string,
      files: string[] = [],
    ) =>
      invoke<{ messageId: string }>('chat_peer_send', {
        args: { threadId, text, idempotencyKey, files },
      }),
    shareFilesAsync: (
      threadId: string,
      paths: string[],
      idempotencyKey: string,
    ) =>
      invoke<{ messageId: string }>('chat_peer_share_files', {
        args: { threadId, paths, idempotencyKey },
      }),
    endShareAsync: (shareId: string, vaultPubkey: string) =>
      invoke<null>('file_share_end', { shareId, vaultPubkey }),
    resendAsync: (messageId: string) =>
      invoke<null>('chat_peer_resend', { args: { messageId } }),
    // Spec 072 FR-012a: the full text of a long message, from this device's copy of its file.
    textAsync: (attachmentId: string) =>
      invoke<string>('chat_attachment_text', { args: { attachmentId } }),
    // Spec 072 US3 scenario 4: a decrypted copy handed to the system's app; `needsNotice` until the
    // user confirmed the notice about the copy, or chose "Nicht mehr fragen" on this device.
    openSystemAsync: (
      attachmentId: string,
      confirmed: boolean,
      dontAskAgain: boolean,
    ) =>
      invoke<OpenSystemOutcome>('chat_attachment_open_system', {
        args: { attachmentId, confirmed, dontAskAgain },
      }),
    // Spec 072 US3 scenario 4: a file of a message in the viewer (text is read, the rest streams
    // from the media server; the window releases the URL with `files_release`), and saved to the
    // file chosen in the save dialog.
    openAsync: (attachmentId: string, tabId: string) =>
      invoke<ChatAttachmentOpened>('chat_attachment_open', {
        args: { attachmentId, tabId },
      }),
    readTextAsync: (attachmentId: string) =>
      invoke<TextContent>('chat_attachment_read_text', {
        args: { attachmentId },
      }),
    saveAsync: (attachmentId: string, file: string) =>
      invoke<null>('chat_attachment_save', { args: { attachmentId, file } }),
    /** A picked file's size next to the limit of a message (FR-034). */
    sizeAsync: (file: string) =>
      invoke<ChatAttachmentSize>('chat_attachment_size', { file }),
    downloadAsync: (attachmentId: string) =>
      invoke<null>('chat_attachment_download', { args: { attachmentId } }),
    messagesAsync: (
      threadId: string,
      before?: Pick<ChatPeerMessage, 'id' | 'sortAt'>,
    ) =>
      invoke<ChatPeerMessage[]>('chat_peer_messages_list', {
        args: {
          threadId,
          before: before?.sortAt ?? null,
          beforeId: before?.id ?? null,
          limit: null,
        },
      }),
    /** `null` for the notes and conversations with a model (spec 095 US4). */
    protectionAsync: (threadId: string) =>
      invoke<ChatPeerProtection | null>('chat_conversation_protection', {
        args: { threadId },
      }),
    readAsync: (threadId: string) =>
      invoke<null>('chat_conversation_read', { args: { threadId } }),
    viewingAsync: (viewId: string, threadId: string | null) =>
      invoke<null>('chat_conversation_viewing', { args: { viewId, threadId } }),
  }
}

/**
 * The contact and group conversations of the chat's list (spec 072 FR-001), requests included
 * (`state: 'request'`, FR-040; the list shows them apart): agent conversations stay with
 * `useThreadSidebar`. Names and photos come from the address book; a vault without a
 * contact shows the name on its card. Refreshes whenever chat or contact rows change, here or on
 * another own device.
 */
export function useConversations(errString: (error: unknown) => string) {
  const commands = useConversationCommands()
  const { listAsync: contactsAsync } = useContacts()
  const { t } = useI18n()

  const rows = ref<ChatConversation[]>([])
  /** Conversations of blocked vaults: in no list, but opened from the settings (spec 099 FR-015). */
  const blockedRows = ref<ChatConversation[]>([])
  const contacts = ref<ContactHeader[]>([])
  const error = ref<string | null>(null)

  const self = computed(() => contacts.value.find((c) => c.isSelf) ?? null)

  function entries(list: ChatConversation[]): PeerConversationEntry[] {
    const byId = new Map(contacts.value.map((c) => [c.id, c]))
    return list
      .filter((row) => row.kind !== 'agent')
      .map((row) => {
        // The notes read "Notiz an mich selber" with the own contact's picture (FR-002b).
        if (row.kind === 'note')
          return {
            ...row,
            displayName: t('chat.notes.title'),
            photo: self.value?.photo ?? null,
          }
        const contact = row.peerContactId ? byId.get(row.peerContactId) : null
        return {
          ...row,
          displayName:
            contact?.name ||
            row.peerCardName ||
            row.title ||
            t('chat.peer.unknownName'),
          photo: contact?.photo ?? null,
        }
      })
  }

  const conversations = computed(() => entries(rows.value))
  const blockedConversations = computed(() => entries(blockedRows.value))

  /** The notes entry: the notes, or an entry without id before the first note (FR-002b). */
  const notes = computed<PeerConversationEntry>(
    () =>
      conversations.value.find((c) => c.kind === 'note') ?? {
        id: '',
        kind: 'note',
        state: 'active',
        title: '',
        peerVault: null,
        peerContactId: null,
        peerCardName: null,
        peerWithoutRelays: false,
        muted: false,
        unread: 0,
        lastText: null,
        lastDelivery: null,
        lastAt: 0,
        peerAnswered: false,
        blockedByPeer: false,
        requestLastAt: null,
        peerBlocked: false,
        displayName: t('chat.notes.title'),
        photo: self.value?.photo ?? null,
      },
  )

  /** The open contact or group conversation (`/contact/<id>`), set by the chat's navigation. */
  const activePeerId = ref<string | null>(null)
  const active = computed(
    () =>
      conversations.value.find((c) => c.id === activePeerId.value) ??
      blockedConversations.value.find((c) => c.id === activePeerId.value) ??
      null,
  )

  async function refresh() {
    try {
      const [list, requests, blocked, people] = await Promise.all([
        commands.listAsync(),
        commands.listAsync({ requests: true }),
        commands.listAsync({ blocked: true }),
        contactsAsync(),
      ])
      rows.value = [...list, ...requests]
      blockedRows.value = blocked
      contacts.value = people
      error.value = null
    } catch (e: unknown) {
      error.value = errString(e)
      // Every change of a chat or contact row refreshes: one toast, not one per failed refresh.
      toast.error(error.value, { id: 'chat-conversations-refresh' })
    }
  }

  onVaultTablesChanged(
    [
      'chat_threads',
      'chat_peer_messages',
      'chat_members',
      'chat_deliveries',
      'haex_contacts*',
    ],
    refresh,
  )

  return {
    conversations,
    notes,
    contacts,
    activePeerId,
    active,
    error,
    refresh,
    ...commands,
  }
}
