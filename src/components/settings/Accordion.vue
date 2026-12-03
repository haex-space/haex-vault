<script setup lang="ts">
/**
 * One section of a settings view that opens and closes, closed at first: it looks like a
 * `SettingsGroup` and keeps a long list short. The header names the section and says in a few
 * words what is inside ("12 Cookies", "5 von 8 aktiv"); the rows (`SettingsRow`, as in a group) are
 * the slot. A native `<details>`, so the keyboard and screen readers work without more code.
 */
defineProps<{
  title: string
  /** What is inside, one short phrase beside the title. */
  summary?: string
}>()
</script>

<template>
  <details class="group overflow-hidden rounded-xl bg-muted">
    <summary
      class="flex cursor-pointer list-none items-center gap-3 px-4 py-3 outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"
    >
      <span class="min-w-0 flex-1 truncate text-sm font-semibold">{{
        title
      }}</span>
      <span v-if="summary" class="shrink-0 text-xs text-muted-foreground">{{
        summary
      }}</span>
      <Icon
        name="lucide:chevron-down"
        class="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180"
        :aria-hidden="true"
      />
    </summary>
    <ul
      class="flex flex-col divide-y divide-background border-t border-background"
    >
      <slot />
    </ul>
  </details>
</template>
