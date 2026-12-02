<script setup lang="ts">
/**
 * The loader over a folder that takes a moment to list, mostly a storage or another device answering
 * over the network: haex-vault's squirrel gnaws at an acorn over the dimmed old entries, so a click shows
 * it landed while the answer is still on its way. It appears only after a short delay, so a local
 * folder that lists at once does not flash it, and it lets clicks through to the list below.
 *
 * The animation itself is `SquirrelNut`.
 */

const props = defineProps<{ loading: boolean }>()

const { t } = useI18n()

const DELAY_MS = 200
const shown = ref(false)
let timer: ReturnType<typeof setTimeout> | null = null

watch(
  () => props.loading,
  (loading) => {
    if (timer) clearTimeout(timer)
    timer = null
    if (!loading) {
      shown.value = false
      return
    }
    timer = setTimeout(() => {
      timer = null
      shown.value = true
    }, DELAY_MS)
  },
  { immediate: true },
)
onBeforeUnmount(() => {
  if (timer) clearTimeout(timer)
})
</script>

<template>
  <Transition
    enter-active-class="transition-opacity duration-150"
    enter-from-class="opacity-0"
  >
    <div
      v-if="shown"
      class="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-3 bg-background/60"
      role="status"
      data-testid="files-loading"
    >
      <FilesSquirrelNut class="size-20" />
      <span class="text-sm text-muted-foreground">{{
        t('files.loading')
      }}</span>
    </div>
  </Transition>
</template>
