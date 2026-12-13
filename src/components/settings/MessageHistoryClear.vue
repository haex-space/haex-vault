<script setup lang="ts">
/**
 * "Verlauf leeren" (spec 117 US5, FR-009): after a confirmation that names the scope and that it is
 * permanent, the kept toasts and the diagnostic log of this vault on this device are deleted
 * through spec 112's deletion of device data (one implementation, the kinds `message-history` and
 * `diagnostic-log`). The extension logs keep their own deletion. A failure, or anything that
 * stayed, is an error toast; the emptied list is the answer to success.
 */
import { toast } from 'vue-sonner'
import type { LocalDataReport } from '@bindings/LocalDataReport'
import { useActionOrThrow } from '~/composables/useActionOrThrow'
import { MESSAGE_HISTORY_CLEARED_EVENT } from '~/lib/messageHistory'

/** The kinds of spec 112 that "Verlauf leeren" deletes. */
const KINDS = ['message-history', 'diagnostic-log']

const emit = defineEmits<{ cleared: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const clearKinds = useActionOrThrow('settings.localData.clearAll')
const open = ref(false)
const busy = ref(false)

async function clearAsync() {
  // A second press while the deletion runs does nothing.
  if (busy.value) return
  busy.value = true
  try {
    const reports = (await clearKinds({
      kindIds: KINDS,
      includeShared: false,
    })) as LocalDataReport[]
    window.dispatchEvent(new Event(MESSAGE_HISTORY_CLEARED_EVENT))
    const left = reports.flatMap((report) =>
      report.left.map((item) => `${item.what}: ${item.why}`),
    )
    if (left.length > 0) {
      toast.error(t('settings.messageHistory.clear.partly'), {
        description: left.join('\n'),
      })
    }
  } catch (error: unknown) {
    toast.error(
      `${t('settings.messageHistory.clear.failed')}: ${errString(error)}`,
    )
  } finally {
    busy.value = false
    open.value = false
    emit('cleared')
  }
}
</script>

<template>
  <ShadcnAlertDialog v-model:open="open">
    <UiButton
      variant="destructive"
      size="sm"
      type="button"
      data-testid="message-history-clear"
      @click="open = true"
    >
      {{ t('settings.messageHistory.clear.action') }}
    </UiButton>
    <ShadcnAlertDialogContent>
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>{{
          t('settings.messageHistory.clear.title')
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription>{{
          t('settings.messageHistory.clear.body')
        }}</ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel>{{
          t('settings.messageHistory.clear.cancel')
        }}</ShadcnAlertDialogCancel>
        <UiButton
          variant="destructive"
          type="button"
          :loading="busy"
          data-testid="message-history-clear-confirm"
          @click="clearAsync"
        >
          {{ t('settings.messageHistory.clear.confirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
