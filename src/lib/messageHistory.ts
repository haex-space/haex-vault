/**
 * The pure recorder of the message history (spec 117 US1, research R2/R4): what a toast of the
 * toast library becomes as a kept entry, and when it is sent. No DOM global and no Tauri import,
 * so a node test runs it; the plugin `messageHistory.client.ts` feeds it and sends.
 */

import { messageText } from './diagnosticLog.ts'

export type HistoryKind = 'error' | 'warning' | 'success' | 'info'

/** A toast as the library holds it; only the fields the recorder reads. */
export interface SeenToast {
  id: string | number
  type?: string
  title?: unknown
  description?: unknown
}

/** The shape of `MessageHistoryToast`, which the command takes. */
export interface KeptToast {
  id: string
  kind: HistoryKind
  title: string
  description: string | null
  origin: string
  firstAt: number
  lastAt: number
  repeats: number
}

export interface RecorderDeps {
  now(): number
  /** A random id for a new entry. */
  newId(): string
  /** The app or extension of the focused tab, at the first sight of a toast. */
  origin(): string
  /** The name of an installed extension. */
  extensionName(extensionId: string): string | undefined
  /** Sends one entry; failures are the sender's to drop. */
  send(sessionId: string, toast: KeptToast): void
}

export interface Recorder {
  /** The vault session's token, or null before the unlock and after the close. */
  setSession(token: string | null): void
  /** Forget active toast state after the saved history is cleared in this session. */
  reset(): void
  /** A toast was shown or changed. */
  seen(toast: SeenToast): void
  /** A toast was dismissed. */
  dismissed(id: string | number): void
}

/** The same toast within this time of the last entry raises its count (research R2). */
export const REPEAT_WINDOW_MS = 10_000
export const MESSAGE_HISTORY_CLEARED_EVENT = 'haex:message-history-cleared'
/** The prefix of a toast id the extension host gives: `ext:<extensionId>:…` (research R4). */
const EXTENSION_PREFIX = 'ext:'
const COMPONENT = '[component]'
/** A title or description not read yet. */
const UNREAD = Symbol('unread')

/** The kind of a toast type; `loading` is decided when it turns into another. */
export function kindOf(type: string | undefined): HistoryKind {
  if (type === 'error' || type === 'warning' || type === 'success') return type
  return 'info'
}

/** The text of a title or description: a string, the string a function returns, or `[component]`. */
function textOf(value: unknown): string | null {
  if (value === undefined || value === null) return null
  const resolved =
    typeof value === 'function' ? safeCall(value as () => unknown) : value
  if (typeof resolved === 'string') return messageText([resolved])
  return COMPONENT
}

function safeCall(fn: () => unknown): unknown {
  try {
    return fn()
  } catch {
    return COMPONENT
  }
}

interface Tracked {
  entry: KeptToast | null
  origin: string
  firstAt: number
  rawTitle: unknown
  rawDescription: unknown
  title: string
  description: string | null
  loading: boolean
}

export function createRecorder(deps: RecorderDeps): Recorder {
  let session: string | null = null
  /** Toasts seen without a session: never kept, even when they change after the unlock. */
  const outside = new Set<string | number>()
  let tracked = new Map<string | number, Tracked>()
  let lastEntry: KeptToast | null = null

  const originOf = (id: string | number): string => {
    if (typeof id === 'string' && id.startsWith(EXTENSION_PREFIX)) {
      const extensionId = id.slice(EXTENSION_PREFIX.length).split(':')[0] ?? ''
      return deps.extensionName(extensionId) ?? extensionId
    }
    return deps.origin()
  }

  const send = (entry: KeptToast) => {
    if (session) deps.send(session, entry)
  }

  /** Writes a toast as `kind`: a change of its entry, a repeat of the last entry, or a new one. */
  const write = (toast: Tracked, kind: HistoryKind) => {
    const now = deps.now()
    if (toast.entry) {
      const { entry } = toast
      if (
        entry.kind === kind &&
        entry.title === toast.title &&
        entry.description === toast.description
      )
        return
      Object.assign(entry, {
        kind,
        title: toast.title,
        description: toast.description,
        lastAt: now,
      })
      lastEntry = entry
      send(entry)
      return
    }
    const last = lastEntry
    if (
      last &&
      last.kind === kind &&
      last.origin === toast.origin &&
      last.title === toast.title &&
      last.description === toast.description &&
      now - last.lastAt <= REPEAT_WINDOW_MS
    ) {
      last.repeats += 1
      last.lastAt = now
      toast.entry = last
      send(last)
      return
    }
    const entry: KeptToast = {
      id: deps.newId(),
      kind,
      title: toast.title,
      description: toast.description,
      origin: toast.origin,
      firstAt: toast.firstAt,
      lastAt: now,
      repeats: 1,
    }
    toast.entry = entry
    lastEntry = entry
    send(entry)
  }

  const reset = () => {
    // Toasts already visible at the time of a reset belong to the deleted history. Ignore later
    // changes to those ids, while allowing the next toast to start a fresh entry.
    for (const id of tracked.keys()) outside.add(id)
    tracked = new Map()
    lastEntry = null
  }

  return {
    setSession(token) {
      if (token === session) return
      session = token
      // A new vault starts with nothing tracked; what is on screen now stays out.
      reset()
    },

    reset,

    seen(toast) {
      if (outside.has(toast.id)) return
      if (!session) {
        outside.add(toast.id)
        return
      }
      let state = tracked.get(toast.id)
      if (!state) {
        state = {
          entry: null,
          origin: originOf(toast.id),
          firstAt: deps.now(),
          rawTitle: UNREAD,
          rawDescription: UNREAD,
          title: '',
          description: null,
          loading: false,
        }
        tracked.set(toast.id, state)
      }
      // A function is called once per value, not on every change of the list.
      if (state.rawTitle !== toast.title) {
        state.rawTitle = toast.title
        state.title = textOf(toast.title) ?? ''
      }
      if (state.rawDescription !== toast.description) {
        state.rawDescription = toast.description
        state.description = textOf(toast.description)
      }
      state.loading = toast.type === 'loading'
      if (state.loading) return
      write(state, kindOf(toast.type))
    },

    dismissed(id) {
      if (outside.delete(id)) return
      const state = tracked.get(id)
      if (!state) return
      tracked.delete(id)
      if (state.loading && session) write(state, 'info')
    },
  }
}
