<script setup lang="ts">
/**
 * The model picker's list (spec 120 FR-006 to FR-009a, FR-015): one row per model. A click on the
 * row chooses the model (the parent decides whether the picker stays open); the star beside it
 * toggles the favorite without choosing. Disabled entries cannot be chosen and have no star.
 * A row reads: name, check of the chosen model right behind it, then (right-aligned) the provider
 * name where rows of several providers mix, the star and the shortcut hint, each in a fixed slot.
 */
import type { PickerRow, PickerView } from '~/lib/models/pickerOrder'

const props = withDefaults(
  defineProps<{
    rows: PickerRow[]
    emptyReason: PickerView['emptyReason']
    /** More rows than the five shown (spec FR-007). */
    hasMore?: boolean
    /**
     * No model can be chosen now (the composer is busy or a model load is pending). The rows stay
     * focusable, so the keyboard focus survives the load that a choice starts.
     */
    locked?: boolean
    /** The favorites have not been read: the stars cannot be changed (FR-018). */
    starsLocked?: boolean
    /** Show the Ctrl+N hint on the rows that carry one (a regular window only). */
    showShortcuts?: boolean
  }>(),
  { showShortcuts: true },
)

const emit = defineEmits<{
  pick: [modelId: string]
  toggleFavorite: [modelId: string]
  expand: []
}>()

const { t } = useI18n()

/**
 * Whether the rows reserve a slot for the shortcut hint. All rows of one list reserve it, also the
 * ones without a hint, so the star and the check do not move from row to row.
 */
const shortcutSlot = computed(
  () => props.showShortcuts && props.rows.some((row) => row.shortcut !== null),
)
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto">
    <p
      v-if="props.emptyReason === 'no-favorites'"
      data-testid="chat-model-favorites-empty"
      class="px-2 py-3 text-sm text-muted-foreground"
    >
      {{ t('chat.composer.modelPicker.favoritesEmpty') }}
    </p>
    <p
      v-else-if="props.emptyReason === 'no-match'"
      data-testid="chat-model-search-empty"
      class="px-2 py-3 text-sm text-muted-foreground"
    >
      {{ t('chat.composer.settingsPopover.modelSearch.noResults') }}
    </p>
    <div role="group" class="flex flex-col gap-0.5">
      <div
        v-for="row in rows"
        :key="row.model.id"
        class="group flex items-center rounded-md hover:bg-hover focus-within:bg-hover"
        :class="row.chosen ? 'bg-hover' : ''"
      >
        <button
          type="button"
          data-testid="chat-model-row"
          :data-value="row.model.id"
          :data-shortcut="
            showShortcuts && row.shortcut !== null ? row.shortcut : undefined
          "
          :aria-keyshortcuts="
            shortcutSlot && row.shortcut !== null
              ? `Control+${row.shortcut}`
              : undefined
          "
          :aria-pressed="row.chosen"
          :disabled="row.model.disabled"
          :aria-disabled="locked ? 'true' : undefined"
          class="flex min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default disabled:opacity-50 aria-disabled:cursor-default aria-disabled:opacity-50"
          @click="!locked && emit('pick', row.model.id)"
        >
          <span class="min-w-0 truncate">{{ row.model.name }}</span>
          <Icon
            v-if="row.chosen"
            name="lucide:check"
            class="size-4 shrink-0"
            :aria-hidden="true"
          />
          <span class="flex-1" aria-hidden="true" />
          <span
            v-if="row.showProvider"
            class="max-w-[40%] shrink-0 truncate text-xs text-muted-foreground"
          >
            {{ row.provider.name }}
          </span>
        </button>
        <button
          v-if="row.starrable"
          type="button"
          data-testid="chat-model-star"
          :data-value="row.model.id"
          :aria-pressed="row.favorite"
          :disabled="locked || starsLocked"
          :aria-label="
            t(
              row.favorite
                ? 'chat.composer.modelPicker.unstar'
                : 'chat.composer.modelPicker.star',
              { name: row.model.name },
            )
          "
          class="mr-1 flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground outline-none hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default disabled:opacity-40 group-focus-within:opacity-100 group-hover:opacity-100 [@media(hover:none)]:opacity-100"
          :class="row.favorite ? 'opacity-100' : 'opacity-0'"
          @click="
            !locked && !starsLocked && emit('toggleFavorite', row.model.id)
          "
        >
          <Icon
            name="lucide:star"
            class="size-4"
            :class="row.favorite ? '[&_g]:fill-current' : ''"
            :aria-hidden="true"
          />
        </button>
        <span v-else class="mr-1 size-7 shrink-0" aria-hidden="true" />
        <span
          v-if="shortcutSlot"
          class="w-14 shrink-0 pr-2 text-right text-xs text-muted-foreground"
          :class="row.shortcut !== null && !locked ? 'cursor-pointer' : ''"
          aria-hidden="true"
          @click="
            row.shortcut !== null && !locked && emit('pick', row.model.id)
          "
        >
          <template v-if="row.shortcut !== null">{{
            t('chat.composer.modelPicker.shortcut', { n: row.shortcut })
          }}</template>
        </span>
      </div>
    </div>
    <button
      v-if="hasMore"
      type="button"
      data-testid="chat-model-show-more"
      class="mt-1 cursor-pointer rounded-md px-2 py-1.5 text-left text-sm text-muted-foreground outline-none hover:bg-hover hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
      @click="emit('expand')"
    >
      {{ t('chat.composer.modelPicker.showMore') }}
    </button>
  </div>
</template>
