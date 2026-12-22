import { computed, ref, watch, type Ref } from 'vue'
import type { Thread } from '~/composables/useChat'

/**
 * Spec 066 T127: a spoken session can show its transcript instead of its messages. A search hit in
 * "Verlauf" opens the session with the transcript at that entry; another session starts with its
 * messages. The button that toggles `transcriptOpen` is in the window's header (`lib/chat/header.ts`).
 * Taken out of `ChatApp.vue` (the split plan in its header comment).
 */
export function useVoiceTranscript(deps: {
  threads: Ref<Thread[]>
  activeThreadId: Ref<string | null>
  /** Closing the transcript returns to the newest message. */
  scrollToBottom: () => Promise<void>
  openConversation: (threadId: string) => unknown
}) {
  const { threads, activeThreadId } = deps
  const transcriptOpen = ref(false)
  // `request` counts the selections, so choosing the same hit again scrolls to it again.
  const transcriptFocus = ref<{ id: string; request: number } | null>(null)
  let focusRequests = 0
  let pendingTranscript: { threadId: string; id: string } | null = null
  const activeIsVoice = computed(
    () =>
      threads.value.find((thread) => thread.id === activeThreadId.value)
        ?.origin === 'voice',
  )
  watch(activeThreadId, (threadId) => {
    const pending = pendingTranscript
    pendingTranscript = null
    const hit = pending?.threadId === threadId ? pending : null
    transcriptOpen.value = hit !== null
    transcriptFocus.value = hit
      ? { id: hit.id, request: ++focusRequests }
      : null
  })
  watch(transcriptOpen, (isOpen) => {
    if (!isOpen) void deps.scrollToBottom()
  })
  function openTranscript(hit: { threadId: string; id: string }) {
    if (hit.threadId === activeThreadId.value) {
      transcriptOpen.value = true
      transcriptFocus.value = { id: hit.id, request: ++focusRequests }
      return
    }
    pendingTranscript = hit
    void deps.openConversation(hit.threadId)
  }

  return { transcriptOpen, transcriptFocus, activeIsVoice, openTranscript }
}
