// A throttle that never loses the last call (spec 108, research R3). Pure: the clock is a parameter.

export interface ThrottleTimers {
  now(): number
  setTimeout(callback: () => void, ms: number): unknown
  clearTimeout(handle: unknown): void
}

const REAL_TIMERS: ThrottleTimers = {
  now: () => Date.now(),
  setTimeout: (callback, ms) => setTimeout(callback, ms),
  clearTimeout: (handle) => clearTimeout(handle as number),
}

/**
 * Runs `fn` at once for the first call, then at most once per `ms`: calls inside the interval are
 * folded into one run at its end with the arguments of the last of them.
 */
export function throttleLatest<Args extends unknown[]>(
  fn: (...args: Args) => void,
  ms: number,
  timers: ThrottleTimers = REAL_TIMERS,
): (...args: Args) => void {
  let lastRun = Number.NEGATIVE_INFINITY
  let pending: Args | null = null
  let handle: unknown = null

  const run = (args: Args) => {
    lastRun = timers.now()
    fn(...args)
  }

  return (...args: Args) => {
    const wait = lastRun + ms - timers.now()
    if (wait <= 0 && handle === null) {
      run(args)
      return
    }
    pending = args
    if (handle !== null) return
    handle = timers.setTimeout(
      () => {
        handle = null
        const next = pending
        pending = null
        if (next) run(next)
      },
      Math.max(wait, 0),
    )
  }
}
