/**
 * The messages a person typed while the agent was answering (spec 072 US9, FR-090 to FR-107).
 *
 * Pure state in, state out, so every rule can be replayed without a window: the queue is per
 * conversation, each entry keeps the idempotency key it got when it was made (it is kept when the
 * entry is promoted to an injection), and a conversation's entries leave one at a time, in the order
 * they were typed, after that conversation's own turn has ended. The queue lives in the window only:
 * nothing here is written anywhere, and closing the app discards it (FR-103).
 */

/** At most this many entries wait per conversation; the next one is refused (FR-104). */
export const MAX_QUEUED_PER_CONVERSATION = 10

/** The conversation that has no id yet: the first message of a new conversation is still being set up. */
export const NEW_CONVERSATION = ''

/** What an attachment needs to be sent: the path of the chosen file. Anything more (the chip's name,
 * its kind) rides along untouched, so a returned attachment can be shown again as it was. */
export interface QueuedAttachment {
  path: string
  id?: string
}

/** One message waiting for its conversation (FR-092). */
export interface QueueEntry<A extends QueuedAttachment = QueuedAttachment> {
  /** Made when the entry is made and kept when it is promoted (FR-092). */
  key: string
  threadId: string
  text: string
  attachments: A[]
  effort: string | null
  /** Typing order across the whole window; a conversation's entries leave in this order. */
  seq: number
  /** Handed to the running turn with "Jetzt senden" and not yet reported stored: shown as
   * "Wird eingefügt" (FR-093). */
  promoting: boolean
  /** The person pressed the X of a chip that was handed to the running turn; the host is asked to give
   * it back. Such an entry never goes out as a turn of its own, whichever way the turn ends. */
  withdrawing: boolean
}

/** What an input field holds: the text and what is attached. */
export interface Draft<A extends QueuedAttachment = QueuedAttachment> {
  text: string
  attachments: A[]
}

export interface QueueState<A extends QueuedAttachment = QueuedAttachment> {
  entries: QueueEntry<A>[]
  /** Texts returned after an error for a conversation that was not open; applied when it is opened
   * (FR-107). */
  held: Record<string, Draft<A>>
  nextSeq: number
}

export function emptyQueue<
  A extends QueuedAttachment = QueuedAttachment,
>(): QueueState<A> {
  return { entries: [], held: {}, nextSeq: 1 }
}

export type NewEntry<A extends QueuedAttachment> = Pick<
  QueueEntry<A>,
  'key' | 'threadId' | 'text' | 'attachments' | 'effort'
>

/** The entries of one conversation, in the order they were typed. */
export function entriesOf<A extends QueuedAttachment>(
  state: QueueState<A>,
  threadId: string,
): QueueEntry<A>[] {
  return state.entries
    .filter((entry) => entry.threadId === threadId)
    .sort((a, b) => a.seq - b.seq)
}

/**
 * Adds an entry at the end of its conversation's queue. Refused (`accepted: false`, state as it was)
 * when the conversation already has [`MAX_QUEUED_PER_CONVERSATION`] entries, or the text is empty.
 * A key that is already queued is not added twice.
 */
export function enqueue<A extends QueuedAttachment>(
  state: QueueState<A>,
  entry: NewEntry<A>,
): { state: QueueState<A>; accepted: boolean } {
  if (!entry.text.trim()) return { state, accepted: false }
  if (state.entries.some((held) => held.key === entry.key))
    return { state, accepted: true }
  if (entriesOf(state, entry.threadId).length >= MAX_QUEUED_PER_CONVERSATION)
    return { state, accepted: false }
  return {
    state: {
      ...state,
      entries: [
        ...state.entries,
        {
          ...entry,
          seq: state.nextSeq,
          promoting: false,
          withdrawing: false,
        },
      ],
      nextSeq: state.nextSeq + 1,
    },
    accepted: true,
  }
}

/** Removes an entry, queued or marked "Wird eingefügt" alike (the X of a chip, FR-093). */
export function withdraw<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
): QueueState<A> {
  return { ...state, entries: state.entries.filter((e) => e.key !== key) }
}

