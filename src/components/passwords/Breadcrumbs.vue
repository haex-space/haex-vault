<script setup lang="ts">
/**
 * The breadcrumbs above the list (spec 036, US3, FR-010, FR-020): "Alle Einträge", the ancestors
 * and the open folder as the big title of the page; in the trash, a tag view and the search the
 * name of the view. Every part but the last is a link and takes a drop of entries and folders,
 * which move there (a folder into itself is refused). When the path does not fit the row (a small
 * screen, a long name) it gives way to the last part with a chevron, which opens a menu of the
 * whole path, as the path bar of the file browser does. For an open entry (FR-010a) the default
 * slot is the last part, the entry's title, so a part of the path that is no target is plain text.
 */
import {
  breadcrumb,
  type BreadcrumbPlace,
  type Crumb,
} from '~/lib/passwords/breadcrumb'
import { FOLDER_MIME, ITEMS_MIME, parseItemsPayload } from '~/lib/passwords/dnd'
import { displayTitle } from '~/lib/passwords/format'

const props = defineProps<{
  place: BreadcrumbPlace
}>()

defineSlots<{ default?: () => unknown }>()
const slots = useSlots()

const { t } = useI18n()
const router = useTabRouter()
const store = usePasswordsStore()
const { moveIdsAsync } = usePasswordsActions()

const nav = useTemplateRef<HTMLElement>('nav')
const ghost = useTemplateRef<HTMLElement>('ghost')
const { width: navWidth } = useElementSize(nav, undefined, {
  box: 'border-box',
})
const { width: ghostWidth } = useElementSize(ghost, undefined, {
  box: 'border-box',
})

const crumbs = computed(() => breadcrumb(store.groups, props.place))
const last = computed(() => crumbs.value[crumbs.value.length - 1])
// The crumbs collapse when they do not fit, whatever the screen: a hidden copy of them at their
// natural width is compared with the room the row has.
const compact = computed(
  () =>
    crumbs.value.length > 1 &&
    navWidth.value > 0 &&
    ghostWidth.value > navWidth.value,
)

function keyOf(crumb: Crumb): string {
  if (crumb.kind === 'root') return 'root'
  if (crumb.kind === 'folder') return crumb.id
  return `view-${crumb.view}`
}

function label(crumb: Crumb): string {
  if (crumb.kind === 'root') return t('passwords.sidebar.all')
  if (crumb.kind === 'folder')
    return displayTitle(crumb.name) ?? t('passwords.folders.unknown')
  if (crumb.view === 'trash') return t('passwords.trash.title')
  if (crumb.view === 'search') return t('passwords.breadcrumb.search')
  return crumb.name ?? ''
}

function go(crumb: Crumb) {
  if (crumb.kind === 'root') router.push('/')
  else if (crumb.kind === 'folder') router.push(`/folder/${crumb.id}`)
}

const dropping = ref<string | null>(null)

function accepts(event: DragEvent): boolean {
  const types = event.dataTransfer?.types ?? []
  return types.includes(ITEMS_MIME) || types.includes(FOLDER_MIME)
}

function onDragOver(event: DragEvent, crumb: Crumb) {
  if (!crumb.target || !accepts(event)) return
  event.preventDefault()
  dropping.value = keyOf(crumb)
}

async function onDrop(event: DragEvent, crumb: Crumb) {
  dropping.value = null
  if (!crumb.target) return
  const folder = event.dataTransfer?.getData(FOLDER_MIME)
  const ids = folder
    ? [folder]
    : parseItemsPayload(event.dataTransfer?.getData(ITEMS_MIME))
  if (ids.length === 0) return
  event.preventDefault()
  await moveIdsAsync(ids, crumb.kind === 'folder' ? crumb.id : null)
}
</script>

