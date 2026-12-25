<script setup lang="ts">
/**
 * The question before a step in a contact conversation that takes something away: deleting it or
 * blocking the contact (spec 099 FR-014).
 */
defineProps<{
  title: string
  text: string
  /** The label of the button that goes through with it. */
  action: string
  testId: string
}>()

const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ confirm: [] }>()
const { t } = useI18n()
</script>

<template>
  <UiDrawerModal
    v-if="open"
    :open="open"
    :title="title"
    @update:open="open = $event"
  >
    <template #content>
      <p class="px-6 py-2 text-sm">{{ text }}</p>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2">
        <UiButton type="button" variant="outline" @click="open = false">
          {{ t('chat.cancel') }}
        </UiButton>
        <UiButton
          type="button"
          variant="destructive"
          :data-testid="testId"
          @click="emit('confirm')"
        >
          {{ action }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