/** The host reported the entry stored in the running turn: it is in the history now, its chip goes
 * (FR-096). */
export function consumed<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
): QueueState<A> {
  return withdraw(state, key)
}

function update<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
  change: Partial<QueueEntry<A>>,
): QueueState<A> {
  return {
    ...state,
    entries: state.entries.map((entry) =>
      entry.key === key ? { ...entry, ...change } : entry,
    ),
  }
}

/** The entry was handed to the running turn: it keeps its place and shows "Wird eingefügt". */
export function markPromoting<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
): QueueState<A> {
  return update(state, key, { promoting: true })
}

/** The host answered _no running turn_: the entry stays a plain queue entry, silently (FR-095). */
export function unmark<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
): QueueState<A> {
  return update(state, key, { promoting: false })
}

/** A turn ended without taking an entry that was marked: it keeps its place and loses its mark
 * (FR-097). */
export function resetMarks<A extends QueuedAttachment>(
  state: QueueState<A>,
  threadId: string,
): QueueState<A> {
  return {
    ...state,
    entries: state.entries.map((entry) =>
      entry.threadId === threadId && entry.promoting
        ? { ...entry, promoting: false }
        : entry,
    ),
  }
}

/** The X of a chip that was handed to the running turn: it stays visible and keeps its place, but no
 * turn end sends it (FR-095). */
export function markWithdrawing<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
): QueueState<A> {
  return update(state, key, { withdrawing: true })
}

/** The withdrawal could not be asked (the call failed): the chip is an ordinary handed-over one again. */
export function clearWithdrawing<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
): QueueState<A> {
  return update(state, key, { withdrawing: false })
}

/** The host answered the withdrawal of a handed-over entry. Taken back: it is gone. Refused while the
 * entry is still marked: the turn took it, and its chip goes with `chat-message-injected` (or the
 * turn's end, which does not send it). Refused after the mark was reset: the turn ended without
 * taking it, so it was never stored and the person's removal stands. */
export function withdrawalAnswered<A extends QueuedAttachment>(
  state: QueueState<A>,
  key: string,
  withdrawn: boolean,
): QueueState<A> {
  const entry = state.entries.find((e) => e.key === key)
  if (!entry) return state
  return withdrawn || !entry.promoting ? withdraw(state, key) : state
}

/** The conversation got its id: what was queued while its first turn was set up belongs to it now. */
export function adopt<A extends QueuedAttachment>(
  state: QueueState<A>,
  threadId: string,
): QueueState<A> {
  if (!state.entries.some((entry) => entry.threadId === NEW_CONVERSATION))
    return state
  return {
    ...state,
    entries: state.entries.map((entry) =>
      entry.threadId === NEW_CONVERSATION ? { ...entry, threadId } : entry,
    ),
  }
}

/** The text of the returned entries and then the draft already in the field, a blank line between,
 * each attachment once (FR-107). */
export function mergeDrafts<A extends QueuedAttachment>(
  returned: Draft<A>[],
  existing: Draft<A>,
): Draft<A> {
  const texts = [...returned.map((d) => d.text), existing.text]
    .map((text) => text.trim())
    .filter((text) => text.length > 0)
  const seen = new Set<string>()
  const attachments: A[] = []
  for (const attachment of [
    ...returned.flatMap((d) => d.attachments),
    ...existing.attachments,
  ]) {
    if (seen.has(attachment.path)) continue
    seen.add(attachment.path)
    attachments.push(attachment)
  }
  return { text: texts.join('\n\n'), attachments }
}

/** How a turn ended, as far as the queue cares (`TurnCompleteEvent.finishReason`). */
export type TurnEnd = 'complete' | 'cancelled' | 'error' | 'tool_limit_reached'

export type AfterTurn<A extends QueuedAttachment> =
  | { kind: 'none'; state: QueueState<A> }
  | { kind: 'send'; state: QueueState<A>; entry: QueueEntry<A> }
  | {
      kind: 'return'
      state: QueueState<A>
      /** What goes into the field of the conversation, when it is the open one. */
      draft: Draft<A>
    }

