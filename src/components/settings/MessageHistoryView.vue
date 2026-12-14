<script setup lang="ts">
/**
 * "Allgemein → Meldungen" (spec 117 US1–US3, US5): every toast shown in this vault on this device, the
 * lines of the diagnostic log and the entries of the extension logs, newest first, also after a
 * restart; an entry opens with what happened around it. The filters apply in the backend, to the
 * whole history; changing one reads the list anew. New entries come in while the page is open: on the backend's event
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
import type { MessageHistoryReach } from '@bindings/MessageHistoryReach'
import type { DiagnosticLogStatus } from '@bindings/DiagnosticLogStatus'
import { MESSAGE_HISTORY_CLEARED_EVENT } from '~/lib/messageHistory'
import {
  cursorOf,
  drainNewer,
  mergeEntries,
  refreshCursor,
} from '~/lib/messageHistoryList'

const EVENT_APPENDED = 'haex:message-history-appended'
const EVENT_LOG_CHANGED = 'haex:diagnostic-log-changed'
const LOAD_ERROR_TOAST = 'message-history-load'
const LOG_ERROR_TOAST = 'message-history-log'
const PAGE = 50
const DRAIN_PAGE = 200

const { t } = useI18n()
const { errString } = useErrorString()
const filters = useMessageHistoryFiltersStore()

const entries = ref<MessageHistoryEntry[]>([])
const more = ref(false)
const loading = ref(true)
const reach = ref<MessageHistoryReach | null>(null)
const logLevel = ref<DiagnosticLogStatus['level'] | null>(null)
const opened = ref<MessageHistoryEntry | null>(null)
const sheetOpen = ref(false)
/** Whether the last page could read the log: the error toast comes once, at the change. */
let logReadable = true

/** Counts full loads; a refresh or an older page that a full load overtook is dropped. */
let generation = 0
let listRevision = 0
let hasInstalledPage = false
let readRequest = 0
let reachRequest = 0
let refreshing = false
let refreshAgain = false
let disposed = false

function query(
  bound: Pick<MessageHistoryQuery, 'newerThan' | 'olderThan'>,
  limit: number,
): MessageHistoryQuery {
  const text = filters.text.trim()
  return {
    kinds: [...filters.kinds],
    sources: [...filters.sources],
    text: text === '' ? null : text,
    ...bound,
    limit,
  }
}

async function readAsync(
  bound: Pick<MessageHistoryQuery, 'newerThan' | 'olderThan'>,
  limit = PAGE,
): Promise<MessageHistoryPage> {
  const current = ++readRequest
  const page = await invoke<MessageHistoryPage>('message_history_list', {
    query: query(bound, limit),
  })
  if (disposed || current !== readRequest) return page
  // The toast is kept itself and triggers a refresh, so it comes only at the change.
  if (!page.logReadable && logReadable) {
    toast.error(t('settings.messageHistory.logUnreadable'), {
      id: LOG_ERROR_TOAST,
    })
  }
  logReadable = page.logReadable
  return page
}

/** How far back each source reaches; a failure leaves the line out. */
async function loadReachAsync() {
  const current = ++reachRequest
  try {
    const found = await invoke<MessageHistoryReach>('message_history_reach')
    if (!disposed && current === reachRequest) reach.value = found
  } catch {
    // The list itself reports a closed vault.
  }
}

async function loadLogLevelAsync() {
  try {
    const status = await invoke<DiagnosticLogStatus>('diagnostic_log_get')
    if (!disposed) logLevel.value = status.level
  } catch {
    // Without a status the hint stays away.
  }
}

const reachLines = computed(() => {
  const found = reach.value
  if (!found) return []
  return (['toasts', 'log', 'extensions'] as const).map((source) => ({
    source,
    label: t(`settings.messageHistory.reach.${source}`),
    since:
      found[source] === null
        ? t('settings.messageHistory.reach.none')
        : new Date(found[source]).toLocaleString(),
  }))
})

/** After "Verlauf leeren": the list and the reach read anew. */
function afterClear(didClear: boolean) {
  if (didClear) window.dispatchEvent(new Event(MESSAGE_HISTORY_CLEARED_EVENT))
  void loadNewestAsync(true)
  void loadReachAsync()
}

function openEntry(entry: MessageHistoryEntry) {
  opened.value = entry
  sheetOpen.value = true
}

