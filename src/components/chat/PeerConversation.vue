<script setup lang="ts">
/**
 * A contact or group conversation (spec 072 US1, US2, FR-006): header with picture and name, the
 * messages and the agent's input field (`ComposerShell.vue`) with text and dictation, without any
 * model, effort, permission or agent control.
 * Sending and sending again run their catalog actions (`chat.peer.send`, `chat.peer.resend`);
 * the message appears at once as _waiting_ and moves on as the delivery goes. A request (US5) shows
 * its answers in place of the composer: nothing is sent to its sender before it is accepted.
 * The header names the conversation's protection state and explains it on demand (spec 095 US4).
 * "Sperren" blocks the contact (spec 099 FR-014); a conversation of a blocked vault offers
 * "Entsperren" in place of the composer (FR-015).
 * Files above the chat limit are shared with the contact (spec 125): `ShareLargeDialog.vue` asks, the
 * message shows a card, and copies started from a card show their progress here.
 */
import { toast } from 'vue-sonner'
import type { ChatPeerAttachment } from '@bindings/ChatPeerAttachment'
import type { SourceRef } from '@bindings/SourceRef'
import type { PeerConversationEntry } from '~/composables/useConversations'
import { appendTranscript, restoreAfterFailedSend } from '~/lib/chat/draft'
import { HINT_AFTER_MS, showsNotYetAccepted } from '~/lib/chat/gate'
import {
  COUNTER_FROM,
  MAX_TEXT_CHARS,
  usePeerConversation,
} from '~/composables/usePeerConversation'

const props = defineProps<{
  conversation: PeerConversationEntry | null
  /** Runs `chat.peer.send`; resolves with an error text when it failed. */
  send: (
    threadId: string,
    text: string,
    idempotencyKey: string,
    files: string[],
  ) => Promise<string | null>
  /** Runs `chat.peer.resend`; resolves with an error text when it failed. */
  resend: (messageId: string) => Promise<string | null>
}>()

