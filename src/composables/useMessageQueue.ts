import { computed, onBeforeUnmount, ref, watch, type Ref } from 'vue'
import { toast } from 'vue-sonner'
import type {
  LoadedModelInfo,
  Message,
  MessageInjectedEvent,
  TurnCompleteEvent,
  useChat,
} from '~/composables/useChat'
import type { ComposerAttachment } from '~/components/chat/ComposerAttachments.vue'
import {
  adopt,
  clearWithdrawing,
  consumed,
  emptyQueue,
  enqueue,
  entriesOf,
  markPromoting,
  markWithdrawing,
  MAX_QUEUED_PER_CONVERSATION,
  NEW_CONVERSATION,
  onCtrlEnter,
  release,
  resetMarks,
  turnEnded,
  unmark,
  withdraw,
  withdrawalAnswered,
  type Draft,
  type NewEntry,
  type QueueEntry,
  type QueueState,
} from '~/lib/chat/messageQueue'
import { messageRow } from '~/lib/chat/messageRow'

/**
 * The messages a person types while the agent answers (spec 072 US9). Enter appends one to the queue
 * of the open conversation; Ctrl+Enter, or the "Jetzt senden" button of a chip, hands it to the
 * running turn, which stores it before its next model call. The queue is per conversation, lives in
 * this window only and is gone with it (FR-103); the rules are the pure ones of `lib/chat/messageQueue`.
 *
 * Three things reach the queue from outside: `onTurnEnded` (the conversation's turn is over: its first
 * entry goes out, or on an error the texts return to the field), `onInjected` (the turn stored an
 * entry: its chip goes) and the open conversation changing (texts held after an error return to the
 * field). Sending an entry is `useComposer`'s, handed over with `setSender`.
 */
