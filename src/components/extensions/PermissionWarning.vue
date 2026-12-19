<script setup lang="ts">
/**
 * A caution about what a permission lets an extension reach (spec 123, US2): a program on this
 * computer, a device in the network, a program it starts. `danger` is for the wider reach (every
 * port, the shell), `caution` for the narrower one. The triangle and the text carry the meaning, so
 * it never rests on the colour alone (DESIGN.md §7).
 */
defineProps<{
  variant: 'caution' | 'danger'
}>()
</script>

<template>
  <p
    class="flex items-start gap-2 rounded-xl px-3 py-2 text-sm"
    :class="
      variant === 'danger'
        ? 'bg-destructive/10 text-destructive'
        : 'bg-warning/10 text-warning'
    "
    role="alert"
    :data-variant="variant"
  >
    <Icon
      name="lucide:triangle-alert"
      class="mt-0.5 size-4 shrink-0"
      :aria-hidden="true"
    />
    <span><slot /></span>
  </p>
</template>
