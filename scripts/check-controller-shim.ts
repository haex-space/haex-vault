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

/** A frame with the shim in it and its port to the host. */
function frame() {
  const pad = livePad()
  const listeners: Record<string, ((event: unknown) => void)[]> = {}
  const host = {}
  const window: Record<string, unknown> = {
    top: {},
    parent: host,
    location: { hash: '' },
    addEventListener: (type: string, listener: (event: unknown) => void) =>
      (listeners[type] ??= []).push(listener),
    removeEventListener: () => {},
    dispatchEvent: () => true,
  }
  const navigator = { getGamepads: () => [pad, null] }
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
  return {
    pad,
    listeners,
    hold: (held: boolean) =>
      port.onmessage!({ data: { type: 'controller', held } }),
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

test('the pad of a connection event is a copy, and a resting one while held', () => {
  const f = frame()
  f.hold(true)
  press(f.pad, true)
  const event: { gamepad: Pad } = { gamepad: f.pad }
  for (const listener of f.listeners.gamepadconnected ?? []) listener(event)
  assert.notEqual(event.gamepad, f.pad)
  assert.deepEqual(seen(event.gamepad), [false, 0])
})
