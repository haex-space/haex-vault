<script setup lang="ts">
/**
 * A select of a settings row that takes several choices (the entries an agent reaches, by tag).
 * By default, "Alle" stands for no choice at all. In none mode, an empty selection means that no
 * item is selected. The list stays open while the user ticks. Attributes such as `id` and `data-testid` go to the
 * trigger, which a row's `<label for>` then names; a `class` sets the trigger's width. `label`
 * names a value where the value itself is not the text to show (a kind, a source).
 */
defineOptions({ inheritAttrs: false })

const props = defineProps<{
  /** The chosen values; an empty selection follows `emptyMeans`. */
  modelValue: readonly string[]
  options: readonly string[]
  /** The text of the all choice and fallback empty label. */
  allLabel: string
  /** What an empty selection means. Filters default to all; recipient selectors use none. */
  emptyMeans?: 'all' | 'none'
  /** Text shown when an empty selection means none. Defaults to `allLabel`. */
  emptyLabel?: string
  disabled?: boolean
  /** The text of a value; the value itself without it. */
  label?: (value: string) => string
}>()

const emit = defineEmits<{ 'update:modelValue': [value: string[]] }>()

const attrs = useAttrs()
const triggerAttrs = computed(() => {
  const { class: _class, ...rest } = attrs
  return rest
})
const width = computed(() => (attrs.class as string | undefined) ?? 'w-56')

const nameOf = (value: string) => props.label?.(value) ?? value
const emptyMeans = computed(() => props.emptyMeans ?? 'all')

const shown = computed(() =>
  props.modelValue.length === 0
    ? emptyMeans.value === 'all'
      ? props.allLabel
      : (props.emptyLabel ?? props.allLabel)
    : props.modelValue.map(nameOf).join(', '),
)

function toggle(value: string, on: boolean) {
  emit(
    'update:modelValue',
    on
      ? [...new Set([...props.modelValue, value])]
      : props.modelValue.filter((chosen) => chosen !== value),
  )
}
</script>

<template>
  <ShadcnDropdownMenu>
    <ShadcnDropdownMenuTrigger as-child :disabled="disabled">
      <button
        v-bind="triggerAttrs"
        type="button"
        :class="[
          'flex h-9 max-w-full items-center justify-between gap-2 rounded-md border border-input bg-background px-3 py-2 text-start text-sm shadow-sm focus:border-primary focus:ring-[3px] focus:ring-primary/50 focus:outline-none disabled:cursor-not-allowed disabled:opacity-50',
          width,
        ]"
      >
        <span class="truncate">{{ shown }}</span>
        <Icon
          name="lucide:chevron-down"
          class="size-4 shrink-0 opacity-50"
          aria-hidden="true"
        />
      </button>
    </ShadcnDropdownMenuTrigger>
    <ShadcnDropdownMenuContent
      align="start"
      class="max-h-[60vh] min-w-(--reka-dropdown-menu-trigger-width)"
    >
      <ShadcnDropdownMenuCheckboxItem
        v-if="emptyMeans === 'all'"
        :model-value="modelValue.length === 0"
        data-value=""
        @update:model-value="emit('update:modelValue', [])"
        @select.prevent
      >
        {{ allLabel }}
      </ShadcnDropdownMenuCheckboxItem>
      <ShadcnDropdownMenuSeparator
        v-if="emptyMeans === 'all' && options.length > 0"
      />
      <ShadcnDropdownMenuCheckboxItem
        v-for="option in options"
        :key="option"
        :model-value="modelValue.includes(option)"
        :data-value="option"
        @update:model-value="(on: boolean) => toggle(option, on)"
        @select.prevent
      >
        {{ nameOf(option) }}
      </ShadcnDropdownMenuCheckboxItem>
    </ShadcnDropdownMenuContent>
  </ShadcnDropdownMenu>
</template>
