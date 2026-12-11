<script setup lang="ts">
/**
 * The open folder as list or grid (spec 044 FR-003, FR-008): both scroll virtually, so a folder
 * with 50 000 entries mounts only the rows on screen. Empty and error states replace the list, a
 * folder that takes a moment to load shows the loader over it (`FilesLoader`); a folder the system
 * denies shows why. A press reports the entry with the keys held (the frame decides between opening
 * and selecting, `lib/files/clipboard.ts`); a double click, Enter or Space opens it, a click on the
 * empty area clears the selection. Dragging with the mouse from the empty area pulls up a band that
 * selects the entries it touches (Ctrl, Cmd or Shift add to the selection). Entries drag onto a
 * folder row or the open folder (FR-018); with Alt held at the start the device's files also drag out to
 * other programs (Linux, `useFilesDrag.ts`). The keyboard moves the focus through the entries (`focusEntry`, FR-017b), and a new folder takes the
 * focus unless a text field has it.
 */
import type { Entry } from '@bindings/Entry'
import type { FilesError } from '@bindings/FilesError'
import type { SourceRef } from '@bindings/SourceRef'
import type { FilesView } from '~/composables/useFilesPrefs'
import type {
  CellGrid,
  ClickKeys,
  DragPayload,
  Selection,
} from '~/lib/files/clipboard'
import { shownNameKey } from '~/lib/files/encrypted'
import { isEditableTarget } from '~/lib/wm/keybindings'
import { formatFileSize } from '~/lib/passwords/format'

const props = withDefaults(
  defineProps<{
    source: SourceRef
    entries: Entry[]
    loading: boolean
    error: FilesError | null
    view: FilesView
    /** The open folder, where a drop on the empty area goes. */
    folder: string
    /** Selected paths. */
    selected: readonly string[]
    /** The path from which the next range selection starts. */
    selectionAnchor: string | null
    /** Paths cut to haex-vault's clipboard, shown faded. */
    dimmed: readonly string[]
    /** An error of a storage's credentials offers its settings (US5). */
    settingsLink?: boolean
    /** The list may take the focus by itself after a folder opened: not in the panel that is not the
     * active one (spec 062 R4). */
    takesFocus?: boolean
    /** The folder takes in what is dragged onto it: not haex-vault's own place nor a share read only
     * (spec 062 FR-016). */
    droppable?: boolean
  }>(),
  { takesFocus: true, droppable: true },
)

const emit = defineEmits<{
  press: [entry: Entry, keys: ClickKeys]
  /** A band dragged over the entries sets the selection. */
  band: [selection: Selection]
  open: [entry: Entry]
  clear: []
  /** The context menu opens over an entry, or over the empty area (`null`). */
  context: [entry: Entry | null]
  settings: []
  drop: [
    payload: DragPayload,
    target: string,
    keys: { ctrl: boolean; alt: boolean },
  ]
}>()

const { t, locale } = useI18n()

/** The name as shown: unreadable encrypted entries get a word instead of their random id. */
function shownName(entry: Entry): string {
  const key = shownNameKey(entry)
  return key ? t(key) : entry.name
}

const container = useTemplateRef<HTMLElement>('container')
const {
  TILE_WIDTH,
  TILE_HEIGHT,
  stacked,
  rowHeight,
  columns,
  list,
  containerProps,
  wrapperProps,
  scrollToTop,
} = useFilesListLayout({
  container,
  view: () => props.view,
  entries: () => props.entries,
})

// Rows keep their elements while the list scrolls: a slot shows the next entry instead of a new row
// being built for it, which a jump through a large folder would do for every row on screen
// (FR-008). A focused row whose slot now shows another entry hands the focus to the list, so Enter
// never opens what the user did not focus and the keys still act here (FR-017b); so does a focused
// row that is gone (deleted, or scrolled away).
let focusedPath: string | null = null

function onFocusin(event: FocusEvent) {
  focusedPath =
    (event.target as HTMLElement | null)
      ?.closest('[data-path]')
      ?.getAttribute('data-path') ?? null
}

watch(
  list,
  () => {
    const active = document.activeElement
    const moved =
      active instanceof HTMLElement &&
      container.value?.contains(active) &&
      active !== container.value &&
      active.closest('[data-path]')?.getAttribute('data-path') !== focusedPath
    const lost = focusedPath !== null && (!active || active === document.body)
    if (moved || lost) {
      focusedPath = null
      container.value?.focus({ preventScroll: true })
    }
  },
  { flush: 'post' },
)

// A new folder starts at the top. Not on every new list: the watch and the focus load the same
// folder again, and that keeps where the user scrolled to.
watch(
  () => `${JSON.stringify(props.source)}|${props.folder}`,
  () => {
    scrollToTop()
    void nextTick(takeFocus)
  },
)
onMounted(takeFocus)

/** Gives the list the focus after a folder opened, so the keys act there (FR-017b): unless a text
 * field or a place outside the file browser has it. */
function takeFocus() {
  if (!props.takesFocus) return
  const active = document.activeElement
  const frame = container.value?.closest('[data-files-app]')
  const lost = !active || active === document.body
  if (!lost && (!frame?.contains(active) || isEditableTarget(active))) return
  if (container.value?.contains(active)) return
  focus()
}

