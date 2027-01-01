<script setup lang="ts">
const props = defineProps<{ open: boolean }>()
const emit = defineEmits<{
  'update:open': [value: boolean]
  created: [name: string]
}>()

const { t } = useI18n()
const form = useTemplateRef('form')

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) form.value?.reset()
  },
)

function onCreated(name: string) {
  emit('created', name)
  emit('update:open', false)
}
</script>

<template>
  <UiDrawerModal
    :open="props.open"
    :title="t('onboarding.create.title')"
    @update:open="$emit('update:open', $event)"
  >
    <template #content>
      <div class="px-6 py-2">
        <OnboardingCreateForm
          ref="form"
          form-id="create-form"
          @created="onCreated"
        />
      </div>
    </template>
    <template #footer>
      <UiButton
        form="create-form"
        type="submit"
        :disabled="!form?.canSubmit"
        :loading="form?.submitting"
        class="w-full"
      >
        {{ t('onboarding.create.submit') }}
      </UiButton>
    </template>
  </UiDrawerModal>
</template>
