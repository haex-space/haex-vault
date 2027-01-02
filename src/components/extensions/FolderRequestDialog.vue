<script setup lang="ts">
/**
 * The folder an extension asks for (spec 131, contracts/folder-request.md), in place of the
 * system's folder dialog, which a game controller cannot operate. It starts at the folder the host
 * names, else at the overview of this device's places and drives. A folder is opened by choosing
 * its row and taken with the button below. haex-vault's own and encrypted folders are not listed;
 * a protected folder is refused by the host and the dialog stays. Mounted once in the desktop.
 */
import { useEventListener, useVirtualList } from '@vueuse/core'
import type { Entry } from '@bindings/Entry'
import type { Sources } from '@bindings/Sources'
import { asFilesError } from '~/composables/useFiles'
import { devicePlaces } from '~/lib/files/devicePlaces'
import { moveIndex, parentFolder, splitName } from '~/lib/files/folderTrail'

type Row = { path: string; label: string }

const ROW_HEIGHT = 36
/** `PermissionDenied` of the bridge: the folder touches haex-vault's own places. */
const PROTECTED = 1002
const PAGE_ROWS = 7
const DEVICE = { kind: 'device' } as const

const { t } = useI18n()
const { errString } = useErrorString()
const { sourcesAsync, listAsync, createFolderAsync } = useFiles()
const extensions = useExtensionsStore()
const { shown, resolveAsync } = useFolderRequests()
/** The buttons rest for a moment when another question takes this one's place. */
const swapping = useSwapDelay(() => shown.value?.requestId)

const sources = ref<Sources | null>(null)
/** The open folder; `null` is the overview. */
const here = ref<string | null>(null)
const entries = ref<Entry[]>([])
const loading = ref(false)
/** Why the open folder could not be listed. */
const unreadable = ref('')
/** Why the folder was not taken. */
const refused = ref('')
/** Why this device's places are unknown; shown on the overview. */
let sourcesError = ''
const showHidden = ref(false)
const newName = ref('')
const cursor = ref(0)
const root = ref<HTMLElement | null>(null)
let generation = 0

/** The open folder, with its own name apart: that part must never be cut off. */
const trail = computed(() =>
  splitName(here.value ?? t('files.syncRules.picker.thisDevice')),
)

const places = computed(() =>
  sources.value
    ? devicePlaces(sources.value, (name) => t(`files.places.${name}`))
    : [],
)
const rows = computed<Row[]>(() =>
  here.value === null
    ? places.value
    : entries.value
        .filter((entry) => showHidden.value || !entry.hidden)
        .sort((a, b) =>
          a.name.localeCompare(b.name, undefined, { numeric: true }),
        )
        .map((entry) => ({ path: entry.path, label: entry.name })),
)
const { list, containerProps, wrapperProps, scrollTo } = useVirtualList(rows, {
  itemHeight: ROW_HEIGHT,
  overscan: 4,
})

const extensionName = computed(() => {
  const found = extensions.list.find((e) => e.id === shown.value?.extensionId)
  return found?.title || found?.name || ''
})

const cancelButton = () =>
  root.value
    ?.closest('[role="dialog"]')
    ?.querySelector<HTMLElement>('[data-testid=extension-folder-cancel]')

async function focusRow(index: number) {
  cursor.value = Math.min(index, Math.max(0, rows.value.length - 1))
  // An empty or unreadable folder has no row: never leave the focus on nothing.
  if (rows.value.length === 0) return cancelButton()?.focus()
  scrollTo(Math.max(0, cursor.value - 3))
  await nextTick()
  containerProps.ref.value
    ?.querySelector<HTMLElement>(`[data-row="${cursor.value}"]`)
    ?.focus()
}

