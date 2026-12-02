<script setup lang="ts">
/**
 * One panel of the file browser (spec 044 US1, spec 062): the open folder of one place with its
 * search, its entries, its viewer and its dialogs. What the frame owns (the tab location, the
 * sources, the sidebar) comes through the panel context (`composables/useFilesSplit.ts`); the panel
 * never writes the location itself. Managing files (US3) lives in `composables/useFilesManage.ts`.
 */
import type { Drive } from '@bindings/Drive'
import type { DriveOpened } from '@bindings/DriveOpened'
import type { Entry } from '@bindings/Entry'
import type { SourceRef } from '@bindings/SourceRef'
import { toast } from 'vue-sonner'
import type { PickedFolder } from '~/components/files/FolderPicker.vue'
import type { FolderKeys } from '~/composables/useFilesKeyboard'
import { useFilesPanel } from '~/composables/useFilesSplit'
import {
  admits,
  type FilesFilter,
  formatFilter,
  isFiltering,
  parseFilter,
} from '~/lib/files/filters'
import { sameSource } from '~/lib/files/clipboard'
import { shownNameKey } from '~/lib/files/encrypted'
import { isRemoteStorage } from '~/lib/files/registry'
import type { SplitSide } from '~/lib/files/split'
import { childPath, parentPath, visibleEntries } from '~/lib/files/state'
import { walletOpens } from '~/lib/files/walletOffer'
import { useSyncRulesStore } from '~/stores/syncRules'

const props = defineProps<{ side: SplitSide }>()

const { t } = useI18n()
const context = useFilesPanel(props.side)
const regionLabel = computed(() =>
  t(props.side === 'left' ? 'files.split.panelLeft' : 'files.split.panelRight'),
)
const prefs = useFilesPrefs()
const panelView = useFilesPanelView(context)

const place = context.place
// The same source stays the same object: a new place (a query changed, or the panel became the
// active one) must not load the folder and start its watch again.
const source = computed((previous?: SourceRef): SourceRef =>
  previous && sameSource(previous, place.value.source)
    ? previous
    : place.value.source,
)
const path = computed(() => place.value.path)
/** The panel shows the sync rules of this device instead of the folder (spec 061) ... */
const syncRules = computed(() => !!place.value.sr)
/** ... or the list of the vault's own file shares (spec 071). */
const sharesList = computed(() => !!place.value.sh && !syncRules.value)
/** A list stands in for the folder: no search, no folder content. */
const listView = computed(() => syncRules.value || sharesList.value)
const title = computed(() =>
  syncRules.value
    ? t('files.sidebar.syncRules')
    : sharesList.value
      ? t('files.sidebar.myShares')
      : undefined,
)

useFilesPanelStart(context, source, path)

const folder = useFilesFolder(source, path)
// A folder on a drive that is plugged in but not open waits for it (spec 064 FR-025); any other
// vanished folder of this device moves the panel up to one that exists (R10).
const {
  notice: driveNotice,
  open: openOnDrive,
  claimAsync,
} = useFilesDriveRestore(context, folder.error, () => folder.reload())
useFilesNearestFolder(context, source, path, folder.error, claimAsync)
/** The drive of the notice waiting for its password; the dialog stays once the notice is gone. */
const unlocking = ref<{
  drive: Drive
  answer: Extract<DriveOpened, { kind: 'needsPassword' }>
} | null>(null)
const unlockOpen = computed({
  get: () => unlocking.value !== null,
  set: (open: boolean) => {
    if (!open) unlocking.value = null
  },
})

function onNeedsPassword(
  answer: Extract<DriveOpened, { kind: 'needsPassword' }>,
) {
  const drive = driveNotice.value
  if (drive) unlocking.value = { drive, answer }
}
// Shares (spec 056 US2).
const { sharing, sharingEntry, receivedShare, readOnlySource, share } =
  useFilesTabShares({ state: context.sources }, source)
