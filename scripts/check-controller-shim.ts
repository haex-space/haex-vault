// Part of `pnpm check:controller` (spec 131 FR-004, research R2): the frame shim, taken out of the
// Rust source and run, keeps an extension from reading the controller while haex-vault says so.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { createContext, runInContext } from 'node:vm'

const source = readFileSync(
  new URL('../src-tauri/src/extensions/protocol/shim.rs', import.meta.url),
  'utf8',
)
const SHIM = /pub const SHIM: &str = r#"([\s\S]*?)"#;/.exec(source)![1]!

type Pad = {
  index: number
  id: string
  mapping: string
  connected: boolean
  timestamp: number
  axes: number[]
  buttons: { pressed: boolean; touched: boolean; value: number }[]
}

function livePad(): Pad {
  return {
    index: 0,
    id: 'pad',
    mapping: 'standard',
    connected: true,
    timestamp: 1,
    axes: [0, 0, 0, 0],
    buttons: Array.from({ length: 17 }, () => ({
      pressed: false,
      touched: false,
      value: 0,
    })),
  }
}

/** A frame with the shim in it and its port to the host, which has said that no dialog is open. */
function frame({ told = true, nested = false } = {}) {
  const pad = livePad()
  const listeners: Record<string, ((event: unknown) => void)[]> = {}
  const sent: unknown[] = []
  const host = { postMessage: (data: unknown) => void sent.push(data) }
  const window: Record<string, unknown> = {
    // The extension's frame sits directly in haex-vault's window; a nested one does not.
    top: nested ? {} : host,
    parent: host,
    location: { hash: '' },
    addEventListener: (type: string, listener: (event: unknown) => void) =>
      (listeners[type] ??= []).push(listener),
    removeEventListener: () => {},
    dispatchEvent: () => true,
  }
  const pads: (Pad | null)[] = [pad, null]
  const navigator = { getGamepads: () => pads }
  const context = createContext({
    window,
    navigator,
    document: { title: '' },
    history: { pushState: () => {}, replaceState: () => {} },
    MutationObserver: class {
      observe() {}
    },
    Event,
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
  })
  runInContext(SHIM, context)
  const port = { postMessage: () => {}, close: () => {} } as {
    postMessage: () => void
    close: () => void
    onmessage?: (event: unknown) => void
  }
  for (const listener of listeners.message ?? [])
    listener({
      source: host,
      data: { type: 'haex:frame:init', shortcuts: [] },
      ports: [port],
    })
  if (told) port.onmessage!({ data: { type: 'controller', held: false } })
  return {
    pad,
    listeners,
    sent,
    window,
    /** What a frame receives outside the port: from the frame around it or inside it. */
    message: (source: unknown, data: unknown) => {
      for (const listener of listeners.message ?? []) listener({ source, data })
    },
    host,
    pads,
    hold: (held: boolean) =>
      port.onmessage!({ data: { type: 'controller', held } }),
    /** What the host says over the port. */
    tell: (data: unknown) => port.onmessage!({ data }),
    read: () => navigator.getGamepads()[0] as Pad,
  }
}

const press = (pad: Pad, down: boolean) => {
  pad.buttons[0] = { pressed: down, touched: down, value: down ? 1 : 0 }
  pad.axes[0] = down ? 0.8 : 0
}
const seen = (pad: Pad) => [pad.buttons[0]!.pressed, pad.axes[0]]

test('without a dialog the extension reads the pad as it is', () => {
  const f = frame()
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [true, 0.8])
  assert.equal(f.read().id, 'pad')
})

test('while held every button is up and every axis at rest, and the pad stays', () => {
  const f = frame()
  f.hold(true)
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [false, 0])
  assert.equal(f.read().connected, true)
  assert.equal(f.read().buttons.length, 17)
})

