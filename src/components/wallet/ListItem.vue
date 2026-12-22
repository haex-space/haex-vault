<script setup lang="ts">
/**
 * One pass in Wallet's list (spec 092, FR-001, FR-010): icon, title (or the placeholder text), the
 * kind and the start, a badge when it is over, and the tags. It holds a header only: never a code.
 */
import type { ItemHeader } from '@bindings/ItemHeader'
import { ITEMS_MIME, itemsPayload } from '~/lib/passwords/dnd'
import { DEFAULT_ENTRY_ICON } from '~/lib/passwords/icons'
import { displayTitle, isExpired, localDay } from '~/lib/passwords/format'
import { formatStart } from '~/lib/passwords/passDate'
import { passFallbackIcon, passKindOf } from '~/lib/passwords/passType'

const props = defineProps<{
  header: ItemHeader
  position?: number
  count?: number
}>()

const emit = defineEmits<{ open: [] }>()

const { t, locale } = useI18n()

const title = computed(() => displayTitle(props.header.title))
const expired = computed(() =>
  isExpired(props.header.expiresAt, localDay(new Date())),
)
const start = computed(() =>
  formatStart(
    props.header,
    Intl.DateTimeFormat().resolvedOptions().timeZone,
    locale.value,
  ),
)
/** A pass dragged onto a folder of the sidebar moves into it; only its id travels. */
function onDragStart(event: DragEvent) {
  event.dataTransfer?.setData(ITEMS_MIME, itemsPayload([props.header.id]))
  if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move'
}

const kind = computed(() => t(`passwords.kinds.${passKindOf(props.header)}`))
</script>

<template>
  <li
    class="group flex items-center pr-2 hover:bg-foreground/5"
    :aria-posinset="position"
    :aria-setsize="count"
  >
    <SidebarRow
      class="min-h-14 flex-1 gap-4 rounded-none px-0 py-3 pl-4 enabled:hover:bg-transparent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset"
      draggable="true"
      :data-testid="`wallet-pass-${header.id}`"
      @click="emit('open')"
      @dragstart="onDragStart"
    >
      <template #icon>
        <span
          class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-background"
          :style="header.color ? { color: header.color } : undefined"
          aria-hidden="true"
        >
          <span class="size-5">
            <PasswordsEntryIcon
              :value="header.icon"
              :fallback="passFallbackIcon(header) ?? DEFAULT_ENTRY_ICON"
            />
          </span>
        </span>
      </template>
      <span :class="title === null ? 'text-muted-foreground italic' : ''">
        {{ title ?? t('passwords.untitled') }}
      </span>
      <template #description>
        <span data-testid="wallet-pass-subtitle">
          {{ start ? `${kind} · ${start.place}` : kind }}
        </span>
      </template>
      <template #trailing>
        <!-- The tags give way before the title does: a long tag name is cut, never pushes the row. -->
        <span
          class="flex min-w-0 max-w-[40%] shrink flex-wrap items-center justify-end gap-1.5"
        >
          <ShadcnBadge v-if="expired" variant="destructive">
            {{ t('passwords.expired') }}
          </ShadcnBadge>
          <ShadcnBadge
            v-for="tag in header.tags"
            :key="tag.id"
            variant="secondary"
            class="min-w-0 max-w-full"
            :style="tag.color ? { color: tag.color } : undefined"
          >
            <span class="truncate">{{ tag.name }}</span>
          </ShadcnBadge>
        </span>
      </template>
    </SidebarRow>
  </li>
</template>