/** Opens `path`, or the overview, and puts the focus on the row of `select`. */
async function openAsync(path: string | null, select?: string) {
  const mine = ++generation
  here.value = path
  entries.value = []
  unreadable.value = path === null ? sourcesError : ''
  refused.value = ''
  if (path !== null) {
    loading.value = true
    try {
      const listed = await listAsync(DEVICE, path)
      if (mine !== generation) return
      entries.value = listed.filter(
        (e) => e.kind === 'dir' && !e.haexOwned && e.encrypted === null,
      )
    } catch (error) {
      if (mine !== generation) return
      const code = asFilesError(error)?.code
      unreadable.value = code ? t(`files.error.${code}`) : errString(error)
    }
  }
  loading.value = false
  await nextTick()
  const at = rows.value.findIndex((row) => row.path === select)
  await focusRow(Math.max(0, at))
}

watch(
  () => shown.value?.requestId,
  async (id) => {
    newName.value = ''
    showHidden.value = false
    // Nothing of the question before can be taken or still arrive while this one loads.
    generation++
    here.value = null
    entries.value = []
    unreadable.value = ''
    refused.value = ''
    sourcesError = ''
    loading.value = Boolean(id)
    if (!id) return
    try {
      const found = await sourcesAsync()
      if (shown.value?.requestId !== id) return
      sources.value = found
    } catch (error) {
      if (shown.value?.requestId !== id) return
      sourcesError = errString(error)
    }
    await openAsync(shown.value.startPath)
  },
  { immediate: true },
)

function up() {
  const from = here.value
  if (from === null) return
  const roots = places.value.map((place) => place.path)
  void openAsync(parentFolder(from, roots), from)
}

/** The mouse's back button goes up a folder, as in a window it goes back (spec 020 FR-018). */
useEventListener(
  window,
  ['mousedown', 'mouseup', 'auxclick'],
  (event: MouseEvent) => {
    if (!shown.value || (event.button !== 3 && event.button !== 4)) return
    // Without this the webview navigates on its own.
    event.preventDefault()
    if (event.type === 'mouseup' && event.button === 3) up()
  },
)

async function answerAsync(path: string | null) {
  const request = shown.value
  if (!request || swapping.value) return
  // A later folder or question keeps its own message.
  const at = generation
  try {
    await resolveAsync(request.requestId, path)
  } catch (error) {
    if (at !== generation) return
    refused.value =
      (error as { code?: number }).code === PROTECTED
        ? t('extensions.folderRequest.protected')
        : errString(error)
  }
}

async function createAsync() {
  const parent = here.value
  const name = newName.value.trim()
  if (parent === null || !name) return
  // A later folder or question keeps its own content.
  const at = generation
  try {
    const made = await createFolderAsync(DEVICE, parent, name)
    if (at !== generation) return
    newName.value = ''
    await openAsync(parent, made.path)
  } catch (error) {
    if (at !== generation) return
    const code = asFilesError(error)?.code
    refused.value = code ? t(`files.error.${code}`) : errString(error)
  }
}

/** The list renders only what is visible, so it moves through its rows itself. */
function onControllerMove(event: Event) {
  const action = (event as CustomEvent<string>).detail
  const next = moveIndex(cursor.value, action, rows.value.length, PAGE_ROWS)
  if (next === null) return
  event.preventDefault()
  void focusRow(next)
}

function onArrow(step: 'up' | 'down') {
  const next = moveIndex(cursor.value, step, rows.value.length, PAGE_ROWS)
  if (next !== null) void focusRow(next)
}

useController({
  root: () => root.value,
  open: () => Boolean(shown.value),
  key: () => shown.value?.requestId,
  back: () => (here.value === null ? void answerAsync(null) : up()),
})
</script>