const emit = defineEmits<{
  mute: [threadId: string, muted: boolean]
  /** The hint without a Blossom-Server leads to the chat settings (FR-038). */
  openChatSettings: []
  /** A file too large for the chat is offered as a file share (FR-034). */
  openFiles: []
  delete: [threadId: string]
  answer: [threadId: string, answer: 'accept' | 'decline']
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const { hasServer } = useChatFileServer()
const draft = ref('')
/** The file of a message shown over the conversation. */
const viewing = ref<ChatPeerAttachment | null>(null)
const fileActions = useChatFileActions()
const confirmDelete = ref(false)
const confirmBlock = ref(false)
const { blockContactAsync, unblockAsync } = useContactCards()
/** The explanation of the protection state is open (spec 095 US4). */
const showProtection = ref(false)
const sending = ref(false)
/** One key per message: a retry of the same draft sends it once (contracts/ipc.md). */
let idempotencyKey = crypto.randomUUID()

const threadId = computed(() => props.conversation?.id ?? null)
const peer = usePeerConversation(threadId, errString)
// A failed load or read mark of the conversation shows as a toast.
watch(peer.error, (message) => {
  if (message) toast.error(message)
})

// Characters are at most UTF-16 units: only near the bound is the exact count worth its cost.
const length = computed(() =>
  draft.value.length < COUNTER_FROM
    ? draft.value.length
    : [...draft.value].length,
)
const tooLong = computed(() => length.value > MAX_TEXT_CHARS)
const canSend = computed(
  () =>
    !sending.value &&
    !preparingFiles.value &&
    !tooLong.value &&
    (draft.value.trim().length > 0 || files.value.length > 0) &&
    props.conversation !== null,
)
/** The time the hint of spec 099 FR-005a is judged at; moves while the conversation is open. */
const now = ref(Date.now())
const clock = setInterval(() => {
  now.value = Date.now()
}, HINT_AFTER_MS / 2)
onBeforeUnmount(() => clearInterval(clock))
const notYetAccepted = computed(
  () =>
    props.conversation !== null &&
    showsNotYetAccepted(props.conversation, peer.messages.value, now.value),
)

const direct = computed(() => props.conversation?.kind === 'direct')
// Copies of files go to the Blossom-Server, so without one only a direct conversation offers files:
// there they are shared from this device (FR-038, spec 125 FR-001a).
const canAttach = computed(() => hasServer.value || direct.value)

const {
  files,
  large,
  preparing: preparingFiles,
  attach,
  detach,
  reset: resetFiles,
} = usePeerAttachments({
  threadId,
  sending,
  canAttach,
  hasServer,
  direct,
  openFiles: () => emit('openFiles'),
})

const { tabId } = useWmTab()
const shares = usePeerShares(
  computed(() => props.conversation),
  tabId,
)
const { ending: endingShare, viewing: viewingShare } = shares
const shareSource = computed<SourceRef>(
  () => viewingShare.value?.source ?? { kind: 'device' },
)
const shareSystem = useFilesOpenSystem(shareSource, shares.failure)

async function submit() {
  const id = threadId.value
  if (!id || !canSend.value) return
  const text = draft.value
  const sent = files.value
  sending.value = true
  // The field takes the next message while this one is on its way.
  draft.value = ''
  const error = await props.send(
    id,
    text,
    idempotencyKey,
    sent.map((file) => file.path),
  )
  sending.value = false
  if (error !== null) toast.error(error)
  if (threadId.value !== id) return
  if (error === null) {
    files.value = []
    idempotencyKey = crypto.randomUUID()
    return
  }
  // Text typed or dictated while the send ran is a new message: it gets its own key, so a retry
  // does not send it under the old one.
  if (draft.value) idempotencyKey = crypto.randomUUID()
  draft.value = restoreAfterFailedSend(draft.value, text)
}

/** Dictation (072 FR-006, 076 FR-016): the text goes into the field and, with auto-send on, is sent
 * like typed text. The field is keyed by conversation: switching ends a running dictation. */
function onTranscript(text: string, autoSend: boolean) {
  draft.value = appendTranscript(draft.value, text)
  if (autoSend) void submit()
}

async function resendMessage(messageId: string) {
  const error = await props.resend(messageId)
  if (error !== null) toast.error(error)
}

async function blockContact() {
  const contactId = props.conversation?.peerContactId
  confirmBlock.value = false
  if (!contactId) return
  try {
    await blockContactAsync(contactId)
  } catch (cause) {
    toast.error(errString(cause))
  }
}

async function unblock() {
  const vault = props.conversation?.peerVault
  if (!vault) return
  try {
    await unblockAsync(vault)
  } catch (cause) {
    toast.error(errString(cause))
  }
}

function deleteConversation() {
  const id = props.conversation?.id
  confirmDelete.value = false
  if (id) emit('delete', id)
}

watch(
  () => props.conversation?.id,
  () => {
    draft.value = ''
    resetFiles()
    shares.reset()
    viewing.value = null
    idempotencyKey = crypto.randomUUID()
    confirmDelete.value = false
    confirmBlock.value = false
    showProtection.value = false
  },
)
</script>

<template>
  <section
    class="relative flex min-h-0 min-w-0 flex-1 flex-col"
    data-testid="chat-peer-conversation"
  >
    <template v-if="conversation">
      <ChatPeerConversationHeader
        v-model:show-protection="showProtection"
        :conversation="conversation"
        :protection="peer.protection.value"
        @mute="(id, muted) => emit('mute', id, muted)"
        @block="confirmBlock = true"
        @delete="confirmDelete = true"
      />

      <ChatPeerMessageScroller @reach-top="peer.loadOlder">
        <ChatPeerMessageList
          v-if="peer.messages.value.length > 0"
          :messages="peer.messages.value"
          :peer-name="conversation.displayName"
          :peer-photo="conversation.photo"
          :asking-share="shares.asking.value"
          @resend="resendMessage"
          @download="peer.download"
          @view="viewing = $event"
          @save="fileActions.saveAsync"
          @open-system="fileActions.openSystem"
          @share-open="shares.open"
          @share-copy="shares.copy"
          @share-end="endingShare = $event"
        />
        <p v-else class="m-auto text-sm text-muted-foreground">
          {{
            conversation.kind === 'note'
              ? t('chat.notes.empty')
              : t('chat.peer.noMessages')
          }}
        </p>
      </ChatPeerMessageScroller>

      <FilesTransferBar :tab-id="tabId" own-only />
      <div
        v-if="conversation.state === 'request'"
        class="border-t border-border px-4 py-3 md:px-8"
      >
        <ChatRequestBanner
          :name="conversation.displayName"
          :last-at="conversation.requestLastAt"
          @accept="emit('answer', conversation.id, 'accept')"
          @decline="emit('answer', conversation.id, 'decline')"
        />
      </div>
      <div
        v-else-if="conversation.peerBlocked"
        class="flex flex-wrap items-center gap-3 border-t border-border px-4 py-3 md:px-8"
        data-testid="chat-peer-blocked"
      >
        <p class="flex-1 text-sm text-muted-foreground">
          {{ t('chat.peer.blocked', { name: conversation.displayName }) }}
        </p>
        <UiButton
          size="sm"
          variant="outline"
          data-testid="chat-peer-unblock"
          @click="unblock"
        >
          {{ t('chat.peer.unblock') }}
        </UiButton>
      </div>
      <ChatComposerShell
        v-else
        :key="conversation.id"
        v-model:input="draft"
        input-test-id="chat-peer-input"
        send-test-id="chat-peer-send"
        :placeholder="t('chat.peer.placeholder')"
        :send-disabled="!canSend"
        @send="submit"
        @transcript="onTranscript"
      >
        <template #attachments>
          <ChatPeerFileChips
            v-if="files.length > 0"
            :files="files"
            :sending="sending"
            @remove="detach"
          />
        </template>
        <template v-if="canAttach" #controls>
          <UiButtonIcon
            :label="t('chat.peer.attach')"
            :disabled="sending || preparingFiles"
            data-testid="chat-peer-attach"
            @click="attach"
            ><Icon name="lucide:paperclip" class="size-4"
          /></UiButtonIcon>
        </template>
        <template #above>
          <p
            v-if="!hasServer"
            class="mb-2 flex flex-wrap items-center gap-x-1 text-xs text-muted-foreground"
            data-testid="chat-peer-no-server-hint"
          >
            <Icon name="lucide:info" class="h-3 w-3 shrink-0" />
            {{
              t(
                direct
                  ? 'chat.peer.noFileServerShare'
                  : 'chat.peer.noFileServer',
              )
            }}
            <UiButton
              variant="link"
              class="h-auto whitespace-normal p-0 text-xs font-normal text-current underline underline-offset-2 hover:text-foreground"
              data-testid="chat-peer-open-chat-settings"
              @click="emit('openChatSettings')"
            >
              {{ t('chat.peer.openChatSettings') }}
            </UiButton>
          </p>
          <p
            v-if="conversation.blockedByPeer"
            class="mb-2 flex items-start gap-1 text-xs text-muted-foreground"
            data-testid="chat-peer-blocked-by-peer"
          >
            <Icon name="lucide:ban" class="mt-0.5 h-3 w-3 shrink-0" />
            {{
              t('chat.peer.blockedByPeer', { name: conversation.displayName })
            }}
          </p>
          <p
            v-else-if="notYetAccepted"
            class="mb-2 flex items-start gap-1 text-xs text-muted-foreground"
            data-testid="chat-peer-not-yet-accepted"
          >
            <Icon name="lucide:clock" class="mt-0.5 h-3 w-3 shrink-0" />
            {{
              t('chat.peer.notYetAccepted', { name: conversation.displayName })
            }}
          </p>
          <p
            v-if="conversation.peerWithoutRelays"
            class="mb-2 flex items-start gap-1 text-xs text-muted-foreground"
            data-testid="chat-peer-relay-hint"
          >
            <Icon name="lucide:info" class="mt-0.5 h-3 w-3 shrink-0" />
            {{ t('chat.peer.ownRelaysInstead') }}
          </p>
        </template>
        <template #below>
          <p
            v-if="length >= COUNTER_FROM"
            class="mt-1 text-right text-xs"
            :class="tooLong ? 'text-destructive' : 'text-muted-foreground'"
            data-testid="chat-peer-counter"
          >
            {{ t('chat.peer.counter', { count: length, max: MAX_TEXT_CHARS }) }}
          </p>
        </template>
      </ChatComposerShell>
    </template>
    <p v-else class="m-auto text-sm text-muted-foreground">
      {{ t('chat.peer.missing') }}
    </p>

    <template v-if="conversation">
      <ChatPeerConversationConfirm
        v-model:open="confirmDelete"
        :title="t('chat.peer.delete')"
        :text="t('chat.peer.deleteConfirm', { name: conversation.displayName })"
        :action="t('chat.peer.deleteButton')"
        test-id="chat-peer-delete-confirm"
        @confirm="deleteConversation"
      />
      <ChatPeerConversationConfirm
        v-model:open="confirmBlock"
        :title="t('chat.peer.blockTitle', { name: conversation.displayName })"
        :text="t('chat.peer.blockConfirm', { name: conversation.displayName })"
        :action="t('chat.peer.block')"
        test-id="chat-peer-block-confirm"
        @confirm="blockContact"
      />
      <ChatPeerConversationConfirm
        :open="endingShare !== null"
        :title="t('chat.share.end')"
        :text="
          t('chat.share.endConfirm', {
            name: conversation.displayName,
            file: endingShare?.name ?? t('chat.file.unnamed'),
          })
        "
        :action="t('chat.share.end')"
        test-id="chat-share-end-confirm"
        @update:open="endingShare = null"
        @confirm="shares.end"
      />
      <ChatShareLargeDialog
        v-if="large.length > 0"
        v-model:files="large"
        :has-server="hasServer"
        :conversation="conversation"
      />
      <ChatShareCopyDialog
        v-if="shares.copying.value"
        :name="shares.copying.value.name"
        @copy="shares.copyTo"
        @close="shares.copying.value = null"
      />
    </template>
    <ChatAttachmentViewer
      v-if="viewing"
      :file="viewing"
      @close="viewing = null"
      @save="fileActions.saveAsync"
      @open-system="fileActions.openSystem"
    />
    <FilesViewer
      v-if="viewingShare"
      :source="viewingShare.source"
      :entry="viewingShare"
      :siblings="[]"
      @close="viewingShare = null"
      @open-system="shareSystem.openAsync"
    />
    <FilesOpenSystemNotice
      v-model:open="shareSystem.noticing.value"
      @confirm="shareSystem.confirmAsync"
    />
    <FilesOpenSystemNotice
      v-model:open="fileActions.noticing.value"
      @confirm="fileActions.confirmOpenSystem"
    />
  </section>
</template>