/**
 * What happens to a conversation's queue when its turn has ended (FR-094, FR-103, FR-107):
 * - a normal finish, the round cap or a stop: the first entry goes out as a new turn (marks that the
 *   turn did not take are reset first, so it is a plain entry again); the next follows when that turn
 *   ends;
 * - an entry the person is taking back from the turn (`withdrawing`) is dropped, never sent;
 * - an error: nothing is sent; every entry leaves the queue and its text and attachments return to
 *   the field when the conversation is the open one (`draft` is the field's content then and the
 *   merged result is given back), or are held with the conversation until it is opened.
 */
export function turnEnded<A extends QueuedAttachment>(
  state: QueueState<A>,
  threadId: string,
  end: TurnEnd,
  open: { isOpen: boolean; draft: Draft<A> },
): AfterTurn<A> {
  // An entry whose withdrawal is under way is the person's to remove: it neither goes out nor returns.
  const marked = resetMarks(state, threadId)
  const reset: QueueState<A> = {
    ...marked,
    entries: marked.entries.filter(
      (e) => e.threadId !== threadId || !e.withdrawing,
    ),
  }
  const waiting = entriesOf(reset, threadId)
  if (waiting.length === 0) return { kind: 'none', state: reset }
  if (end === 'error') {
    const returned = waiting.map((e) => ({
      text: e.text,
      attachments: e.attachments,
    }))
    const without: QueueState<A> = {
      ...reset,
      entries: reset.entries.filter((e) => e.threadId !== threadId),
    }
    if (open.isOpen) {
      return {
        kind: 'return',
        state: without,
        draft: mergeDrafts(returned, open.draft),
      }
    }
    const before = state.held[threadId]
    const held = mergeDrafts(before ? [before, ...returned] : returned, {
      text: '',
      attachments: [],
    })
    return {
      kind: 'none',
      state: { ...without, held: { ...without.held, [threadId]: held } },
    }
  }
  const [first] = waiting
  return {
    kind: 'send',
    state: withdraw(reset, (first as QueueEntry<A>).key),
    entry: first as QueueEntry<A>,
  }
}

/** The conversation was opened: texts held for it after an error go into the field, before what is
 * there (FR-107). `null` when nothing was held. */
export function release<A extends QueuedAttachment>(
  state: QueueState<A>,
  threadId: string,
  draft: Draft<A>,
): { state: QueueState<A>; draft: Draft<A> | null } {
  const held = state.held[threadId]
  if (!held) return { state, draft: null }
  const rest = Object.fromEntries(
    Object.entries(state.held).filter(([id]) => id !== threadId),
  )
  return {
    state: { ...state, held: rest },
    draft: mergeDrafts([held], draft),
  }
}

/** What the window knows when a message is sent. */
export interface SendContext {
  /** A turn runs in the open conversation, or its first step is being set up. */
  turnRunning: boolean
  /** The model is a delegate (no step to inject into) or its adapter is not injectable (FR-102). */
  injectable: boolean
}

/** Where Enter goes: a turn runs, so the message is queued; otherwise it is sent (FR-091). */
export function onEnter(
  context: Pick<SendContext, 'turnRunning'>,
): 'send' | 'queue' {
  return context.turnRunning ? 'queue' : 'send'
}

/**
 * Where Ctrl+Enter goes (FR-091): with a running turn whose model can take an injection the message
 * is injected; with a running turn that cannot, it acts as Enter and queues; without a running turn
 * it sends as Enter does.
 */
export function onCtrlEnter(context: SendContext): 'send' | 'inject' | 'queue' {
  if (!context.turnRunning) return 'send'
  return context.injectable ? 'inject' : 'queue'
}

/** Whether a chip shows "Jetzt senden": injection is offered, and the entry is not marked already
 * (FR-093, FR-102, FR-106). */
export function offersSendNow(
  context: SendContext,
  entry: Pick<QueueEntry, 'promoting'>,
): boolean {
  return context.turnRunning && context.injectable && !entry.promoting
}