<template>
  <nav
    ref="nav"
    class="relative min-w-0"
    :aria-label="t('passwords.breadcrumb.label')"
    data-testid="passwords-breadcrumbs"
  >
    <ShadcnBreadcrumbList class="flex-nowrap">
      <!-- Too narrow for the path: the last part stands for it, a tap offers the whole path. -->
      <ShadcnBreadcrumbItem v-if="compact && last" class="min-w-0 flex-1">
        <component
          :is="place.kind === 'entry' ? 'div' : 'h1'"
          class="flex min-w-0"
          :data-testid="place.kind === 'entry' ? undefined : 'passwords-title'"
        >
          <ShadcnDropdownMenu>
            <ShadcnDropdownMenuTrigger as-child>
              <button
                type="button"
                class="flex min-w-0 items-center gap-1 rounded px-1 text-foreground"
                :class="
                  place.kind === 'entry' ? 'text-base' : 'text-2xl font-bold'
                "
                :aria-label="t('passwords.breadcrumb.label')"
                data-testid="passwords-crumb-more"
              >
                <span class="truncate">{{ label(last) }}</span>
                <Icon name="lucide:chevron-down" class="size-4 shrink-0" />
              </button>
            </ShadcnDropdownMenuTrigger>
            <ShadcnDropdownMenuContent align="start">
              <ShadcnDropdownMenuItem
                v-for="(crumb, index) in crumbs"
                :key="keyOf(crumb)"
                class="gap-2 py-2.5 text-base"
                :style="{ paddingLeft: `${0.5 + index * 0.75}rem` }"
                :aria-current="index === crumbs.length - 1 ? 'page' : undefined"
                :data-testid="`passwords-crumb-${keyOf(crumb)}`"
                @select="go(crumb)"
              >
                <Icon
                  :name="
                    crumb.kind === 'root'
                      ? 'lucide:key-round'
                      : index === crumbs.length - 1
                        ? 'lucide:folder-open'
                        : 'lucide:folder'
                  "
                  class="size-5 shrink-0"
                />
                <span class="min-w-0 truncate">{{ label(crumb) }}</span>
              </ShadcnDropdownMenuItem>
            </ShadcnDropdownMenuContent>
          </ShadcnDropdownMenu>
        </component>
      </ShadcnBreadcrumbItem>
      <template v-else>
        <template v-for="(crumb, index) in crumbs" :key="keyOf(crumb)">
          <ShadcnBreadcrumbSeparator v-if="index > 0" />
          <ShadcnBreadcrumbItem v-if="crumb.target" class="min-w-0 shrink">
            <ShadcnBreadcrumbLink
              as="button"
              type="button"
              class="flex min-w-0 items-center gap-1.5 rounded px-1 text-base"
              :class="dropping === keyOf(crumb) ? 'ring-2 ring-primary' : ''"
              :data-testid="`passwords-crumb-${keyOf(crumb)}`"
              @click="go(crumb)"
              @dragover="onDragOver($event, crumb)"
              @dragleave="dropping = null"
              @drop="onDrop($event, crumb)"
            >
              <Icon
                v-if="crumb.kind === 'root'"
                name="lucide:key-round"
                class="size-4 shrink-0"
              />
              <span class="truncate">{{ label(crumb) }}</span>
            </ShadcnBreadcrumbLink>
          </ShadcnBreadcrumbItem>
          <ShadcnBreadcrumbItem
            v-else-if="place.kind === 'entry'"
            class="min-w-0 shrink"
          >
            <span
              class="truncate px-1 text-base text-foreground"
              aria-current="page"
            >
              {{ label(crumb) }}
            </span>
          </ShadcnBreadcrumbItem>
          <ShadcnBreadcrumbItem v-else class="min-w-0 flex-1">
            <h1
              class="truncate px-1 text-2xl font-bold text-foreground"
              aria-current="page"
              data-testid="passwords-title"
            >
              {{ label(crumb) }}
            </h1>
          </ShadcnBreadcrumbItem>
        </template>
      </template>
      <template v-if="slots.default">
        <ShadcnBreadcrumbSeparator />
        <ShadcnBreadcrumbItem class="min-w-0 flex-1">
          <slot />
        </ShadcnBreadcrumbItem>
      </template>
    </ShadcnBreadcrumbList>

    <!-- The crumbs at their natural width, only to be measured. -->
    <div
      ref="ghost"
      class="pointer-events-none invisible absolute left-0 top-0 w-max"
      aria-hidden="true"
      inert
    >
      <ShadcnBreadcrumbList class="flex-nowrap">
        <template v-for="(crumb, index) in crumbs" :key="keyOf(crumb)">
          <ShadcnBreadcrumbSeparator v-if="index > 0" />
          <ShadcnBreadcrumbItem class="shrink-0">
            <span
              class="flex items-center gap-1.5 px-1"
              :class="
                crumb.target || place.kind === 'entry'
                  ? 'text-base'
                  : 'text-2xl font-bold'
              "
            >
              <span
                v-if="crumb.kind === 'root' && crumb.target"
                class="size-4"
              />
              {{ label(crumb) }}
            </span>
          </ShadcnBreadcrumbItem>
        </template>
      </ShadcnBreadcrumbList>
    </div>
  </nav>
</template>
