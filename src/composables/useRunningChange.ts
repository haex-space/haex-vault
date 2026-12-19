import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import {
  changeWithRunning,
  escalateUntilSettled,
  type ChangeResult,
  type RunningAnswer,
  type RunningChoice,
  type RunningWork,
} from '~/lib/extensions/runningChange'

/** How often "end now" is sent again until the change is over. */
const ESCALATE_EVERY_MS = 250

/**
 * The question before a disable, an update or a removal of an extension whose backend still runs
 * (spec 110 FR-033): wait, end now, or cancel. It asks only when something runs. While a waiting
 * change is pending the dialog stays open and offers "end now". Render it with
 * `ExtensionRunningChangeDialog`.
 */
export function useRunningChange() {
  const phase = ref<'idle' | 'asking' | 'waiting'>('idle')
  const work = ref<RunningWork | null>(null)
  const name = ref('')
  let extension = ''
  /** Settles when the change in flight is over, for the repeats of "end now". */
  let inFlight: Promise<unknown> | null = null
  let ending = false
  let answer: ((value: RunningAnswer) => void) | null = null

  /** Runs `act` for `extensionId` after asking when needed; `done` is false when cancelled. */
  async function runAsync<T>(
    extensionId: string,
    extensionName: string,
    act: (running: RunningChoice | undefined) => Promise<T>,
  ): Promise<ChangeResult<T>> {
    extension = extensionId
    name.value = extensionName
    try {
      return await changeWithRunning<T>({
        readWork: () =>
          invoke<RunningWork>('extension_running_work', {
            extensionId,
          }),
        ask: (found) =>
          new Promise<RunningAnswer>((resolve) => {
            work.value = found
            phase.value = 'asking'
            answer = resolve
          }),
        act: (running) => {
          phase.value = running === 'wait' ? 'waiting' : 'idle'
          const change = act(running)
          inFlight = change
          return change
        },
      })
    } finally {
      phase.value = 'idle'
      work.value = null
      answer = null
      inFlight = null
    }
  }

  /** The user's choice in the question. */
  function choose(value: RunningAnswer) {
    answer?.(value)
    answer = null
  }

  /** "End now" while the change waits for the running calls. */
  async function endNowAsync() {
    if (!inFlight || ending) return
    const extensionId = extension
    ending = true
    try {
      await escalateUntilSettled(
        inFlight,
        () => invoke('extension_change_escalate', { extensionId }),
        ESCALATE_EVERY_MS,
      )
    } finally {
      ending = false
    }
  }

  return { phase, work, name, runAsync, choose, endNowAsync }
}

export type RunningChange = ReturnType<typeof useRunningChange>
