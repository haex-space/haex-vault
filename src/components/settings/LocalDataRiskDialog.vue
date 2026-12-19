<script setup lang="ts">
/**
 * The warning before an extension's device data is deleted at the person's own risk (spec 112 US5,
 * FR-015): the data its author did not mark safe to delete. It names the extension and says each
 * point of the requirement; the delete button stays disabled until the person ticks that they
 * understand. Nothing is deleted before they confirm; the page does the deleting and passes the
 * acknowledgement to the backend, which refuses the kind without it.
 */
import type { LocalDataKind } from '@bindings/LocalDataKind'
import { RISK_WARNING_KEYS, riskConfirmable } from '~/lib/localData'

const props = defineProps<{
  /** The kind to confirm; `null` closes the dialog. */
  kind: LocalDataKind | null
  /** The extension's name, or its id when it was removed. */
  name: string
  busy: boolean
}>()

const emit = defineEmits<{
  confirm: []
  cancel: []
}>()

const { t } = useI18n()

const acknowledged = ref(false)

// Every warning starts unticked, also when the same kind is asked again.
watch(
  () => props.kind,
  () => {
    acknowledged.value = false
  },
)

const confirmable = computed(() =>
  riskConfirmable(acknowledged.value, props.busy),
)
</script>

<template>
  <ShadcnAlertDialog
    :open="kind !== null"
    @update:open="(value: boolean) => !value && !busy && emit('cancel')"
  >
    <ShadcnAlertDialogContent data-testid="local-data-risk-dialog">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle
          class="flex items-center gap-2 text-destructive"
        >
          <Icon name="lucide:triangle-alert" class="size-5 shrink-0" />
          {{ t('settings.localData.riskTitle', { name }) }}
        </ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription as-child>
          <div class="space-y-2">
            <p
              v-for="key in RISK_WARNING_KEYS"
              :key="key"
              :data-testid="`local-data-risk-${key.split('.').pop()}`"
            >
              {{ t(key, { name }) }}
            </p>
            <p class="font-medium">
              {{ t('settings.localData.confirmPermanent') }}
            </p>
          </div>
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <label
        class="flex items-center gap-2 rounded-xl border border-destructive/40 bg-destructive/5 px-4 py-3 text-sm"
      >
        <ShadcnCheckbox
          v-model="acknowledged"
          :disabled="busy"
          data-testid="local-data-risk-acknowledge"
        />
        {{ t('settings.localData.riskAcknowledge') }}
      </label>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel :disabled="busy">
          {{ t('settings.localData.cancel') }}
        </ShadcnAlertDialogCancel>
        <UiButton
          variant="destructive"
          :loading="busy"
          :disabled="!confirmable"
          data-testid="local-data-risk-confirm"
          @click="confirmable && emit('confirm')"
        >
          {{ t('settings.localData.riskConfirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
