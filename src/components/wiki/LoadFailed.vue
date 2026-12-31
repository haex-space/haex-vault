<script setup lang="ts">
/** In the place of what could not be read: the way to try again. A toast has said why. */
defineEmits<{ retry: [] }>()

const { t } = useI18n()
</script>

<template>
  <div class="flex flex-col items-start" data-testid="wiki-load-failed">
    <UiButton
      type="button"
      variant="outline"
      data-testid="wiki-retry"
      @click="$emit('retry')"
    >
      {{ t('wiki.loadFailed.retry') }}
    </UiButton>
  </div>
</template>
