<script setup lang="ts">
/**
 * "Allgemein → Meldungen" (spec 117 US1): every toast shown in this vault on this device, newest
 * first, also after a restart. New entries come in while the page is open: on the backend's event
 * the page reads from a cursor 30 seconds before its newest entry, page by page, and merges by
 * `(source, key)` (`contracts/commands.md`, "Order of a page").
 */
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type { MessageHistoryCursor } from '@bindings/MessageHistoryCursor'
import type { MessageHistoryEntry } from '@bindings/MessageHistoryEntry'
import type { MessageHistoryPage } from '@bindings/MessageHistoryPage'
import type { MessageHistoryQuery } from '@bindings/MessageHistoryQuery'
import {
  cursorOf,
  drainNewer,
  mergeEntries,
  refreshCursor,
} from '~/lib/messageHistoryList'

const EVENT_APPENDED = 'haex:message-history-appended'
const LOAD_ERROR_TOAST = 'message-history-load'
const PAGE = 50
const DRAIN_PAGE = 200

const { t } = useI18n()
const { errString } = useErrorString()

const entries = ref<MessageHistoryEntry[]>([])
const more = ref(false)
const loading = ref(true)

/** Counts full loads; a refresh or an older page that a full load overtook is dropped. */
let generation = 0
let refreshing = false
let refreshAgain = false
let disposed = false

function query(
  bound: Pick<MessageHistoryQuery, 'newerThan' | 'olderThan'>,
  limit: number,
): MessageHistoryQuery {
  return { kinds: [], sources: [], text: null, ...bound, limit }
}

async function readAsync(
  bound: Pick<MessageHistoryQuery, 'newerThan' | 'olderThan'>,
  limit = PAGE,
): Promise<MessageHistoryPage> {
  return invoke<MessageHistoryPage>('message_history_list', {
    query: query(bound, limit),
  })
}

function failed(error: unknown) {
  toast.error(errString(error), { id: LOAD_ERROR_TOAST })
}

async function loadNewestAsync() {
  const current = ++generation
  try {
    const page = await readAsync({ newerThan: null, olderThan: null })
    if (disposed || current !== generation) return
    entries.value = page.entries
    more.value = page.more
  } catch (error) {
    if (!disposed && current === generation) failed(error)
  } finally {
    if (current === generation) loading.value = false
  }
}

async function loadOlderAsync() {
  const oldest = entries.value.at(-1)
  if (!oldest) return
  const current = generation
  try {
    const page = await readAsync({
      newerThan: null,
      olderThan: cursorOf(oldest),
    })
    if (disposed || current !== generation) return
    entries.value = mergeEntries(entries.value, page.entries)
    more.value = page.more
  } catch (error) {
    if (!disposed && current === generation) failed(error)
  }
}

/** Reads what came after the newest entry (with the overlap) and merges it; one at a time. */
async function refreshAsync() {
  if (refreshing) {
    refreshAgain = true
    return
  }
  refreshing = true
  try {
    do {
      refreshAgain = false
      const newest = entries.value[0]
      if (!newest) {
        await loadNewestAsync()
        continue
      }
      const current = generation
      const found = await drainNewer(
        (cursor: MessageHistoryCursor) =>
          readAsync({ newerThan: cursor, olderThan: null }, DRAIN_PAGE),
        refreshCursor(newest),
      )
      if (disposed || current !== generation) continue
      if (found === null) await loadNewestAsync()
      else entries.value = mergeEntries(entries.value, found)
    } while (refreshAgain && !disposed)
  } catch (error) {
    if (!disposed) failed(error)
  } finally {
    refreshing = false
  }
}

let unlisten: UnlistenFn | null = null

onMounted(async () => {
  const stop = await listen(EVENT_APPENDED, () => {
    void refreshAsync()
  }).catch(() => null)
  if (disposed) stop?.()
  else unlisten = stop
  await loadNewestAsync()
})

onBeforeUnmount(() => {
  disposed = true
  unlisten?.()
})
</script>

<template>
  <SettingsGroup
    :label="t('settings.messageHistory.title')"
    data-testid="message-history"
  >
    <li v-if="loading" class="px-4 py-3 text-sm text-muted-foreground">
      {{ t('settings.messageHistory.loading') }}
    </li>
    <li
      v-else-if="entries.length === 0"
      class="px-4 py-3 text-sm text-muted-foreground"
      data-testid="message-history-empty"
    >
      {{ t('settings.messageHistory.empty') }}
    </li>
    <SettingsLogEntry
      v-for="entry in entries"
      :key="`${entry.source}:${entry.key}`"
      :kind="entry.kind"
      :level-label="t(`settings.messageHistory.kinds.${entry.kind}`)"
      :at="entry.at"
      :origin="entry.origin"
      :title="entry.title"
      :text="entry.text"
      :repeats="entry.repeats"
      :data-kind="entry.kind"
      data-testid="message-history-entry"
    />
    <li v-if="more && !loading" class="px-4 py-3">
      <UiButton
        size="sm"
        variant="outline"
        data-testid="message-history-older"
        @click="loadOlderAsync"
      >
        {{ t('settings.messageHistory.older') }}
      </UiButton>
    </li>
  </SettingsGroup>
</template>
