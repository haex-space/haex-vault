// The relay between an extension frame's port and Rust (spec 017, research R14,
// contracts/bridge.md §Weiterleitung). Pure: the frame component moves the messages,
// `scripts/check-extensions-bridge.ts` tests them. The relay decides nothing; Rust checks every
// request (ADR-0004).

export type BridgeRequest = {
  id: string | number
  method: string
  params: unknown
}

/** `extension-frame-event` as Rust sends it, already for one frame. */
export type FrameEvent = {
  frame: string
  type: string
  data: unknown
  timestamp: number
}

/** A request on the port, or `null` for anything else (the SDK's `port:ready`, garbage). */
export function readRequest(data: unknown): BridgeRequest | null {
  if (typeof data !== 'object' || data === null) return null
  const { id, method, params } = data as Record<string, unknown>
  if (typeof id !== 'string' && typeof id !== 'number') return null
  if (typeof method !== 'string' || method.length === 0) return null
  return { id, method, params: params ?? null }
}

const MAX_DEPTH = 64

function toBase64(bytes: Uint8Array): string {
  let binary = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(binary)
}

/**
 * Makes `params` JSON for the Tauri command: `Uint8Array` and `ArrayBuffer` become
 * `{"$bytes": "<base64>"}` (research R7), arrays and plain objects are walked, everything else
 * stays. Deeper than 64 levels becomes `null`; Rust refuses such input anyway.
 */
export function encodeBytes(value: unknown, depth = 0): unknown {
  if (depth > MAX_DEPTH) return null
  if (value instanceof Uint8Array) return { $bytes: toBase64(value) }
  if (value instanceof ArrayBuffer)
    return { $bytes: toBase64(new Uint8Array(value)) }
  if (Array.isArray(value))
    return value.map((item) => encodeBytes(item, depth + 1))
  if (typeof value === 'object' && value !== null) {
    return Object.fromEntries(
      Object.entries(value).map(([key, item]) => [
        key,
        encodeBytes(item, depth + 1),
      ]),
    )
  }
  return value
}

/** Events the SDK reads flat, with their fields next to `type` (contracts/bridge.md §Meldungen). */
const FLAT_EVENTS = new Set([
  'filesync:file-changed',
  'shell:output',
  'shell:exit',
])

/**
 * The message on the port for an event: `{type, data, timestamp}` as the SDK reads it; a flat
 * event also carries the fields of its data next to `type`.
 */
export function eventMessage(event: FrameEvent): {
  type: string
  data: unknown
  timestamp: number
  [field: string]: unknown
} {
  const message = {
    type: event.type,
    data: event.data,
    timestamp: event.timestamp,
  }
  if (
    !FLAT_EVENTS.has(event.type) ||
    typeof event.data !== 'object' ||
    event.data === null
  )
    return message
  return { ...(event.data as Record<string, unknown>), ...message }
}

/** Events held for a frame whose SDK is not ready yet (8 KiB of shell output each at most). */
export const MAX_HELD_EVENTS = 256

/** A `peers:message` of the channel's reliable stream; losing one ends the channel (FR-038). */
function reliableChannel(event: FrameEvent): string | null {
  if (event.type !== 'peers:message') return null
  const data = event.data as { channelId?: unknown; reliable?: unknown } | null
  return data?.reliable === true && typeof data.channelId === 'string'
    ? data.channelId
    : null
}

/** Whether the queue may drop the event first: shell output and fast `peers:message`. */
function droppable(event: FrameEvent): boolean {
  if (event.type === 'shell:output') return true
  if (event.type !== 'peers:message') return false
  return (event.data as { reliable?: unknown } | null)?.reliable === false
}

/** The events of a WebSocket connection (spec 123); each carries the `handle` of its connection. */
const SOCKET_EVENTS = new Set([
  'web:socket-message',
  'web:socket-close',
  'web:socket-error',
])
export const SOCKET_OPEN = 'extension_web_socket_open'

/** The handle a socket event is about, or `null` for any other event. */
function socketHandle(event: FrameEvent): string | null {
  if (!SOCKET_EVENTS.has(event.type)) return null
  const handle = (event.data as { handle?: unknown } | null)?.handle
  return typeof handle === 'string' ? handle : ''
}