export function useMessageQueue(deps: {
  chat: ReturnType<typeof useChat>
  t: (key: string, params?: Record<string, unknown>) => string
  errString: (e: unknown) => string
  input: Ref<string>
  attachments: Ref<ComposerAttachment[]>
  activeThreadId: Ref<string | null>
  activeModel: Ref<LoadedModelInfo | null>
  isDelegateModel: Ref<boolean>
  modelLoadPending: Ref<boolean>
  effortLevel: Ref<string | null>
  /** A turn runs in the open conversation, or its first step is being set up. */
  busy: Ref<boolean>
  streamingMessageId: Ref<string | null>
  messagesByThread: Ref<Record<string, Message[]>>
  resetTextarea: () => Promise<void>
}) {
  const state = ref<QueueState<ComposerAttachment>>(emptyQueue())
  let sender: (
    entry: QueueEntry<ComposerAttachment>,
  ) => Promise<void> = async () => {}

  /** Sends an entry as an ordinary turn of its conversation (`useComposer`). */
  function setSender(
    send: (entry: QueueEntry<ComposerAttachment>) => Promise<void>,
  ) {
    sender = send
  }

  /** The calls that hand an entry to the running turn and have not answered yet, by entry key. */
  const handingOver = new Map<string, Promise<void>>()
  /** Conversations being deleted: their turn's end sends and returns nothing (see `suspend`). */
  const suspended = new Set<string>()
  /** The end of a suspended conversation's turn, replayed by `resume`. */
  const endedWhileSuspended = new Map<string, TurnCompleteEvent>()

  const openKey = () => deps.activeThreadId.value ?? NEW_CONVERSATION

  /** The chips of the open conversation, in the order typed. */
  const chips = computed(() => entriesOf(state.value, openKey()))

  /** Whether Enter can queue now: a turn runs and the model is loaded. */
  const canQueue = computed(
    () =>
      deps.busy.value &&
      !!deps.activeModel.value &&
      !deps.modelLoadPending.value,
  )

  /** Whether a message can be handed to the running turn of the open conversation (FR-102, FR-106):
   * a turn runs, the conversation has an id, and the model has a step to inject into. */
  const injectionOffered = computed(
    () =>
      deps.busy.value &&
      deps.activeThreadId.value !== null &&
      deps.activeModel.value?.injectable !== false &&
      !deps.isDelegateModel.value,
  )

  function currentDraft(): Draft<ComposerAttachment> {
    return { text: deps.input.value, attachments: deps.attachments.value }
  }

  function putInField(draft: Draft<ComposerAttachment>) {
    deps.input.value = draft.text
    deps.attachments.value = draft.attachments
    void deps.resetTextarea()
  }

  /** Makes an entry of what the field holds and empties the field. `null` when there is nothing to
   * queue or the conversation's queue is full (a toast says so, the field keeps its content). */
  function enqueueInput(): QueueEntry<ComposerAttachment> | null {
    const text = deps.input.value.trim()
    if (!text) return null
    const key = crypto.randomUUID()
    const threadId = openKey()
    const result = enqueue(state.value, {
      key,
      threadId,
      text,
      attachments: [...deps.attachments.value],
      effort: deps.effortLevel.value,
    })
    if (!result.accepted) {
      toast.error(
        deps.t('chat.queue.full', { max: MAX_QUEUED_PER_CONVERSATION }),
      )
      return null
    }
    state.value = result.state
    deps.input.value = ''
    deps.attachments.value = []
    void deps.resetTextarea()
    return entriesOf(state.value, threadId).find((e) => e.key === key) ?? null
  }

  /** Hands a queued entry to the running turn (Ctrl+Enter, "Jetzt senden"). The chip is marked
   * "Wird eingefügt" until the turn stores it; where the host answers _no running turn_, or the call
   * fails, it stays an ordinary entry and goes out as the next turn (FR-095). */
  async function promote(key: string) {
    const entry = state.value.entries.find((e) => e.key === key)
    if (
      !entry ||
      entry.promoting ||
      entry.withdrawing ||
      entry.threadId === NEW_CONVERSATION
    )
      return
    if (!injectionOffered.value) return
    state.value = markPromoting(state.value, key)
    const handedOver = deps.chat.injectMessageAsync({
      threadId: entry.threadId,
      text: entry.text,
      attachments: entry.attachments.map((a) => ({ path: a.path })),
      idempotencyKey: key,
    })
    // A withdrawal asks the host only after this call has reached it, or it would find nothing to take
    // back and the message would still go in.
    handingOver.set(
      key,
      handedOver.then(
        () => {},
        () => {},
      ),
    )
    try {
      const result = await handedOver
      if (result.outcome === 'noRunningTurn')
        state.value = unmark(state.value, key)
    } catch (e: unknown) {
      state.value = unmark(state.value, key)
      toast.error(deps.errString(e))
    } finally {
      handingOver.delete(key)
    }
  }

  /**
   * Ctrl+Enter on what the field holds: injected where that is offered; otherwise it acts as Enter
   * (`plainSend` sends, or queues while a turn runs) (FR-091).
   */
  async function ctrlEnter(plainSend: () => unknown) {
    const route = onCtrlEnter({
      turnRunning: deps.busy.value,
      injectable: injectionOffered.value,
    })
    if (route !== 'inject') {
      await plainSend()
      return
    }
    const entry = enqueueInput()
    if (entry) await promote(entry.key)
  }

  /** The X of a chip. An entry already handed to the turn is taken back first; it stays visible but is
   * never sent while the host answers. If the turn took it meanwhile it stays, and goes with
   * `chat-message-injected` (FR-095). */
  async function withdrawEntry(key: string) {
    const entry = state.value.entries.find((e) => e.key === key)
    if (!entry || entry.withdrawing) return
    if (!entry.promoting) {
      state.value = withdraw(state.value, key)
      return
    }
    state.value = markWithdrawing(state.value, key)
    try {
      await handingOver.get(key)
      const taken = await deps.chat.withdrawInjectionAsync(key)
      state.value = withdrawalAnswered(state.value, key, taken)
    } catch (e: unknown) {
      state.value = clearWithdrawing(state.value, key)
      toast.error(deps.errString(e))
    }
  }

  /** Names the attachments a message went without (spec 011 FR-018). */
  function reportLeftOut(names: string[] = []) {
    if (names.length === 0) return
    toast.error(
      deps.t('chat.queue.attachmentLeftOut', { names: names.join(', ') }),
    )
  }

  /** The turn stored an entry: its chip goes and the message shows in the transcript, before the
   * answer still being written (FR-096). */
  function onInjected(e: MessageInjectedEvent) {
    const entry = state.value.entries.find((x) => x.key === e.idempotencyKey)
    // The event reaches every window: one that does not hold the entry has nothing to remove, show or
    // report (its transcript reloads when the turn ends).
    if (!entry) return
    state.value = consumed(state.value, e.idempotencyKey)
    reportLeftOut(e.excludedAttachments)
    const list = deps.messagesByThread.value[e.threadId] ?? []
    if (list.some((m) => m.id === e.userMessageId)) return
    const placeholder = list.findIndex(
      (m) => m.id === deps.streamingMessageId.value,
    )
    const row = messageRow({
      id: e.userMessageId,
      threadId: e.threadId,
      parentId: null,
      role: 'user',
      content: entry.text,
      modelId: null,
      finishReason: 'complete',
    })
    const next = [...list]
    next.splice(placeholder === -1 ? next.length : placeholder, 0, row)
    deps.messagesByThread.value[e.threadId] = next
  }

  /** A conversation's turn ended, whichever way: the first entry goes out as a new turn (a stop
   * included), or on an error the texts return to the field (FR-094, FR-103, FR-107). */
  function onTurnEnded(e: TurnCompleteEvent) {
    if (suspended.has(e.threadId)) {
      // The conversation is being deleted: nothing may start in it. `resume` replays this end.
      endedWhileSuspended.set(e.threadId, e)
      state.value = resetMarks(state.value, e.threadId)
      return
    }
    const result = turnEnded(state.value, e.threadId, e.finishReason, {
      isOpen: deps.activeThreadId.value === e.threadId,
      draft: currentDraft(),
    })
    state.value = result.state
    if (result.kind === 'return') putInField(result.draft)
    else if (result.kind === 'send') void sender(result.entry)
  }

  /** Holds back what the end of this conversation's turn would do, while the conversation is deleted:
   * deleting stops its turn, and the stop must not send the next queued message into it. */
  function suspend(threadId: string) {
    suspended.add(threadId)
  }

  /** The deletion failed: the conversation goes on, and a turn end that came meanwhile acts now. */
  function resume(threadId: string) {
    if (!suspended.delete(threadId)) return
    const ended = endedWhileSuspended.get(threadId)
    endedWhileSuspended.delete(threadId)
    if (ended) onTurnEnded(ended)
  }

  /** The conversation was deleted: its queued messages and texts held for it go with it. */
  function discard(threadId: string) {
    suspended.delete(threadId)
    endedWhileSuspended.delete(threadId)
    state.value = {
      ...state.value,
      entries: state.value.entries.filter((e) => e.threadId !== threadId),
      held: Object.fromEntries(
        Object.entries(state.value.held).filter(([id]) => id !== threadId),
      ),
    }
  }

  /** A message did not reach the host: its conversation is not open and has no retry button, or it
   * was cancelled before the turn started. Text and attachments, and whatever waits behind it, are
   * held with the conversation by the rule of FR-107 and come back into the field, instead of being
   * lost. */
  function giveBack(entry: NewEntry<ComposerAttachment> & { seq?: number }) {
    // `seq` 0: a message that was never queued is older than everything queued behind it.
    const returned = {
      seq: 0,
      promoting: false,
      withdrawing: false,
      ...entry,
    }
    const result = turnEnded(
      { ...state.value, entries: [...state.value.entries, returned] },
      entry.threadId,
      'error',
      { isOpen: openKey() === entry.threadId, draft: currentDraft() },
    )
    state.value = result.state
    if (result.kind === 'return') putInField(result.draft)
  }

  /** The first turn of a new conversation got its id: what was queued meanwhile belongs to it. */
  function adoptNew(threadId: string) {
    state.value = adopt(state.value, threadId)
  }

  // Opening a conversation puts back the texts held for it after an error (FR-107).
  watch(deps.activeThreadId, (threadId) => {
    if (!threadId) return
    const released = release(state.value, threadId, currentDraft())
    if (!released.draft) return
    state.value = released.state
    putInField(released.draft)
  })

  // Closing the window discards every entry; nothing was written anywhere (FR-103).
  onBeforeUnmount(() => {
    state.value = emptyQueue()
  })

  return {
    state,
    chips,
    canQueue,
    injectionOffered,
    setSender,
    enqueueInput,
    promote,
    ctrlEnter,
    withdrawEntry,
    onInjected,
    onTurnEnded,
    suspend,
    resume,
    discard,
    giveBack,
    adoptNew,
    reportLeftOut,
  }
}
