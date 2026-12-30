// What the state of the controllers becomes while a dialog is open (spec 131,
// contracts/controller.md). Pure: the state and the time come in, actions come out.

export type PadSnapshot = {
  index: number
  mapping: string
  buttons: readonly { pressed: boolean }[]
  axes: readonly number[]
}

export type PadAction =
  'up' | 'down' | 'left' | 'right' | 'activate' | 'back' | 'pageUp' | 'pageDown'

/** A and B have no effect while a dialog has been visible for less than this. */
export const ANSWER_LOCK_MS = 500
const REPEAT_DELAY_MS = 400
const REPEAT_EVERY_MS = 120
const STICK = 0.5

const BUTTONS: ReadonlyArray<[number, PadAction]> = [
  [0, 'activate'],
  [1, 'back'],
  [4, 'pageUp'],
  [5, 'pageDown'],
  [12, 'up'],
  [13, 'down'],
  [14, 'left'],
  [15, 'right'],
]
const REPEATING = new Set<PadAction>(['up', 'down', 'left', 'right'])
const ANSWERING = new Set<PadAction>(['activate', 'back'])

function downOf(pad: PadSnapshot): Set<PadAction> {
  const down = new Set<PadAction>()
  for (const [index, action] of BUTTONS)
    if (pad.buttons[index]?.pressed) down.add(action)
  const [x = 0, y = 0] = pad.axes
  if (x <= -STICK) down.add('left')
  if (x >= STICK) down.add('right')
  if (y <= -STICK) down.add('up')
  if (y >= STICK) down.add('down')
  return down
}

/** `next` is when a held action repeats; `null` for one that does nothing until released. */
type Held = Map<PadAction, number | null>

export function createPadReader(openedAt: number) {
  let since = openedAt
  const pads = new Map<number, Held>()
  let muted = false

  return {
    /** A new question: what is down now does nothing, and A and B are locked again. */
    reset(now: number): void {
      since = now
      pads.clear()
      muted = false
    },

    /** What is down now does not count as `used`: only a press after all is released. */
    awaitRelease(): void {
      muted = true
    },

    /** Everything down now does nothing until it is released. */
    blockHeld(): void {
      for (const held of pads.values())
        for (const action of held.keys()) held.set(action, null)
    },

    /**
     * `used` tells that something is down, whether or not it does anything. `actions` end with the
     * first answer: it may bring up the next question, which nothing pressed now may answer.
     */
    read(
      snapshots: readonly (PadSnapshot | null)[],
      now: number,
    ): { actions: PadAction[]; used: boolean } {
      const actions: PadAction[] = []
      let used = false
      const present = new Set<number>()
      for (const pad of snapshots) {
        if (!pad || pad.mapping !== 'standard') continue
        present.add(pad.index)
        const down = downOf(pad)
        if (down.size > 0) used = true
        const held = pads.get(pad.index)
        if (!held) {
          // First sight of this pad: what it holds began before.
          pads.set(pad.index, new Map([...down].map((a) => [a, null])))
          continue
        }
        for (const action of [...held.keys()])
          if (!down.has(action)) held.delete(action)
        for (const action of down) {
          const next = held.get(action)
          if (next === undefined) {
            const locked = ANSWERING.has(action) && now - since < ANSWER_LOCK_MS
            held.set(
              action,
              !locked && REPEATING.has(action) ? now + REPEAT_DELAY_MS : null,
            )
            if (!locked) actions.push(action)
          } else if (next !== null && now >= next) {
            held.set(action, now + REPEAT_EVERY_MS)
            actions.push(action)
          }
        }
      }
      for (const index of [...pads.keys()])
        if (!present.has(index)) pads.delete(index)
      if (muted) {
        muted = used
        used = false
      }
      const answer = actions.findIndex((action) => ANSWERING.has(action))
      return {
        actions: answer < 0 ? actions : actions.slice(0, answer + 1),
        used,
      }
    },
  }
}
