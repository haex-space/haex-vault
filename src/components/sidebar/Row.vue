<script setup lang="ts">
/**
 * One clickable row of a sidebar or a list (files, contacts, passwords, chat, search hits): an
 * icon, a label that truncates, an optional second line (`description`) and an optional
 * `trailing` slot (a count, a note such as "read only", badges). The current place is `active`.
 * It is a plain `<button>` on purpose (a row is not a button to look at), so attributes and
 * listeners (`data-testid`, `@click`, `aria-expanded`, drag events) fall through to it, and the
 * small-screen rule for tap targets in `tailwind.css` reaches it like any other.
 * A row beside another control passes `class="flex-1"`. The classes a row passes are merged with
 * `cn`, so a list with its own height, padding, gap or hover (`min-h-14 px-4`, `enabled:hover:bg-hover`)
 * replaces the sidebar's defaults instead of fighting them.
 * A row that holds another interactive element (a checkbox, a menu button) cannot be this
 * component: a button inside a button is invalid HTML.
 */
import { cn } from '~/lib/utils'

defineOptions({ inheritAttrs: false })

defineProps<{
  /** Icon name, e.g. `lucide:key-round`. */
  icon?: string
  /** Extra classes for the icon (a colour, a spin while busy). */
  iconClass?: string | string[] | Record<string, boolean>
  active?: boolean
  /** Classes for the second line, merged over `text-sm` (e.g. `text-xs`). */
  descriptionClass?: string
}>()

/** The fall-through attributes without `class`, which the root merges itself. */
const withoutClass = (attrs: Record<string, unknown>) => {
  const { class: _class, ...rest } = attrs
  return rest
}
</script>

<template>
  <button
    type="button"
    v-bind="withoutClass($attrs)"
    :class="
      cn(
        'flex min-h-9 w-full min-w-0 items-center gap-2 rounded-lg px-3 py-1.5 text-left enabled:hover:bg-foreground/5 disabled:cursor-not-allowed disabled:opacity-60',
        active ? 'bg-foreground/10 font-medium' : '',
        $attrs.class as string,
      )
    "
  >
    <slot name="icon">
      <Icon
        v-if="icon"
        :name="icon"
        class="size-4 shrink-0"
        :class="iconClass"
      />
    </slot>
    <span v-if="$slots.description" class="flex min-w-0 flex-1 flex-col">
      <span class="truncate"><slot /></span>
      <span
        :class="cn('truncate text-sm text-muted-foreground', descriptionClass)"
        ><slot name="description"
      /></span>
    </span>
    <span v-else class="min-w-0 flex-1 truncate"><slot /></span>
    <slot name="trailing" />
  </button>
</template>
