<script setup lang="ts">
/**
 * The header of a contact or group conversation (spec 072 US1): picture and name, the protection
 * state (spec 095 US4), and muting, blocking (spec 099 FR-014) and deleting it.
 */
import type { PeerConversationEntry } from '~/composables/useConversations'
import type { usePeerConversation } from '~/composables/usePeerConversation'

defineProps<{
  conversation: PeerConversationEntry
  protection: ReturnType<typeof usePeerConversation>['protection']['value']
}>()

const emit = defineEmits<{
  mute: [threadId: string, muted: boolean]
  block: []
  delete: []
}>()

/** The explanation of the protection state is open. */
const showProtection = defineModel<boolean>('showProtection', {
  required: true,
})

const { t } = useI18n()
</script>

<template>
  <header
    class="flex items-center gap-3 border-b border-border px-4 py-3 md:px-8"
  >
    <ContactsAvatar
      :name="conversation.displayName"
      :photo="conversation.photo"
    />
    <div class="min-w-0 flex-1">
      <h2 class="truncate text-base font-semibold">
        {{ conversation.displayName }}
      </h2>
      <p
        v-if="conversation.muted"
        class="flex items-center gap-1 text-xs text-muted-foreground"
      >
        <Icon name="lucide:bell-off" class="h-3 w-3" />
        {{ t('chat.list.muted') }}
      </p>
    </div>
    <!-- Notes and conversations with a model have no protection state (spec 095 US4). -->
    <ChatProtectionState
      v-if="protection"
      v-model:open="showProtection"
      :protection="protection"
    />
    <!-- Notes never notify, so they have nothing to mute (FR-002b); a request is answered. -->
    <UiButtonIcon
      v-if="conversation.kind !== 'note' && conversation.state !== 'request'"
      :label="conversation.muted ? t('chat.peer.unmute') : t('chat.peer.mute')"
      data-testid="chat-peer-mute"
      @click="emit('mute', conversation.id, !conversation.muted)"
      ><Icon
        :name="conversation.muted ? 'lucide:bell' : 'lucide:bell-off'"
        class="size-4"
    /></UiButtonIcon>
    <UiButtonIcon
      v-if="
        conversation.peerContactId &&
        conversation.state !== 'request' &&
        !conversation.peerBlocked
      "
      :label="t('chat.peer.block')"
      data-testid="chat-peer-block"
      @click="emit('block')"
      ><Icon name="lucide:ban" class="size-4"
    /></UiButtonIcon>
    <UiButtonDelete
      :label="t('chat.peer.delete')"
      data-testid="chat-peer-delete"
      @click="emit('delete')"
    />
  </header>
  <ChatProtectionExplanation
    v-if="showProtection && protection"
    :protection="protection"
  />
</template>
