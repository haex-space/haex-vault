<script setup lang="ts">
/**
 * The confirmation before a kind of device-local data is deleted (spec 112, FR-009, FR-013): it says
 * what is lost, that it cannot be undone, and for a kind of the whole device that the other vaults
 * lose it too. Nothing is deleted before the person confirms; the page does the deleting.
 */
import type { LocalDataKind } from '@bindings/LocalDataKind'
import { confirmationOf } from '~/lib/localData'

const props = defineProps<{
  /** The kind to confirm; `null` closes the dialog. */
  kind: LocalDataKind | null
  /** The name of the kind as the row shows it, and its texts' parameters. */
  title: string
  params: Record<string, string>
  busy: boolean
}>()

const emit = defineEmits<{
  confirm: []
  cancel: []
}>()

const { t } = useI18n()

const confirmation = computed(() =>
  props.kind ? confirmationOf(props.kind) : null,
)
</script>

<template>
  <ShadcnAlertDialog
    :open="kind !== null"
    @update:open="(value: boolean) => !value && !busy && emit('cancel')"
  >
    <ShadcnAlertDialogContent data-testid="local-data-clear-dialog">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>
          {{ t('settings.localData.confirmTitle', { name: title }) }}
        </ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription v-if="confirmation">
          {{ t(confirmation.lossKey, params) }}
        </ShadcnAlertDialogDescription>
        <ShadcnAlertDialogDescription>
          {{ t('settings.localData.confirmPermanent') }}
        </ShadcnAlertDialogDescription>
        <ShadcnAlertDialogDescription
          v-if="confirmation?.sharedWarningKey"
          data-testid="local-data-clear-shared-warning"
        >
          {{ t(confirmation.sharedWarningKey) }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel :disabled="busy">
          {{ t('settings.localData.cancel') }}
        </ShadcnAlertDialogCancel>
        <UiButton
          variant="destructive"
          :loading="busy"
          :disabled="busy"
          data-testid="local-data-clear-confirm"
          @click="emit('confirm')"
        >
          {{ t('settings.localData.confirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
