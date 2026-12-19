<script setup lang="ts">
/**
 * The one confirmation before everything that may be deleted is deleted (spec 112, US4, FR-013): it
 * lists what each kind loses, once, says that it cannot be undone, and offers a separate switch for
 * the kinds that every vault of this device shares. The sentence about the other vaults appears only
 * with the switch on. Nothing is deleted before the person confirms; the page does the deleting.
 */
import type { LocalDataKind } from '@bindings/LocalDataKind'
import {
  clearAllConfirmation,
  offersSharedSwitch,
  textKey,
} from '~/lib/localData'

const props = defineProps<{
  open: boolean
  /** Every kind the page lists; the dialog picks what is deleted. */
  kinds: LocalDataKind[]
  /** The texts' parameters of a kind: the extension's name for the kinds of an extension. */
  paramsOf: (kind: LocalDataKind) => Record<string, string>
  busy: boolean
}>()

const includeShared = defineModel<boolean>('includeShared', { default: false })

const emit = defineEmits<{
  confirm: []
  cancel: []
}>()

const { t } = useI18n()

const confirmation = computed(() =>
  clearAllConfirmation(props.kinds, includeShared.value),
)
const sharedSwitch = computed(() => offersSharedSwitch(props.kinds))
</script>

<template>
  <ShadcnAlertDialog
    :open="open"
    @update:open="(value: boolean) => !value && !busy && emit('cancel')"
  >
    <ShadcnAlertDialogContent data-testid="local-data-clear-all-dialog">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>
          {{ t('settings.localData.clearAllTitle') }}
        </ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription as-child>
          <div class="space-y-2">
            <p>{{ t('settings.localData.clearAllIntro') }}</p>
            <ul class="list-disc space-y-1 pl-5">
              <li
                v-for="item in confirmation.losses"
                :key="item.kind.id"
                :data-testid="`local-data-clear-all-loss-${item.kind.id}`"
              >
                <span class="font-medium">
                  {{ t(textKey(item.kind, 'name'), paramsOf(item.kind)) }}:
                </span>
                {{ t(item.lossKey, paramsOf(item.kind)) }}
              </li>
            </ul>
            <p>{{ t('settings.localData.confirmPermanent') }}</p>
            <p
              v-if="confirmation.sharedWarningKey"
              data-testid="local-data-clear-all-shared-warning"
            >
              {{ t(confirmation.sharedWarningKey) }}
            </p>
          </div>
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <label
        v-if="sharedSwitch"
        class="flex items-center gap-3 text-sm"
        for="local-data-include-shared"
      >
        <ShadcnSwitch
          id="local-data-include-shared"
          :model-value="includeShared"
          :disabled="busy"
          data-testid="local-data-include-shared"
          @update:model-value="includeShared = $event === true"
        />
        {{ t('settings.localData.clearAllShared') }}
      </label>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel :disabled="busy">
          {{ t('settings.localData.cancel') }}
        </ShadcnAlertDialogCancel>
        <UiButton
          variant="destructive"
          :loading="busy"
          :disabled="busy || confirmation.losses.length === 0"
          data-testid="local-data-clear-all-confirm"
          @click="emit('confirm')"
        >
          {{ t('settings.localData.confirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
