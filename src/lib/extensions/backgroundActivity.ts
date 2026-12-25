// What an extension has running without a frame looking (spec 110 FR-030, FR-031, research R15):
// the activity the host reports, the question a tab asks when its last frame closes, and how that
// question combines with the one an extension's own unsaved changes raise. Pure:
// `composables/useExtensionFrame.ts` and `stores/extensionBackgroundActivity.ts` use it,
// `scripts/check-extensions-background.ts` tests it.
import type { Activity } from '@bindings/Activity'
import type { BackgroundItem } from '@bindings/BackgroundItem'
import type { ActivityKind } from '@bindings/ActivityKind'
import type { CloseGuardResult } from '../wm/types.ts'

export type { ActivityKind }
export type ActivityItem = Activity

/** `extension-background-activity`: an extension's items after a change, and whether it has a backend. */
export type ActivityEvent = {
  extensionId: string
  hasBackend: boolean
  items: ActivityItem[]
}

export type ActivityState = { hasBackend: boolean; items: ActivityItem[] }

const NONE: ActivityState = { hasBackend: false, items: [] }

/**
 * The activity of every extension as the host last said it. The listener is registered first, then
 * `beginLoad` is called, then the snapshot is read and handed to `finishLoad`: an event received
 * since `beginLoad` is newer than the snapshot and wins for its extension, so a start before the
 * listener existed is in the snapshot and a change during the load is never overwritten by it.
 */
export class ActivityTracker {
  private states = new Map<string, ActivityState>()
  private seenSinceLoad = new Set<string>()
  private loading = false

  beginLoad(): void {
    this.loading = true
    this.seenSinceLoad.clear()
  }

  apply(event: ActivityEvent): void {
    this.states.set(event.extensionId, {
      hasBackend: event.hasBackend,
      items: event.items,
    })
    if (this.loading) this.seenSinceLoad.add(event.extensionId)
  }

  finishLoad(snapshot: BackgroundItem[]): void {
    const fresh = new Map<string, ActivityState>()
    for (const entry of snapshot) {
      const state = fresh.get(entry.extensionId) ?? {
        hasBackend: entry.hasBackend,
        items: [],
      }
      state.items.push({
        kind: entry.kind,
        id: entry.id,
        startedAt: entry.startedAt,
        keepable: entry.keepable,
      })
      fresh.set(entry.extensionId, state)
    }
    // An extension the snapshot does not list has nothing running, unless an event says otherwise.
    for (const id of this.states.keys()) {
      if (!this.seenSinceLoad.has(id) && !fresh.has(id))
        fresh.set(id, {
          hasBackend: this.states.get(id)!.hasBackend,
          items: [],
        })
    }
    for (const id of this.seenSinceLoad) {
      const kept = this.states.get(id)
      if (kept) fresh.set(id, kept)
    }
    this.states = fresh
    this.seenSinceLoad.clear()
    this.loading = false
  }

  stateOf(extensionId: string): ActivityState {
    return this.states.get(extensionId) ?? NONE
  }

  /** Every extension that has something running now. */
  entries(): Array<[string, ActivityState]> {
    return [...this.states.entries()].filter(
      ([, state]) => state.items.length > 0,
    )
  }
}

/** The items the user may keep when the last frame closes. */
export function keepableItems(state: ActivityState): ActivityItem[] {
  return state.items.filter((item) => item.keepable)
}

/** Whether closing the last frame of this extension asks: it has a backend and something to keep. */
export function asksAtClose(state: ActivityState): boolean {
  return state.hasBackend && keepableItems(state).length > 0
}

/** How many of each kind, in a stable order. */
export function countByKind(items: ActivityItem[]): Map<ActivityKind, number> {
  const counts = new Map<ActivityKind, number>()
  for (const item of items)
    counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1)
  return new Map([...counts.entries()].sort(([a], [b]) => a.localeCompare(b)))
}

/** The items by kind, kinds in the order of `countByKind`, the longest running first in each. */
export function groupByKind(
  items: ActivityItem[],
): Array<{ kind: ActivityKind; items: ActivityItem[] }> {
  return [...countByKind(items).keys()].map((kind) => ({
    kind,
    items: items
      .filter((item) => item.kind === kind)
      .sort((a, b) => a.startedAt - b.startedAt || a.id.localeCompare(b.id)),
  }))
}

export type CloseQuestionOptions = {
  state: ActivityState
  /** The extension's own unsaved-changes guard is active (the `closeGuard` effect). */
  unsaved: boolean
  /** No frame of the extension stays open after this close. Only the last frame's close ends or
   * keeps what runs, so another one's close asks nothing about it. */
  lastFrame: boolean
  name: string
  /** The words for `count` items of `kind` ("2 file watches"). */
  describeKind: (kind: ActivityKind, count: number) => string
  /** The user's answer: keep the activity running, or end it. Called before the tab closes. */
  choose: (keep: boolean) => void
}

/**
 * The one guard a tab holds: the question about what keeps running, the extension's unsaved-changes
 * warning, both in one dialog, or none. A guard without a question has no `choices`, as before.
 */
export function closeGuardResult(
  options: CloseQuestionOptions,
): CloseGuardResult | null {
  const asks = options.lastFrame && asksAtClose(options.state)
  if (!asks && !options.unsaved) return null
  if (!asks)
    return {
      reasonKey: 'extensions.frame.closeGuard',
      confirmAsync: async () => {},
    }
  const kept = keepableItems(options.state)
  const kinds = [...countByKind(kept)]
    .map(([kind, count]) => options.describeKind(kind, count))
    .join(', ')
  return {
    reasonKey: options.unsaved
      ? 'extensions.frame.keepQuestionUnsaved'
      : 'extensions.frame.keepQuestion',
    params: { name: options.name, count: kept.length, kinds },
    choices: [
      {
        id: 'end',
        labelKey: 'extensions.frame.keepEnd',
        select: () => options.choose(false),
      },
      {
        id: 'keep',
        labelKey: 'extensions.frame.keepKeep',
        select: () => options.choose(true),
      },
    ],
    confirmAsync: async () => {},
  }
}
