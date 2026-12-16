<script setup lang="ts">
/**
 * The model picker's provider rail (spec 120 FR-003, FR-004): Favorites first, one entry per provider
 * with an icon (a letter for a vendor without one), and the entry that opens the AI settings. The
 * selected entry shows a bar and a fill, not colour alone, and `aria-current`. On a compact window
 * the rail is a row of chips that also name the entry.
 */
import {
  FAVORITES_ICON,
  SETTINGS_ICON,
  providerIcon,
} from '~/lib/models/providerIcon'
import type { RailEntry, RailSelection } from '~/lib/models/pickerOrder'

const props = defineProps<{
  entries: RailEntry[]
  selection: RailSelection
  /** A row of chips, each with its name, instead of the icon column. */
  compact?: boolean
}>()

const emit = defineEmits<{
  select: [selection: RailSelection]
  openSettings: []
}>()

const { t } = useI18n()

type Item = {
  key: string
  label: string
  icon?: string
  letter?: string
  selected: boolean
  choose: () => void
}

const items = computed<Item[]>(() =>
  props.entries.map((entry): Item => {
    if (entry.kind === 'favorites') {
      return {
        key: 'favorites',
        label: t('chat.composer.modelPicker.rail.favorites'),
        icon: FAVORITES_ICON,
        selected: props.selection.kind === 'favorites',
        choose: () => emit('select', { kind: 'favorites' }),
      }
    }
    if (entry.kind === 'settings') {
      return {
        key: 'settings',
        label: t('chat.composer.modelPicker.rail.settings'),
        icon: SETTINGS_ICON,
        selected: false,
        choose: () => emit('openSettings'),
      }
    }
    return {
      key: entry.providerId,
      label: entry.providerName,
      ...providerIcon(entry.vendor, entry.providerName),
      selected:
        props.selection.kind === 'provider' &&
        props.selection.providerId === entry.providerId,
      choose: () =>
        emit('select', { kind: 'provider', providerId: entry.providerId }),
    }
  }),
)
</script>

<template>
  <nav
    class="flex shrink-0 gap-1"
    :class="
      compact
        ? 'items-center overflow-x-auto pb-2'
        : 'flex-col items-center overflow-y-auto border-r border-border p-1.5'
    "
    :aria-label="t('chat.composer.modelPicker.rail.label')"
  >
    <button
      v-for="item in items"
      :key="item.key"
      type="button"
      :data-testid="`chat-model-rail-${item.key}`"
      :title="item.label"
      :aria-label="item.label"
      :aria-current="item.selected ? 'true' : undefined"
      class="relative flex shrink-0 cursor-pointer items-center justify-center text-sm font-medium text-muted-foreground outline-none transition-colors hover:bg-hover hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
      :class="[
        compact
          ? 'h-9 gap-1.5 rounded-full border border-border px-3'
          : 'size-9 rounded-md',
        item.selected
          ? compact
            ? 'border-primary bg-hover text-foreground'
            : 'bg-hover text-foreground before:absolute before:inset-y-1.5 before:-left-1.5 before:w-0.5 before:rounded-full before:bg-primary'
          : '',
      ]"
      @click="item.choose"
    >
      <Icon
        v-if="item.icon"
        :name="item.icon"
        :class="compact ? 'size-4' : 'size-5'"
        :aria-hidden="true"
      />
      <span v-else aria-hidden="true">{{ item.letter }}</span>
      <span v-if="compact" class="max-w-32 truncate">{{ item.label }}</span>
    </button>
  </nav>
</template>