// A sync rule from the context menu (spec 073): the dialog of this panel opens with the folder or file
// of the menu as its source; the browser stays where it is.
const syncRuleOpen = ref(false)
const syncRuleStart = ref<PickedFolder | null>(null)
const syncRuleFocusPath = ref<string | null>(null)
const syncRulesStore = useSyncRulesStore()
function onFolderContext(entry: Entry | null) {
  syncRuleFocusPath.value = entry?.path ?? null
  onContext(entry)
}
function startSyncRule(picked: PickedFolder) {
  syncRuleStart.value = picked
  syncRuleOpen.value = true
}
function syncRuleSaved(name: string) {
  toast.success(t('files.syncRules.createdFromMenu', { name }))
  void syncRulesStore.loadAsync()
}
// Android: "Zugriff auf alle Dateien" (FR-039); a grant in the settings loads the device at once.
const allAccess = useFilesAllAccess(() => {
  context.reloadSources()
  void folder.reload()
})
// --- Search and filter (US4): both live in the tab's location ---

const searchQuery = computed(() => place.value.q ?? '')
const filter = computed(() =>
  parseFilter({ t: place.value.t, s: place.value.s, d: place.value.d }),
)
const search = useFilesSearch(
  source,
  path,
  searchQuery,
  filter,
  prefs.showHidden,
)

function onSearch(query: string) {
  context.setQuery({ q: query.trim() || null })
}

function onFilter(next: FilesFilter) {
  context.setQuery(formatFilter(next))
}

const shown = computed(() => {
  const visible = visibleEntries(
    folder.entries.value,
    panelView.sort.value,
    prefs.showHidden.value,
  )
  if (!isFiltering(filter.value)) return visible
  const now = Date.now()
  return visible.filter((entry) => admits(entry, filter.value, now))
})

/** Opens a folder, with the filter kept and the search ended. */
function go(target: string, open?: string) {
  const { t: types, s: size, d: date, vw, so } = place.value
  context.go({
    source: source.value,
    path: target,
    open,
    t: types,
    s: size,
    d: date,
    vw,
    so,
  })
}

/** A search hit: a folder opens, a file opens in its folder's viewer. */
function openHit(entry: Entry) {
  if (entry.kind === 'dir') {
    go(entry.path)
    return
  }
  const parent = parentPath(entry.path)
  if (parent) go(parent, entry.name)
}

function goUp() {
  const parent = path.value ? parentPath(path.value) : null
  if (parent) go(parent)
}

// --- Managing files (US3) ---

const {
  selection,
  selecting,
  clearSelection,
  folderLock,
  readOnly,
  folderForeign,
  canPaste,
  menuEntries,
  walletOffered,
  canEncrypt,
  dimmed,
  onPress,
  onBand,
  onContext,
  runMenu,
  runBar,
  runKey,
  onDrop,
  importDropped,
  naming,
  renaming,
  namingEncrypted,
  namingFile,
  noticing,
  ackNotice,
  deleting,
  pendingDelete,
  pendingForeign,
  deleteNow,
  openNoticing,
  openWithApps,
  openWithOpen,
  openWithAsync,
  openSystemAsync,
  confirmOpenAsync,
  placeAsync,
  otherReadOnly,
} = useFilesManage({
  source,
  path,
  shown,
  tabId: context.tabId,
  reload: () => folder.reload(),
  activate,
  readOnlySource,
  share,
  split: context.split,
  pins: useFilesPinCommands(source, context.sources),
  syncRule: startSyncRule,
  wallet: (entries) => void addToWalletAsync(entries),
  otherTarget: () => context.other()?.target() ?? null,
  toOther: (op, entries) => void toOtherAsync(op, entries),
  dropped: (payload, op) => droppedFromOther(payload, op),
})

// --- The other panel (spec 062) ---

