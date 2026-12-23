<script setup lang="ts">
/** Minimize/maximize-restore/close button group (spec 015-workspace-shell, T029/T037, FR-007's
 * right-hand title-bar order). Compact mode hides minimize/maximize — FR-036 offers neither there
 * (a compact window already fills the area and cannot be un-focused onto a visible desktop). */
defineProps<{
  maximized: boolean
  compact: boolean
}>()

const emit = defineEmits<{
  minimize: []
  toggleMaximize: []
  close: []
}>()

const { t } = useI18n()
</script>

<template>
  <div class="flex shrink-0 items-center gap-2" @pointerdown.stop>
    <template v-if="!compact">
      <UiButtonIcon
        :label="t('wm.window.minimize')"
        size="icon-sm"
        hover="warning"
        class="text-muted-foreground"
        @click="emit('minimize')"
      >
        <Icon name="lucide:minus" class="size-5" :aria-hidden="true" />
      </UiButtonIcon>
      <UiButtonIcon
        :label="maximized ? t('wm.window.restore') : t('wm.window.maximize')"
        size="icon-sm"
        hover="success"
        class="text-muted-foreground"
        @click="emit('toggleMaximize')"
      >
        <Icon
          :name="maximized ? 'lucide:minimize-2' : 'lucide:maximize-2'"
          class="size-5"
          :aria-hidden="true"
        />
      </UiButtonIcon>
    </template>
    <UiButtonClose
      :label="t('wm.window.close')"
      size="icon-sm"
      hover="destructive"
      icon-class="size-5"
      class="text-muted-foreground"
      @click="emit('close')"
    />
  </div>
</template>