/** The handle `response` (the answer to a bridge call) opened, if the call was a socket open. */
export function openedSocket(method: string, response: unknown): string | null {
  if (method !== SOCKET_OPEN) return null
  const result = (response as { result?: { handle?: unknown } } | null)?.result
  return typeof result?.handle === 'string' ? result.handle : null
}

/**
 * Events for one frame. Until the SDK confirms its port (`haexspace:port:ready`) they are held
 * (FR-042); a new port (the frame loaded again) starts holding again. At most
 * {@link MAX_HELD_EVENTS} are held: beyond that the oldest droppable event goes (`shell:output`,
 * a fast `peers:message`; haex-vault does not wait for a frame that never acknowledged, so a frame
 * that never gets ready would hold a flooding shell's whole output); only when none is held, the
 * oldest event of any type goes. Losing a reliable `peers:message` is reported once per channel
 * through `onLost`, so haex-vault ends that channel instead of delivering it with a gap (spec 057
 * R8).
 *
 * The events of a WebSocket connection (spec 123) are delivered only for a handle the page knows:
 * [`learn`](FrameEventQueue.learn) is called once the answer of its `open` has been handed to the
 * page. A connection that reads at once can have its first message here before that answer is on
 * the port, and a page that loaded anew gets no event of the connections of the page before it,
 * which share its frame id; both wait here until the handle is learned, which for the old page
 * never happens.
 */
export class FrameEventQueue {
  private held: FrameEvent[] = []
  private open = false
  private readonly frame: string
  private readonly deliver: (event: FrameEvent) => void
  private readonly onLost: (channelId: string) => void
  private readonly reported = new Set<string>()
  /** Handles of connections the page was told about, until their close was delivered. */
  private readonly known = new Set<string>()
  /** Socket events of handles the page was not told about (yet). */
  private pending: FrameEvent[] = []

  constructor(
    frame: string,
    deliver: (event: FrameEvent) => void,
    onLost: (channelId: string) => void = () => {},
  ) {
    this.frame = frame
    this.deliver = deliver
    this.onLost = onLost
  }

  /** Takes an event of any frame; events of other frames are dropped. */
  push(event: FrameEvent): void {
    if (event.frame !== this.frame) return
    const handle = socketHandle(event)
    if (handle !== null && !this.known.has(handle)) {
      if (this.pending.length >= MAX_HELD_EVENTS) this.pending.shift()
      this.pending.push(event)
      return
    }
    this.route(event)
  }

  /** The answer that opened the connection `handle` is with the page: its events may go on. */
  learn(handle: string): void {
    this.known.add(handle)
    const mine = this.pending.filter((e) => socketHandle(e) === handle)
    this.pending = this.pending.filter((e) => socketHandle(e) !== handle)
    for (const event of mine) this.route(event)
  }

  private route(event: FrameEvent): void {
    if (this.open) {
      this.out(event)
      return
    }
    if (this.held.length >= MAX_HELD_EVENTS) this.dropOne()
    this.held.push(event)
  }

  private out(event: FrameEvent): void {
    this.deliver(event)
    // The close is the last event of a handle.
    if (event.type === 'web:socket-close') {
      const handle = socketHandle(event)
      if (handle !== null) this.known.delete(handle)
    }
  }

  private dropOne(): void {
    const first = this.held.findIndex(droppable)
    const dropped = this.held.splice(first === -1 ? 0 : first, 1)[0]
    if (!dropped || droppable(dropped)) return
    console.warn(
      `extension frame ${this.frame}: not ready, dropped ${dropped.type}`,
    )
    const channel = reliableChannel(dropped)
    if (channel !== null && !this.reported.has(channel)) {
      this.reported.add(channel)
      this.onLost(channel)
    }
  }

  /** The port is confirmed: everything held goes out in order. */
  ready(): void {
    this.open = true
    const held = this.held
    this.held = []
    for (const event of held) this.out(event)
  }

  /**
   * The frame loads again; hold until its new port is confirmed. The connections of the page
   * before are gone with it: nothing of them is delivered.
   */
  reset(): void {
    this.open = false
    this.known.clear()
    this.pending = []
    this.held = this.held.filter((event) => socketHandle(event) === null)
  }
}
