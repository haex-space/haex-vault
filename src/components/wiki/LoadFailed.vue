<script setup lang="ts">
/** In the place of what could not be read; a toast has said why. */
defineEmits<{ retry: [] }>()

const { t } = useI18n()
</script>

<template>
  <div
    class="flex flex-col items-start gap-2"
    role="status"
    data-testid="wiki-load-failed"
  >
    <p class="text-muted-foreground">{{ t('wiki.loadFailed.title') }}</p>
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
