import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import {
  changeWithRunning,
  type ChangeResult,
  type RunningAnswer,
  type RunningChoice,
  type RunningWork,
} from '~/lib/extensions/runningChange'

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
          return act(running)
        },
      })
    } finally {
      phase.value = 'idle'
      work.value = null
      answer = null
    }
  }

  /** The user's choice in the question. */
  function choose(value: RunningAnswer) {
    answer?.(value)
    answer = null
  }

  /** "End now" while the change waits for the running calls. */
  async function endNowAsync() {
    await invoke('extension_change_escalate', { extensionId: extension })
  }

  return { phase, work, name, runAsync, choose, endNowAsync }
}

export type RunningChange = ReturnType<typeof useRunningChange>
