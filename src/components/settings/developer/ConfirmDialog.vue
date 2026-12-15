<script setup lang="ts">
/**
 * The confirmation before the self-test page changes the vault or removes results (spec 111,
 * T037, FR-024): the text says what the self-test does or what is lost. Nothing happens before the
 * person confirms; the page does the work.
 */
import { confirmationOf, type Action } from '~/lib/selftest'

const props = defineProps<{
  /** The action to confirm; `null` closes the dialog. */
  action: Action | null
  busy: boolean
}>()

const emit = defineEmits<{
  confirm: []
  cancel: []
}>()

const { t } = useI18n()

const confirmation = computed(() =>
  props.action ? confirmationOf(props.action) : null,
)
</script>

<template>
  <ShadcnAlertDialog
    :open="action !== null"
    @update:open="(value: boolean) => !value && !busy && emit('cancel')"
  >
    <ShadcnAlertDialogContent data-testid="selftest-confirm-dialog">
      <ShadcnAlertDialogHeader v-if="confirmation">
        <ShadcnAlertDialogTitle>
          {{ t(confirmation.titleKey) }}
        </ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription>
          {{ t(confirmation.bodyKey) }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel :disabled="busy">
          {{ t('settings.selfTest.confirm.cancel') }}
        </ShadcnAlertDialogCancel>
        <UiButton
          v-if="confirmation"
          :variant="confirmation.destructive ? 'destructive' : 'default'"
          :loading="busy"
          :disabled="busy"
          data-testid="selftest-confirm"
          @click="emit('confirm')"
        >
          {{ t(confirmation.confirmKey) }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