/** Gives the empty list the focus too, so switching to an empty panel still has a keyboard target. */
function focus() {
  container.value?.focus({ preventScroll: true })
}

/** How many entries one row holds: 1 in the list. */
const rowLength = computed(() => (props.view === 'list' ? 1 : columns.value))

const rowElements = () =>
  container.value?.querySelectorAll<HTMLElement>('[data-path]') ?? []

/**
 * Moves the focus to the entry at `path` (FR-017b): scrolls its row into view first, as the virtual
 * list only builds the rows on screen, and focuses it once it is built.
 */
async function focusEntry(path: string) {
  const index = props.entries.findIndex((entry) => entry.path === path)
  if (index < 0) return
  const height = props.view === 'list' ? rowHeight.value : TILE_HEIGHT
  const top = Math.floor(index / rowLength.value) * height
  const scroller = containerProps.value.ref.value
  if (scroller) {
    if (top < scroller.scrollTop) scroller.scrollTop = top
    else if (top + height > scroller.scrollTop + scroller.clientHeight)
      scroller.scrollTop = top + height - scroller.clientHeight
  }
  // The virtual list builds the row after the scroll event: a few frames at most.
  for (let frame = 0; frame < 10; frame++) {
    await nextTick()
    const row = [...rowElements()].find(
      (element) => element.getAttribute('data-path') === path,
    )
    if (row) {
      focusedPath = path
      row.focus({ preventScroll: true })
      return
    }
    await new Promise((resolve) => requestAnimationFrame(resolve))
  }
}

defineExpose({ focusEntry, focus, rowLength })

// One format for every row: vue-i18n's `d()` with options builds a new `Intl.DateTimeFormat` on
// each call, and a scroll through a large folder mounts dozens of rows per frame (FR-008).
const dateFormat = computed(
  () =>
    new Intl.DateTimeFormat(locale.value, {
      dateStyle: 'medium',
      timeStyle: 'short',
    }),
)

function modified(entry: Entry): string {
  return entry.modifiedMs === null
    ? ''
    : dateFormat.value.format(entry.modifiedMs)
}

function size(entry: Entry): string {
  return entry.kind === 'dir' || entry.size === null
    ? ''
    : formatFileSize(entry.size)
}

/** The date and the size as one line under the name, for a row too narrow for their columns. */
function details(entry: Entry): string {
  return [modified(entry), size(entry)].filter(Boolean).join(' · ')
}

/** The last press came from a finger: a tap opens, and a double tap is no double click. */
let touch = false

function press(entry: Entry, event: MouseEvent) {
  // Enter and Space click a focused row without a pointer.
  if (event.detail === 0) {
    emit('open', entry)
    return
  }
  emit('press', entry, {
    toggle: event.ctrlKey || event.metaKey,
    range: event.shiftKey,
    touch,
  })
}

function onPointerdown(event: PointerEvent) {
  touch = event.pointerType === 'touch'
}

function open(entry: Entry) {
  if (!touch) emit('open', entry)
}

// --- Selecting with a band ---
// Pulled up from the empty area with the mouse (`useFilesBand`).

const cells = computed<CellGrid>(() =>
  props.view === 'list'
    ? { columns: 1, cellWidth: Infinity, cellHeight: rowHeight.value }
    : {
        columns: columns.value,
        cellWidth: TILE_WIDTH,
        cellHeight: TILE_HEIGHT,
      },
)

const { bandBox, onBandDown, onBandMove, onBandEnd, onBackgroundClick } =
  useFilesBand({
    scroller: () => containerProps.value.ref.value,
    cells: () => cells.value,
    entries: () => props.entries,
    selected: () => props.selected,
    selectionAnchor: () => props.selectionAnchor,
    band: (selection) => emit('band', selection),
    clear: () => emit('clear'),
  })

function onContextMenu(event: MouseEvent) {
  const row = (event.target as HTMLElement | null)?.closest('[data-path]')
  const path = row?.getAttribute('data-path')
  emit('context', props.entries.find((entry) => entry.path === path) ?? null)
}

function rowClass(entry: Entry): string[] {
  return [
    entry.hidden || props.dimmed.includes(entry.path) ? 'opacity-60' : '',
    props.selected.includes(entry.path) ? 'bg-primary/15' : '',
    dropOver.value === entry.path ? 'ring-2 ring-primary ring-inset' : '',
  ]
}

const { dropOver, onDragStart, onDragOver, onDrop } = useFilesDrag({
  source: () => props.source,
  folder: () => props.folder,
  entries: () => props.entries,
  selected: () => props.selected,
  droppable: () => props.droppable,
  drop: (payload, target, keys) => emit('drop', payload, target, keys),
})

const errorText = computed(() => {
  if (!props.error) return ''
  const key = `files.error.${props.error.code}`
  return t(key) === key ? props.error.message : t(key)
})
</script>

