<script setup lang="ts">
/**
 * The one real confirmation dialog for FR-014 close guards, replacing the
 * `window.confirm` placeholders in `useWmTab.ts`'s `requestCloseWindow`
 * and `wm/Window.vue`'s tab-close handler. Aggregates every guard result
 * for the close action into one dialog naming each reason, one dialog after the other when the
 * reasons offer different answers (spec 015-workspace-shell, T038, plan research R14:
 * `ShadcnAlertDialog`).
 * Mounted once, in `wm/Desktop.vue` — `useWmCloseConfirm.ts` holds the
 * (module-level, single-pending) state any close action feeds into.
 *
 * Also used for workspace deletion (T040, FR-021): that reason has no
 * guard/`confirmAsync` of its own, just an interpolated window count.
 */
import { computed } from 'vue'
import {
  resolvePending,
  usePendingCloseConfirmation,
  type ConfirmationReason,
} from '~/composables/useWmCloseConfirm'

const pending = usePendingCloseConfirmation()
const { t } = useI18n()

/** The answers some reason offers instead of "close", once each, in the order they appear (an
 * extension asking what to do with what it keeps running, spec 110 FR-030). */
const choices = computed(() => {
  const seen = new Map<string, string>()
  for (const reason of pending.value?.reasons ?? [])
    for (const choice of reason.choices ?? [])
      if (!seen.has(choice.id)) seen.set(choice.id, choice.labelKey)
  return [...seen].map(([id, labelKey]) => ({ id, labelKey }))
})

/** One click answers every reason that offers `id`, then confirms the close. */
function choose(id: string): void {
  for (const reason of pending.value?.reasons ?? [])
    reason.choices?.find((choice) => choice.id === id)?.select()
  resolvePending(true)
}

/** vue-i18n only pluralizes from a positional number argument, not from a `count` inside a named-
 * params object — this passes both when `params.count` is a number (T040's window-count reason),
 * plain named interpolation otherwise (T038's guard reasons). */
function describe(reason: ConfirmationReason): string {
  const count = reason.params?.count
  if (typeof count === 'number')
    return t(reason.reasonKey, reason.params ?? {}, count)
  return t(reason.reasonKey, reason.params ?? {})
}
</script>

<template>
  <ShadcnAlertDialog
    :open="pending !== null"
    @update:open="(open) => !open && resolvePending(false)"
  >
    <ShadcnAlertDialogContent v-if="pending" data-testid="wm-close-confirm">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>{{
          t('wm.close.confirmTitle')
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription as-child>
          <ul class="list-disc space-y-1 pl-4">
            <li v-for="(reason, index) in pending.reasons" :key="index">
              {{ describe(reason) }}
            </li>
          </ul>
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel
          data-testid="wm-close-cancel"
          @click="resolvePending(false)"
        >
          {{ t('wm.close.cancel') }}
        </ShadcnAlertDialogCancel>
        <template v-if="choices.length > 0">
          <UiButton
            v-for="choice in choices"
            :key="choice.id"
            :variant="
              choice.id === 'keep' || choice.id === 'save'
                ? 'default'
                : 'outline'
            "
            :data-testid="`wm-close-choice-${choice.id}`"
            @click="choose(choice.id)"
          >
            {{ t(choice.labelKey) }}
          </UiButton>
        </template>
        <UiButton v-else @click="resolvePending(true)">
          {{ t('wm.close.confirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
