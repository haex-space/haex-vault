import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { defineStore } from 'pinia'
import type { BackgroundItem } from '@bindings/BackgroundItem'
import type { ActivityKind } from '@bindings/ActivityKind'
import {
  ActivityTracker,
  type ActivityEvent,
  type ActivityState,
} from '~/lib/extensions/backgroundActivity'

/**
 * What extensions have running without a frame (spec 110 FR-030, FR-031): the host's snapshot
 * (`extension_background_activity_list`) and its `extension-background-activity` events, reconciled
 * by `ActivityTracker`. The tab of an extension reads it to ask at its last frame's close, and the
 * settings list it so the user can end an item.
 */
export const useExtensionBackgroundActivityStore = defineStore(
  'extensionBackgroundActivity',
  () => {
    const tracker = new ActivityTracker()
    /** Bumped on every change, so what reads the tracker re-runs. */
    const version = ref(0)
    let unlisten: UnlistenFn | undefined
    let started: Promise<void> | undefined

    /** Listens first, then reads the snapshot: an event that arrives while it loads wins. */
    function startAsync(): Promise<void> {
      started ??= (async () => {
        unlisten = await listen<ActivityEvent>(
          'extension-background-activity',
          (event) => {
            tracker.apply(event.payload)
            version.value++
          },
        )
        tracker.beginLoad()
        try {
          tracker.finishLoad(
            await invoke<BackgroundItem[]>(
              'extension_background_activity_list',
            ),
          )
        } catch (error) {
          // No snapshot: events still arrive, and nothing is asked that was not seen.
          tracker.finishLoad([])
          console.error('[extensions] background activity not loaded', error)
        }
        version.value++
      })()
      return started
    }

    function stop(): void {
      unlisten?.()
      unlisten = undefined
      started = undefined
    }

    function stateOf(extensionId: string): ActivityState {
      void version.value
      return tracker.stateOf(extensionId)
    }

    function entries(): Array<[string, ActivityState]> {
      void version.value
      return tracker.entries()
    }

    /** Ends one item, all items of a kind, or all of the extension. */
    async function endAsync(
      extensionId: string,
      kind?: ActivityKind,
      id?: string,
    ): Promise<void> {
      await invoke('extension_background_activity_end', {
        extensionId,
        kind: kind ?? null,
        id: id ?? null,
      })
    }

    return { version, startAsync, stop, stateOf, entries, endAsync }
  },
)
