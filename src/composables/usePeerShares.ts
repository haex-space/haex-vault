import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { ChatPeerShare } from '@bindings/ChatPeerShare'
import type { ChatShareResolved } from '@bindings/ChatShareResolved'
import type { SourceRef } from '@bindings/SourceRef'
import type { PeerConversationEntry } from '~/composables/useConversations'
import { asFilesError } from '~/composables/useFiles'

/** Where the file of a card is, once the sender's device answered. */
export type FoundShare = {
  source: SourceRef
  path: string
  name: string
  size: number
}

/**
 * What the share cards of a contact conversation do (spec 125 US1, US2): opening the file, copying it
 * and ending the access. The sender's device is asked only when the user uses a card (FR-008); why it
 * gives nothing is a toast (FR-009). An answer that comes after the conversation was left is dropped.
 */
export function usePeerShares(
  conversation: Ref<PeerConversationEntry | null>,
  tabId: string,
) {
  const { t } = useI18n()
  const { errString } = useErrorString()
  const openApp = useAction('wm.app.open')
  const endShare = useActionOrThrow('chat.peer.endShare', tabId)
  const transfers = useFilesTransfersStore()

  /** The card whose device is being asked. */
  const asking = ref<string | null>(null)
  const viewing = ref<FoundShare | null>(null)
  /** The file that waits for a folder to be copied to. */
  const copying = ref<FoundShare | null>(null)
  const ending = ref<ChatPeerShare | null>(null)
  /** The latest question; the answer to an earlier one is dropped, also for the same card. */
  let asked = 0

  const failure = (error: unknown) => {
    const code = asFilesError(error)?.code
    toast.error(code ? t(`files.error.${code}`) : errString(error))
  }

  async function findAsync(share: ChatPeerShare): Promise<FoundShare | null> {
    const entry = conversation.value
    if (!entry || asking.value !== null) return null
    asking.value = share.id
    const question = ++asked
    const name = entry.displayName
    try {
      const found = await invoke<ChatShareResolved>('chat_share_resolve', {
        args: { attachmentId: share.id },
      })
      if (asked !== question) return null
      switch (found.state) {
        case 'ready':
          return {
            source: { kind: 'storage', storageId: found.storageId },
            path: found.path,
            name: share.name ?? t('chat.file.unnamed'),
            size: share.size,
          }
        case 'noContact':
          toast.error(t('chat.share.noContact', { name }), {
            action: {
              label: t('chat.share.openContacts'),
              onClick: () => void openApp({ appId: 'system.contacts' }),
            },
          })
          return null
        default:
          toast.error(t(`chat.share.${found.state}`, { name }))
          return null
      }
    } catch (error) {
      if (asked === question) failure(error)
      return null
    } finally {
      if (asked === question) asking.value = null
    }
  }

  async function open(share: ChatPeerShare) {
    const found = await findAsync(share)
    if (found) viewing.value = found
  }

  async function copy(share: ChatPeerShare) {
    const found = await findAsync(share)
    if (found) copying.value = found
  }

  async function copyTo(target: { source: SourceRef; path: string }) {
    const file = copying.value
    copying.value = null
    if (!file) return
    try {
      await transfers.startAsync(
        'copy',
        file.source,
        [file.path],
        target,
        tabId,
      )
    } catch (error) {
      failure(error)
    }
  }

  async function end() {
    const share = ending.value
    const vaultPubkey = conversation.value?.peerVault
    ending.value = null
    if (!share || !vaultPubkey) return
    try {
      await endShare({ shareId: share.shareId, vaultPubkey })
    } catch (error) {
      failure(error)
    }
  }

  /** Another conversation is open. */
  function reset() {
    asked += 1
    asking.value = null
    viewing.value = null
    copying.value = null
    ending.value = null
  }
  // The conversation also goes without another one in its place, for an agent's.
  onScopeDispose(reset)

  return {
    asking,
    viewing,
    copying,
    ending,
    failure,
    open,
    copy,
    copyTo,
    end,
    reset,
  }
}
