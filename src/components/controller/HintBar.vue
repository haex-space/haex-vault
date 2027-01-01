<script setup lang="ts">
/**
 * What the controller's buttons do in the dialog that is open (spec 131 FR-007). It lies over the
 * dialog's backdrop and catches nothing; on a small screen at the top, as dialogs are at the bottom.
 */
import { controllerOperating } from '#haex-ui/composables/useController'

const { locale } = useI18n()
const wm = useWindowManagerStore()
const { mode } = useInputMode()
</script>

<template>
  <Teleport to="body">
    <div
      v-if="controllerOperating && mode === 'gamepad'"
      class="pointer-events-none fixed inset-x-0 z-60 flex justify-center px-2"
      :class="
        wm.compact
          ? 'top-[calc(var(--haex-inset-top,0px)+0.5rem)]'
          : 'bottom-[calc(var(--haex-inset-bottom,0px)+0.5rem)]'
      "
      data-testid="controller-hints"
    >
      <UiControllerHints
        :language="locale"
        class="rounded-lg border bg-popover px-3 py-2"
      />
    </div>
  </Teleport>
</template>