<template>
  <div
    ref="container"
    class="relative h-full min-h-0 outline-none"
    :class="dropOver === folder ? 'ring-2 ring-primary ring-inset' : ''"
    tabindex="-1"
    data-files-list
    @pointerdown="onPointerdown"
    @focusin="onFocusin"
    @contextmenu="onContextMenu"
    @dragover="onDragOver(null, $event)"
    @dragleave="dropOver = null"
    @drop="onDrop(null, $event)"
  >
    <div
      v-if="error"
      class="flex h-full flex-col items-center justify-center gap-2 p-6 text-center text-sm text-muted-foreground"
      data-testid="files-error"
    >
      <Icon name="lucide:circle-alert" class="size-8" />
      <p>{{ errorText }}</p>
      <UiButton
        v-if="settingsLink"
        variant="outline"
        size="sm"
        data-testid="files-storage-settings"
        @click="emit('settings')"
      >
        {{ t('files.storage.settings') }}
      </UiButton>
    </div>
    <div
      v-else-if="!loading && entries.length === 0"
      class="flex h-full items-center justify-center p-6 text-sm text-muted-foreground"
      data-testid="files-empty"
    >
      {{ t('files.empty') }}
    </div>
    <div
      v-else
      v-bind="containerProps"
      class="h-full overflow-y-auto select-none"
      role="list"
      :aria-busy="loading"
      data-testid="files-entries"
      @click="onBackgroundClick"
      @pointerdown="onBandDown"
      @pointermove="onBandMove"
      @pointerup="onBandEnd"
      @pointercancel="onBandEnd"
    >
      <div v-bind="wrapperProps">
        <template v-if="view === 'list'">
          <button
            v-for="({ data: [entry] }, slot) in list"
            :key="slot"
            type="button"
            role="listitem"
            class="flex w-full items-center gap-3 px-3 text-left text-sm hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
            :class="entry ? rowClass(entry) : ''"
            :style="{ height: `${rowHeight}px` }"
            :data-testid="`files-entry-${entry?.name}`"
            :data-path="entry?.path"
            :aria-selected="entry ? selected.includes(entry.path) : undefined"
            :draggable="!!entry"
            @click="entry && press(entry, $event)"
            @dblclick="entry && open(entry)"
            @dragstart="entry && onDragStart(entry, $event)"
            @dragover="entry && onDragOver(entry, $event)"
            @drop="entry && onDrop(entry, $event)"
          >
            <template v-if="entry">
              <span
                class="shrink-0"
                :class="stacked ? 'size-8' : 'size-5 max-md:size-6'"
              >
                <FilesEntryIcon :source="source" :entry="entry" />
              </span>
              <span class="flex min-w-0 flex-1 flex-col">
                <span class="truncate">{{ shownName(entry) }}</span>
                <span
                  v-if="stacked"
                  class="truncate text-xs text-muted-foreground"
                  >{{ details(entry) }}</span
                >
              </span>
              <Icon
                v-if="entry.symlink"
                name="lucide:link"
                class="size-3.5 shrink-0 text-muted-foreground"
                :aria-label="t('files.symlink')"
              />
              <Icon
                v-if="entry.haexOwned"
                name="lucide:lock"
                class="size-3.5 shrink-0 text-muted-foreground"
                :aria-label="t('files.haexOwned')"
              />
              <span
                v-if="!stacked"
                class="w-24 shrink-0 text-right text-muted-foreground"
              >
                {{ size(entry) }}
              </span>
              <span
                v-if="!stacked"
                class="w-40 shrink-0 text-right text-muted-foreground"
              >
                {{ modified(entry) }}
              </span>
            </template>
          </button>
        </template>
        <template v-else>
          <div
            v-for="({ data: row }, slot) in list"
            :key="slot"
            class="flex"
            :style="{ height: `${TILE_HEIGHT}px` }"
          >
            <button
              v-for="(entry, column) in row"
              :key="column"
              type="button"
              role="listitem"
              class="flex flex-col items-center gap-1 rounded p-2 text-sm hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
              :class="rowClass(entry)"
              :style="{ width: `${TILE_WIDTH}px` }"
              :data-testid="`files-entry-${entry.name}`"
              :data-path="entry.path"
              :aria-selected="selected.includes(entry.path)"
              draggable="true"
              @click="press(entry, $event)"
              @dblclick="open(entry)"
              @dragstart="onDragStart(entry, $event)"
              @dragover="onDragOver(entry, $event)"
              @drop="onDrop(entry, $event)"
            >
              <span class="size-24">
                <FilesEntryIcon :source="source" :entry="entry" thumbnail />
              </span>
              <span class="line-clamp-2 w-full text-center break-all">
                {{ shownName(entry) }}
              </span>
            </button>
          </div>
        </template>
      </div>
    </div>
    <div
      v-if="bandBox"
      class="pointer-events-none absolute inset-0 overflow-hidden"
      aria-hidden="true"
    >
      <div
        class="absolute border border-primary bg-primary/15"
        :style="{
          left: `${bandBox.left}px`,
          top: `${bandBox.top}px`,
          width: `${bandBox.width}px`,
          height: `${bandBox.height}px`,
        }"
        data-testid="files-band"
      />
    </div>
    <FilesLoader :loading="loading" />
  </div>
</template>
