<script setup lang="ts">
/**
 * One limit of an extension: a number that is saved when its field loses focus or on Enter. With
 * `resettable` it offers to drop the value the user set; pressing that keeps the focus in the
 * field, so that the blur does not save first and disable the button under the pointer.
 */
defineProps<{
  name: string
  title: string
  description?: string
  /** A wrong input, shown under the field. */
  error?: string
  disabled?: boolean
  resettable?: boolean
}>()
const emit = defineEmits<{ commit: []; reset: [] }>()
const value = defineModel<string>({ default: '' })
const { t } = useI18n()
const fieldLabels = useFieldLabels()
</script>

<template>
  <SettingsRow
    :title="title"
    :description="description"
    :label-for="`extension-limit-${name}`"
  >
    <UiButton
      v-if="resettable"
      variant="ghost"
      size="sm"
      :disabled="disabled"
      :data-testid="`extension-limit-reset-${name}`"
      @mousedown.prevent
      @click="emit('reset')"
    >
      {{ t('settings.extensions.limits.reset') }}
    </UiButton>
    <SettingsField size="sm">
      <UiInput
        :id="`extension-limit-${name}`"
        v-model="value"
        type="number"
        inputmode="numeric"
        :labels="fieldLabels.input.value"
        :disabled="disabled"
        :error="error"
        :data-testid="`extension-limit-${name}`"
        @blur="emit('commit')"
        @keydown.enter.prevent="emit('commit')"
      />
    </SettingsField>
  </SettingsRow>
</template>