test('after the dialog the press that answered it stays hidden until released', () => {
  const f = frame()
  f.hold(true)
  press(f.pad, true)
  f.hold(false)
  assert.deepEqual(seen(f.read()), [false, 0])
  press(f.pad, false)
  assert.deepEqual(seen(f.read()), [false, 0])
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [true, 0.8])
})

test('a pad object the extension kept does not change under it', () => {
  const f = frame()
  const kept = f.read()
  f.hold(true)
  press(f.pad, true)
  assert.equal(kept.buttons[0]!.pressed, false)
})

function eventPad(f: ReturnType<typeof frame>, type: string, pad: Pad): Pad {
  const event: { gamepad: Pad } = { gamepad: pad }
  for (const listener of f.listeners[type] ?? []) listener(event)
  return event.gamepad
}

test('the pad of a connection event stays live, and rests while held', () => {
  const f = frame()
  const kept = eventPad(f, 'gamepadconnected', f.pad)
  assert.notEqual(kept, f.pad)
  press(f.pad, true)
  assert.deepEqual(seen(kept), [true, 0.8])
  f.hold(true)
  assert.deepEqual(seen(kept), [false, 0])
  assert.equal(kept.connected, true)
})

test('a kept pad does not report a later pad at its index', () => {
  const f = frame()
  const kept = eventPad(f, 'gamepadconnected', f.pad)
  const last = eventPad(f, 'gamepaddisconnected', f.pad)
  press(f.pad, true)
  for (const gone of [kept, last]) {
    assert.equal(gone.connected, false)
    assert.deepEqual(seen(gone), [false, 0])
  }
  f.pads[0] = f.pad
  assert.equal(kept.connected, false)
})

test('a new document rests until the host says whether a dialog is open', () => {
  const f = frame({ told: false })
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [false, 0])
  // No dialog: the button held across the load still has to be released first.
  f.hold(false)
  assert.deepEqual(seen(f.read()), [false, 0])
  press(f.pad, false)
  f.read()
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [true, 0.8])
})

test('a frame inside the extension, which haex-vault never tells, does not rest', () => {
  const f = frame({ told: false, nested: true })
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [true, 0.8])
})

/** Without the other realm's prototypes, which `deepEqual` tells apart. */
const plain = (value: unknown) => JSON.parse(JSON.stringify(value))

test('a nested frame asks for the state and rests when the frame around it says so', () => {
  const f = frame({ told: false, nested: true })
  assert.deepEqual(plain(f.sent), [{ type: 'haex:frame:held?' }])
  f.message(f.host, { type: 'haex:frame:held', held: true })
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [false, 0])
  f.message(f.host, { type: 'haex:frame:held', held: false })
  assert.deepEqual(seen(f.read()), [false, 0])
  press(f.pad, false)
  f.read()
  press(f.pad, true)
  assert.deepEqual(seen(f.read()), [true, 0.8])
})

test('a frame passes the state on to the frames inside it, also to one that asks later', () => {
  const f = frame()
  const told: unknown[] = []
  const child = { postMessage: (data: unknown) => void told.push(data) }
  Object.assign(f.window, { length: 1, 0: child })
  f.hold(true)
  f.message(child, { type: 'haex:frame:held?' })
  f.message({}, { type: 'haex:frame:held?' })
  const held = { type: 'haex:frame:held', held: true }
  assert.deepEqual(plain(told), [held, held])
})

test('what the buttons mean reaches the page, now and on every change', () => {
  const f = frame()
  const events: string[] = []
  f.window.dispatchEvent = (event: Event) => events.push(event.type)
  const scheme = { confirm: 1, back: 0, pageUp: 4, pageDown: 5, menu: 3 }
  f.tell({ type: 'controller', held: false, scheme })
  const given = f.window.haexController as { scheme: unknown }
  assert.deepEqual({ ...(given.scheme as object) }, scheme)
  assert.deepEqual(events, ['haexcontrollerchange'])
  // An older haex-vault says nothing about it, and that changes nothing.
  f.hold(true)
  assert.equal(f.window.haexController, given)
})