const { toOtherAsync, droppedFromOther } = useFilesOtherPanel({
  source,
  path,
  other: context.other,
  placeAsync,
  clearSelection: () => clearSelection(),
})

const { addAsync: addToWalletAsync } = useFilesWallet(source)

function activate(entry: Entry) {
  if (entry.kind === 'dir') {
    if (!entry.noAccess) go(entry.path)
    return
  }
  // A pass file has no viewer: opening it adds it to Wallet (spec 092 FR-045).
  if (walletOpens(entry)) {
    void addToWalletAsync([entry])
    return
  }
  context.setQuery({ open: entry.name }, { push: true })
}

/** The file in the viewer: its entry once the folder is listed, until then only name and path (a
 * restored tab opens the file before its folder arrives). */
const openEntry = computed(
  (): (Pick<Entry, 'name' | 'path'> & Partial<Entry>) | null => {
    const name = place.value.open
    if (!name || !path.value) return null
    return (
      folder.entries.value.find((entry) => entry.name === name) ?? {
        name,
        path: childPath(path.value, name),
      }
    )
  },
)

function closeViewer() {
  context.setQuery({ open: null })
}

function showSibling(entry: Entry) {
  context.setQuery({ open: entry.name })
}

const root = useTemplateRef<HTMLElement>('root')
const folderView = useTemplateRef<FolderKeys>('folderView')

// --- Keyboard (FR-017b) ---

const { onKeydown } = useFilesKeyboard({
  root,
  folderView,
  shown,
  selection,
  grid: computed(() => panelView.view.value === 'grid'),
  nameOf: (entry) => {
    const key = shownNameKey(entry)
    return key ? t(key) : entry.name
  },
  runKey,
  clearSelection,
  split: context.split,
  switchPanel: context.switchPanel,
  up: goUp,
  reload: () => void folder.reload(),
  toggleHidden: () => prefs.setShowHidden(!prefs.showHidden.value),
})

/** The last entry the keyboard or the pointer reached, else the first. */
function focus() {
  // The anchor may be an entry of a folder this panel has left: then the first entry, or the empty
  // list itself, takes the focus.
  const anchor = selection.value.anchor
  const entry =
    shown.value.find((candidate) => candidate.path === anchor)?.path ??
    shown.value[0]?.path
  if (entry) void folderView.value?.focusEntry(entry)
  else folderView.value?.focus()
}

/**
 * Waits until the closed dialog is gone from the page. Reka puts the focus back where it was when
 * the dialog opened only after the dialog's leave animation, in a timeout of its own, so a focus
 * set earlier is taken away again (the empty area's menu left the focus on the row of the step
 * before). The wait is bounded: another dialog that stays open must not hold it forever.
 */
async function dialogGone() {
  await nextTick()
  for (let waited = 0; waited < 1500; waited += 25) {
    if (!document.querySelector('[role="dialog"], [role="alertdialog"]')) break
    await new Promise((resolve) => setTimeout(resolve, 25))
  }
  await new Promise((resolve) => setTimeout(resolve, 0))
}

// Return to the menu's row (which need not be the selection anchor), or its empty area.
watch(syncRuleOpen, async (isOpen) => {
  if (isOpen) return
  await dialogGone()
  if (syncRuleOpen.value) return
  if (
    syncRuleFocusPath.value &&
    shown.value.some((entry) => entry.path === syncRuleFocusPath.value)
  )
    void folderView.value?.focusEntry(syncRuleFocusPath.value)
  else folderView.value?.focus()
})

const unregister = context.register({
  side: props.side,
  target: () => ({
    source: source.value,
    path: path.value,
    lock: folderLock.value,
  }),
  reload: () => folder.reload(),
  clearSelection: () => clearSelection(),
  focus,
  keydown: onKeydown,
})
onBeforeUnmount(unregister)

// --- Storages (US5) ---

