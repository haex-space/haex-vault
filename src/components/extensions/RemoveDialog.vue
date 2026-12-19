<script setup lang="ts">
/**
 * Removing an installed extension (spec 017, FR-008): asks whether its data stays and then calls
 * `extension_remove`. Shared by the extension's settings and the details in the marketplace app
 * (spec 069), so the question and its wording exist once.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { RunningChoice } from '@bindings/RunningChoice'

const props = defineProps<{ extension: { id: string; title: string } }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ removed: [deleteData: boolean] }>()

const { t } = useI18n()
const { errString } = useErrorString()

const change = useRunningChange()
const busy = ref(false)

async function removeAsync(deleteData: boolean) {
  if (busy.value) return
  busy.value = true
  // The question can stay open for long and the prop can change meanwhile: what is removed is
  // what the user chose here.
  const { id, title } = props.extension
  try {
    const result = await change.runAsync(
      id,
      title,
      (running?: RunningChoice, changeId?: string) =>
        invoke('extension_remove', {
          extensionId: id,
          deleteData,
          running,
          changeId,
        }),
    )
    // Cancelled in the question: the removal dialog stays for another choice.
    if (!result.done) return
    open.value = false
    emit('removed', deleteData)
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <ShadcnAlertDialog v-model:open="open">
    <ShadcnAlertDialogContent>
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>{{
          t('settings.extensions.removeConfirmTitle', {
            name: extension.title,
          })
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription>{{
          t('settings.extensions.removeConfirmBody')
        }}</ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel>{{
          t('settings.extensions.cancel')
        }}</ShadcnAlertDialogCancel>
        <UiButton
          variant="outline"
          :loading="busy"
          data-testid="extension-remove-keep"
          @click="removeAsync(false)"
        >
          {{ t('settings.extensions.keepData') }}
        </UiButton>
        <UiButton
          variant="destructive"
          :loading="busy"
          data-testid="extension-remove-delete"
          @click="removeAsync(true)"
        >
          {{ t('settings.extensions.deleteData') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
  <ExtensionsRunningChangeDialog :change="change" />
</template>
