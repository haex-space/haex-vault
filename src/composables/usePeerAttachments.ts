import { toast } from 'vue-sonner'
import type { PeerFile } from '~/components/chat/PeerFileChips.vue'

/**
 * The files the user puts beside a message in a contact conversation (spec 072 US3): picking them,
 * what the chat does not take (FR-034) and removing them again. The conversation can change while
 * the system's dialog is open; what was picked for the one before is dropped then.
 */
export function usePeerAttachments(options: {
  threadId: Ref<string | null>
  sending: Ref<boolean>
  canAttach: Ref<boolean>
  /** A file too large for the chat is offered as a file share. */
  openFiles: () => void
}) {
  const { threadId, sending, canAttach } = options
  const { t } = useI18n()
  const { errString } = useErrorString()
  const { pickManyAsync, nameOfAsync } = usePickedFile()
  const { sizeAsync } = useConversationCommands()

  const files = ref<PeerFile[]>([])
  const preparing = ref(false)
  /** Invalidates a pending picker when the user leaves and later returns to the same conversation. */
  let generation = 0

  async function attach() {
    const conversationId = threadId.value
    const started = generation
    if (sending.value || preparing.value || !conversationId || !canAttach.value)
      return
    const left = () =>
      generation !== started ||
      threadId.value !== conversationId ||
      !canAttach.value
    preparing.value = true
    try {
      const picked = await pickManyAsync()
      if (left()) return
      const known = new Set(files.value.map((file) => file.path))
      for (const path of picked) {
        if (known.has(path)) continue
        const name = await nameOfAsync(path)
        if (left()) return
        const { size, limit } = await sizeAsync(path)
        if (left()) return
        const taken = files.value.reduce((sum, file) => sum + file.size, 0)
        if (taken + size > limit) {
          refuseLarge(name, size > limit)
          continue
        }
        files.value.push({ path, name, size })
      }
    } catch (error: unknown) {
      toast.error(errString(error))
    } finally {
      preparing.value = false
    }
  }

  /** FR-034: a file the chat does not take is refused here, with the way to share it live. */
  function refuseLarge(name: string, alone: boolean) {
    toast.error(
      t(alone ? 'chat.file.tooLarge' : 'chat.file.tooLargeTogether', { name }),
      {
        action: {
          label: t('chat.file.shareInstead'),
          onClick: options.openFiles,
        },
      },
    )
  }

  function detach(path: string) {
    files.value = files.value.filter((file) => file.path !== path)
  }

  /** Another conversation is open: nothing picked for the last one stays. */
  function reset() {
    generation += 1
    files.value = []
  }

  return { files, preparing, attach, detach, reset }
}