<template>
  <UiDrawerModal
    v-if="shown"
    :open="true"
    :title="shown.title ?? t('extensions.folderRequest.title')"
    :dismissible="false"
  >
    <template #content>
      <div
        ref="root"
        class="flex flex-col gap-2"
        data-testid="extension-folder-request"
        @keydown.esc="answerAsync(null)"
      >
        <p class="text-sm" data-testid="extension-folder-purpose">
          {{
            shown.purpose.kind === 'read'
              ? t('extensions.folderRequest.read', { name: extensionName })
              : t(
                  'extensions.folderRequest.save',
                  { name: extensionName, count: shown.purpose.count },
                  shown.purpose.count,
                )
          }}
        </p>
        <div class="flex items-center gap-2 text-sm">
          <UiButtonIcon
            :label="t('files.syncRules.picker.up')"
            size="icon-sm"
            :disabled="here === null"
            data-testid="extension-folder-up"
            @click="up"
            ><Icon name="lucide:arrow-up" class="size-4"
          /></UiButtonIcon>
          <span
            class="flex min-w-0 flex-1 font-medium"
            :title="here ?? undefined"
            data-testid="extension-folder-path"
          >
            <span class="truncate">{{ trail.head }}</span>
            <span class="max-w-full shrink-0 break-all">{{ trail.name }}</span>
          </span>
          <label class="flex shrink-0 items-center gap-2 text-xs">
            <ShadcnSwitch
              v-model="showHidden"
              data-testid="extension-folder-hidden"
            />
            {{ t('extensions.folderRequest.hidden') }}
          </label>
        </div>

        <!-- One height for loading, message and list: the dialog must not jump between folders. -->
        <div class="h-[min(16rem,35dvh)]" :aria-busy="loading">
          <div v-if="loading" class="flex h-full items-center justify-center">
            <Icon
              name="lucide:loader-circle"
              class="size-5 animate-spin text-muted-foreground motion-reduce:animate-none"
            />
          </div>
          <p
            v-else-if="unreadable"
            class="rounded-xl bg-muted px-3 py-2 text-sm"
            data-testid="extension-folder-unreadable"
          >
            {{ unreadable }}
          </p>
          <p
            v-else-if="rows.length === 0"
            class="px-3 py-2 text-sm text-muted-foreground"
          >
            {{ t('files.syncRules.picker.empty') }}
          </p>
          <div
            v-show="!loading && !unreadable && rows.length > 0"
            v-bind="containerProps"
            class="h-full rounded-md border"
            data-controller-virtual
            @controller-move="onControllerMove"
            @keydown.up.prevent="onArrow('up')"
            @keydown.down.prevent="onArrow('down')"
          >
            <ul v-bind="wrapperProps">
              <li
                v-for="{ data, index } in list"
                :key="data.path"
                :style="{ height: `${ROW_HEIGHT}px` }"
              >
                <SidebarRow
                  icon="lucide:folder"
                  :data-row="index"
                  :data-controller-initial="index === cursor ? '' : undefined"
                  data-testid="extension-folder-row"
                  @focus="cursor = index"
                  @click="openAsync(data.path)"
                >
                  {{ data.label }}
                </SidebarRow>
              </li>
            </ul>
          </div>
        </div>

        <!-- Keeps its room where no folder can be created, for the same reason. -->
        <form
          class="flex items-center gap-2"
          :class="{ invisible: here === null || unreadable }"
          @submit.prevent="createAsync"
        >
          <UiInput
            v-model="newName"
            class="flex-1"
            :placeholder="t('extensions.folderRequest.newName')"
            :disabled="here === null || Boolean(unreadable)"
            data-testid="extension-folder-new-name"
          />
          <UiButton
            type="submit"
            size="sm"
            variant="outline"
            :disabled="!newName.trim()"
            data-testid="extension-folder-create"
          >
            {{ t('extensions.folderRequest.create') }}
          </UiButton>
        </form>
        <p
          v-if="refused"
          role="alert"
          class="rounded-xl bg-muted px-3 py-2 text-sm"
          data-testid="extension-folder-refused"
        >
          {{ refused }}
        </p>
      </div>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2" @keydown.esc="answerAsync(null)">
        <UiButton
          size="sm"
          variant="outline"
          data-controller-initial
          data-testid="extension-folder-cancel"
          @click="answerAsync(null)"
        >
          {{ t('extensions.folderRequest.cancel') }}
        </UiButton>
        <UiButton
          size="sm"
          :disabled="here === null || Boolean(unreadable) || loading"
          data-testid="extension-folder-take"
          @click="answerAsync(here)"
        >
          {{ t('files.syncRules.picker.choose') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
