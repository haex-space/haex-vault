// Run with `node --test scripts/check-extensions-host-tokens.ts`. Spec 108 (the host tells extensions
// the colours): the names the host may send, the map built from the values the appearance code
// already derived, and the throttle that keeps a dragged control from flooding the frames.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { derive } from '../src/lib/appearance/derive.ts'
import { BRAND_PRESETS, TINT_PRESETS } from '../src/lib/appearance/presets.ts'
import {
  CONTROLS,
  DEFAULT_APPEARANCE,
  type Appearance,
} from '../src/lib/appearance/schema.ts'
import {
  isBrandControl,
  type Scheme,
  type TokenName,
} from '../src/lib/appearance/tokens.ts'
import {
  HOST_TOKEN_NAMES,
  hostTokensOf,
} from '../src/lib/extensions/hostTokens.ts'
import { throttleLatest } from '../src/lib/extensions/throttleLatest.ts'

// The 27 names of the shared UI layer (specs/107-design-system-tokens/contracts/theme.md, "Brand
// roles" and "Neutral surfaces and text", as merged in haex-vault#1248).
const LAYER_NAMES = [
  'primary',
  'primary-foreground',
  'secondary',
  'secondary-foreground',
  'tertiary',
  'tertiary-foreground',
  'ring',
  'sidebar-primary',
  'sidebar-primary-foreground',
  'sidebar-ring',
  'background',
  'foreground',
  'card',
  'card-foreground',
  'popover',
  'popover-foreground',
  'muted',
  'muted-foreground',
  'hover',
  'hover-foreground',
  'border',
  'input',
  'sidebar',
  'sidebar-foreground',
  'sidebar-hover',
  'sidebar-hover-foreground',
  'sidebar-border',
]

const NOT_SENT = [
  '--accent',
  '--accent-foreground',
  '--sidebar-accent',
  '--sidebar-accent-foreground',
]

const SCHEMES: Scheme[] = ['light', 'dark']

function appearances(): Array<[string, Appearance]> {
  const out: Array<[string, Appearance]> = [['defaults', DEFAULT_APPEARANCE]]
  for (const control of CONTROLS) {
    const presets = isBrandControl(control) ? BRAND_PRESETS : TINT_PRESETS
    for (const preset of presets) {
      out.push([
        `${control} preset ${preset.id}`,
        { ...DEFAULT_APPEARANCE, [control]: { preset: preset.id } },
      ])
    }
    for (const custom of ['#ffffaa', '#000000', '#ffffff', '#ff00ff']) {
      out.push([
        `${control} custom ${custom}`,
        { ...DEFAULT_APPEARANCE, [control]: { custom } },
      ])
    }
  }
  return out
}

test('the host list is the 27 names of the layer', () => {
  assert.equal(HOST_TOKEN_NAMES.length, 27)
  assert.deepEqual([...HOST_TOKEN_NAMES].sort(), [...LAYER_NAMES].sort())
  assert.equal(new Set(HOST_TOKEN_NAMES).size, HOST_TOKEN_NAMES.length)
})

test('the map holds all 27 names of the host list with values equal to what the appearance derived', () => {
  const sets = appearances()
  assert.ok(sets.length > 30)
  for (const [label, appearance] of sets) {
    for (const scheme of SCHEMES) {
      const derived = derive(appearance, scheme).tokens
      const map = hostTokensOf(derived)
      const names = Object.keys(map)
      assert.equal(names.length, 27, `${label} ${scheme}`)
      for (const key of names) {
        assert.ok(key.startsWith('--'), key)
        const name = key.slice(2)
        assert.ok(HOST_TOKEN_NAMES.includes(name), `${name} is not a host name`)
        assert.equal(
          map[key],
          derived[name as TokenName],
          `${label} ${scheme} ${key}`,
        )
        assert.ok(map[key]!.startsWith('oklch('), `${key}: ${map[key]}`)
      }
    }
  }
})

test('no name of the old neutral meaning is sent, the four brand tokens are (spec 116)', () => {
  for (const scheme of SCHEMES) {
    const derived = derive(DEFAULT_APPEARANCE, scheme).tokens
    const map = hostTokensOf(derived)
    for (const name of NOT_SENT) assert.ok(!(name in map), name)
    // The neutral value is sent as `muted`; the brand roles carry their own values, not a grey.
    assert.ok('--muted' in map)
    for (const name of [
      'secondary',
      'secondary-foreground',
      'tertiary',
      'tertiary-foreground',
    ] as const) {
      assert.equal(map[`--${name}`], derived[name], `${scheme} ${name}`)
    }
    assert.notEqual(map['--secondary'], map['--muted'])
    assert.notEqual(map['--tertiary'], map['--muted'])
  }
})

test('no appearance gives an empty map', () => {
  assert.deepEqual(hostTokensOf(null), {})
})

test('the map is built from derived values: hostTokens.ts does not call derive itself', () => {
  const source = readFileSync(
    new URL('../src/lib/extensions/hostTokens.ts', import.meta.url),
    'utf8',
  )
  assert.ok(!/\bderive\s*\(/.test(source))
  assert.ok(!/from\s+['"].*derive/.test(source))
})

/** A clock the throttle can be driven with. */
function fakeClock() {
  let now = 0
  let next = 1
  const timers = new Map<number, { at: number; fn: () => void }>()
  return {
    timers: {
      now: () => now,
      setTimeout: (fn: () => void, ms: number) => {
        const id = next++
        timers.set(id, { at: now + ms, fn })
        return id
      },
      clearTimeout: (id: unknown) => void timers.delete(id as number),
    },
    advance(ms: number) {
      const end = now + ms
      for (;;) {
        const due = [...timers.entries()]
          .filter(([, t]) => t.at <= end)
          .sort((a, b) => a[1].at - b[1].at)[0]
        if (!due) break
        timers.delete(due[0])
        now = due[1].at
        due[1].fn()
      }
      now = end
    },
  }
}

test('throttleLatest: the first call runs at once, calls inside the interval run once at its end with the last arguments', () => {
  const clock = fakeClock()
  const ran: number[] = []
  const call = throttleLatest((n: number) => ran.push(n), 100, clock.timers)
  call(1)
  assert.deepEqual(ran, [1])
  clock.advance(20)
  call(2)
  clock.advance(20)
  call(3)
  assert.deepEqual(ran, [1])
  clock.advance(60)
  assert.deepEqual(ran, [1, 3])
})

test('throttleLatest: after a quiet period the next call runs at once, and no last value is lost', () => {
  const clock = fakeClock()
  const ran: number[] = []
  const call = throttleLatest((n: number) => ran.push(n), 100, clock.timers)
  call(1)
  clock.advance(500)
  call(2)
  assert.deepEqual(ran, [1, 2])
  call(3)
  clock.advance(1000)
  assert.deepEqual(ran, [1, 2, 3])
})

test('throttleLatest: 50 calls in one second run at most 11 times and the last one always runs', () => {
  const clock = fakeClock()
  const ran: number[] = []
  const call = throttleLatest((n: number) => ran.push(n), 100, clock.timers)
  for (let i = 1; i <= 50; i++) {
    call(i)
    clock.advance(20)
  }
  clock.advance(500)
  assert.ok(ran.length <= 11, `ran ${ran.length} times`)
  assert.equal(ran.at(-1), 50)
})