function failed(error: unknown) {
  toast.error(errString(error), { id: LOAD_ERROR_TOAST })
}

async function loadNewestAsync(resetPagination = false) {
  const current = ++generation
  if (resetPagination) {
    listRevision += 1
    hasInstalledPage = false
    entries.value = []
    more.value = false
    loading.value = true
  }
  const revision = listRevision
  try {
    const page = await readAsync({ newerThan: null, olderThan: null })
    if (disposed || current !== generation || revision !== listRevision) return
    entries.value = page.entries
    more.value = page.more
    hasInstalledPage = true
  } catch (error) {
    if (!disposed && current === generation && revision === listRevision)
      failed(error)
  } finally {
    if (current === generation) loading.value = false
  }
}

async function loadOlderAsync() {
  if (!hasInstalledPage || loading.value) return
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
        void loadReachAsync()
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
      else {
        listRevision += 1
        entries.value = mergeEntries(entries.value, found)
      }
      void loadReachAsync()
    } while (refreshAgain && !disposed)
  } catch (error) {
    if (!disposed) failed(error)
  } finally {
    refreshing = false
  }
}

// A changed filter reads the list anew; a page of the old filters still on its way is dropped.
watch(
  () => [filters.kinds, filters.sources, filters.text.trim()],
  () => {
    void loadNewestAsync(true)
  },
  { deep: true },
)

const unlisten: UnlistenFn[] = []

onMounted(async () => {
  const stops = await Promise.all([
    listen(EVENT_APPENDED, () => {
      void refreshAsync()
    }).catch(() => null),
    listen<DiagnosticLogStatus>(EVENT_LOG_CHANGED, (event) => {
      logLevel.value = event.payload.level
    }).catch(() => null),
  ])
  for (const stop of stops) {
    if (!stop) continue
    if (disposed) stop()
    else unlisten.push(stop)
  }
  void loadLogLevelAsync()
  void loadReachAsync()
  await loadNewestAsync()
})

onBeforeUnmount(() => {
  disposed = true
  for (const stop of unlisten) stop()
})
</script>

<template>
  <SettingsGroup v-if="logLevel === 'standard'">
    <SettingsRow
      to="/general/basic"
      icon="lucide:scroll-text"
      :title="t('settings.messageHistory.verbose.title')"
      :description="t('settings.messageHistory.verbose.description')"
      data-testid="message-history-verbose"
    />
  </SettingsGroup>
  <SettingsMessageHistoryFilters />
  <SettingsGroup
    :label="t('settings.messageHistory.title')"
    data-testid="message-history"
  >
    <li v-if="loading" class="px-4 py-3 text-sm text-muted-foreground">
      {{ t('settings.messageHistory.loading') }}
    </li>
    <li
      v-else-if="entries.length === 0 && filters.active"
      class="flex flex-wrap items-center justify-between gap-3 px-4 py-3 text-sm text-muted-foreground"
      data-testid="message-history-no-match"
    >
      <span>{{ t('settings.messageHistory.filters.noMatch') }}</span>
      <UiButton
        size="sm"
        variant="outline"
        data-testid="message-history-reset"
        @click="filters.reset()"
      >
        {{ t('settings.messageHistory.filters.reset') }}
      </UiButton>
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
      :data-source="entry.source"
      clickable
      data-testid="message-history-entry"
      @open="openEntry(entry)"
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
  <SettingsGroup
    v-if="reachLines.length"
    :label="t('settings.messageHistory.reach.title')"
    data-testid="message-history-reach"
  >
    <li
      v-for="line in reachLines"
      :key="line.source"
      class="flex justify-between gap-4 px-4 py-3 text-sm"
    >
      <span>{{ line.label }}</span>
      <span class="text-muted-foreground">{{ line.since }}</span>
    </li>
  </SettingsGroup>
  <SettingsGroup data-testid="message-history-clear-group">
    <SettingsRow
      :title="t('settings.messageHistory.clear.action')"
      :description="t('settings.messageHistory.clear.description')"
    >
      <SettingsMessageHistoryClear @cleared="afterClear" />
    </SettingsRow>
  </SettingsGroup>
  <SettingsMessageHistorySheet v-model:open="sheetOpen" :entry="opened" />
</template>