const storageId = computed(() =>
  source.value.kind === 'storage' ? source.value.storageId : null,
)
const storageName = computed(
  () =>
    context.sources.value?.storages.find(
      (storage) => storage.id === storageId.value,
    )?.name ??
    context.sources.value?.devices.find(
      (device) => device.id === storageId.value,
    )?.name ??
    receivedShare.value?.name ??
    undefined,
)

// One panel: its bar is in the window's header (spec 090 US4).
useFilesPanelHeader({
  context,
  panelView,
  path,
  title,
  storageName,
  readOnly,
  canEncrypt,
  go,
  goUp,
  reload: () => folder.reload(),
  runMenu,
})

/** A storage's credentials or host key failed: its settings can fix them (spec 038, 050). Another
 * own device has no storage settings. */
const settingsLink = computed(
  () =>
    storageId.value !== null &&
    !isRemoteStorage(storageId.value) &&
    (folder.error.value?.code === 'credentials' ||
      folder.error.value?.code === 'noAccess' ||
      folder.error.value?.code === 'hostKey'),
)

// A storage is not watched: it loads again when its tab comes to the front.
watch(context.tabActive, (active) => {
  if (active && storageId.value !== null) void folder.reload(true)
})
</script>

<template>
  <div
    ref="root"
    class="relative flex min-h-0 min-w-0 flex-1 flex-col"
    :role="context.split.value ? 'region' : undefined"
    :aria-label="context.split.value ? regionLabel : undefined"
    :data-files-panel="side"
    :data-active="context.active.value"
    @keydown="onKeydown"
    @pointerdown.capture="context.activate()"
    @focusin="context.activate()"
  >
    <!-- The frame of the active panel lies over the content: as the root's own ring it would be
         covered by the selected rows and the action bar. -->
    <div
      v-if="context.split.value"
      :class="[
        'pointer-events-none absolute inset-0 z-10 rounded-md ring-2 ring-inset',
        context.active.value ? 'ring-primary' : 'ring-transparent',
      ]"
      data-testid="files-panel-frame"
      aria-hidden="true"
    />
    <!-- One panel: its bar is in the window's header (spec 090). Two: each has its own in its header,
         the active one in the text colour. -->
    <div
      v-if="context.split.value"
      :class="[
        'flex h-11 shrink-0 items-center px-2',
        !context.active.value && 'text-muted-foreground',
      ]"
    >
      <FilesPanelBar
        :path="path"
        :title="title"
        :root-label="storageName"
        :can-go-up="!!path && parentPath(path) !== null"
        :can-go-back="context.canGoBack.value"
        :can-go-forward="context.canGoForward.value"
        :view="panelView.view.value"
        :sort="panelView.sort.value"
        :show-hidden="prefs.showHidden.value"
        :can-create="!readOnly && !!path"
        :can-create-encrypted="canEncrypt && !readOnly"
        @go="go"
        @up="goUp"
        @reload="folder.reload()"
        @back="context.back()"
        @forward="context.forward()"
        @view="panelView.setView"
        @sort="panelView.setSort"
        @hidden="prefs.setShowHidden"
        @create="runMenu"
      />
    </div>
    <FilesSearchBar
      v-if="!listView"
      :query="searchQuery"
      :filter="filter"
      @search="onSearch"
      @filter="onFilter"
    />
    <main
      class="relative flex min-h-0 min-w-0 flex-1 flex-col"
      data-testid="files-main"
    >
      <FilesForeignHint
        v-if="folderForeign > 0 && !searchQuery && !listView"
        :count="folderForeign"
      />
      <FilesSyncRulesList
        v-if="syncRules"
        class="flex-1"
        :sources="context.sources.value"
      />
      <FilesSharesList
        v-else-if="sharesList"
        class="flex-1"
        :contacts="context.sources.value?.contacts ?? []"
      />
      <FilesAllFilesAccess
        v-else-if="
          source.kind === 'device' && allAccess.granted.value === false
        "
        class="flex-1"
        @request="allAccess.requestAsync()"
      />
      <FilesDriveNotice
        v-else-if="driveNotice"
        class="flex-1"
        :drive="driveNotice"
        @opened="openOnDrive"
        @needs-password="onNeedsPassword"
      />
      <FilesSearchResults
        v-else-if="searchQuery && path"
        class="flex-1"
        :source="source"
        :root="path"
        :hits="search.hits.value"
        :running="search.running.value"
        :truncated="search.truncated.value"
        :dirs="search.dirs.value"
        :error="search.error.value"
        @open="openHit"
        @reveal="go"
      />
      <FilesDropTarget
        v-else
        class="flex-1"
        :disabled="readOnly || !path"
        @drop="importDropped"
      >
        <FilesMenu :entries="menuEntries" @run="runMenu">
          <FilesFolderView
            ref="folderView"
            :source="source"
            :entries="shown"
            :loading="folder.loading.value"
            :error="folder.error.value"
            :view="panelView.view.value"
            :folder="path ?? ''"
            :selected="selection.paths"
            :selection-anchor="selection.anchor"
            :dimmed="dimmed"
            :settings-link="settingsLink"
            :takes-focus="context.active.value"
            :droppable="!readOnly"
            @press="onPress"
            @band="onBand"
            @open="activate"
            @clear="clearSelection()"
            @context="onFolderContext"
            @drop="onDrop"
            @settings="context.openStorageSettings"
          />
        </FilesMenu>
      </FilesDropTarget>
      <!-- Below the list: appearing above it would move the rows between the two clicks of a
           double click. -->
      <FilesActionBar
        v-if="selecting || canPaste"
        :selected="selection.paths.length"
        :can-paste="canPaste"
        :read-only="readOnly"
        :split="context.split.value"
        :read-only-target="otherReadOnly"
        :wallet="walletOffered"
        @run="runBar"
        @clear="clearSelection()"
      />
    </main>
    <!-- The viewer covers the panel area of the frame, not only this panel. -->
    <Teleport
      v-if="openEntry && context.active.value && context.viewerHost.value"
      defer
      :to="context.viewerHost.value"
    >
      <FilesViewer
        :source="source"
        :entry="openEntry"
        :siblings="shown"
        @close="closeViewer"
        @show="showSibling"
        @open-system="openSystemAsync"
      />
    </Teleport>
    <FilesNameDialog
      v-model:open="naming"
      :source="source"
      :folder="path ?? ''"
      :entry="renaming"
      :encrypted="namingEncrypted"
      :file="namingFile"
      @done="folder.reload()"
    />
    <FilesSyncRuleDialog
      v-model:open="syncRuleOpen"
      :sources="context.sources.value"
      :initial-source="syncRuleStart"
      @saved="syncRuleSaved"
    />
    <FilesShareDialog
      v-model:open="sharing"
      :entry="sharingEntry"
      :source="source"
      :contacts="context.sources.value?.contacts ?? []"
    />
    <FilesDriveUnlockDialog
      v-model:open="unlockOpen"
      :drive="unlocking?.drive ?? null"
      :reason="unlocking?.answer.reason ?? 'none'"
      :message="unlocking?.answer.message ?? null"
      :matches="unlocking?.answer.candidates ?? []"
      @opened="openOnDrive"
    />
    <FilesEncryptedNotice v-model:open="noticing" @confirm="ackNotice" />
    <FilesOpenSystemNotice
      v-model:open="openNoticing"
      @confirm="confirmOpenAsync"
    />
    <FilesOpenWithDialog
      v-model:open="openWithOpen"
      :apps="openWithApps"
      @select="openWithAsync"
    />
    <FilesDeleteDialog
      v-model:open="deleting"
      :count="pendingDelete.length"
      :foreign="pendingForeign"
      @confirm="deleteNow"
    />
  </div>
</template>
