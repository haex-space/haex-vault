<script setup lang="ts">
/**
 * The scrolling message list of a conversation. Older messages load when the reader reaches the
 * top: the list is `flex-col-reverse`, so it starts at `scrollTop` 0 at the newest message and
 * counts negative towards the oldest.
 */
const emit = defineEmits<{ reachTop: [] }>()

function onScroll(event: Event) {
  const el = event.target as HTMLElement
  if (el.scrollHeight - el.clientHeight - Math.abs(el.scrollTop) < 200)
    emit('reachTop')
}
</script>

<template>
  <div
    class="flex min-h-0 flex-1 flex-col-reverse overflow-y-auto px-4 py-6 md:px-8"
    @scroll.passive="onScroll"
  >
    <slot />
  </div>
</template>
