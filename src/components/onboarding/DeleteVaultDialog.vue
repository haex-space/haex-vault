<script setup lang="ts">
/**
 * The confirmation before a vault is deleted from this device (spec 001 US6, FR-023a, FR-023f):
 * it says the deletion is permanent and local, warns about an only copy and an only main device,
 * and lets the deletion run only once the vault's exact name is typed. A failure is a toast; the
 * vault leaving the start page's choice is the confirmation.
 */
import { toast } from 'vue-sonner'

const props = defineProps<{ name: string }>()
const open = defineModel<boolean>('open', { required: true })

const { t } = useI18n()
const { errString } = useErrorString()
const { deleteAsync } = useInstance()
const fieldLabels = useFieldLabels()

const typed = ref('')
const busy = ref(false)
let dialogSession = 0

watch(open, (isOpen) => {
  if (isOpen) typed.value = ''
  dialogSession += 1
})

async function confirmAsync() {
  if (busy.value || typed.value !== props.name) return
  busy.value = true
  const session = dialogSession
  const name = props.name
  try {
    // action-exempt: the start page runs before any vault is open, and deleting one is the
    // person's own decision; no agent action may delete a vault.
    await deleteAsync({ name })
    if (open.value && dialogSession === session) open.value = false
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
          t('landing.delete.title', { name })
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription class="flex flex-col gap-2">
          <span>{{ t('landing.delete.body') }}</span>
          <span>{{ t('landing.delete.onlyCopy') }}</span>
          <span>{{ t('landing.delete.mainDevice') }}</span>
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <UiInput
        v-model="typed"
        :label="t('landing.delete.typeName')"
        :labels="fieldLabels.input.value"
        autocomplete="off"
        data-testid="landing-delete-name"
        @keydown.enter="confirmAsync"
      />
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel>{{
          t('landing.delete.cancel')
        }}</ShadcnAlertDialogCancel>
        <UiButton
          variant="destructive"
          :loading="busy"
          :disabled="typed !== name"
          data-testid="landing-delete-confirm"
          @click="confirmAsync"
        >
          {{ t('landing.delete.confirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
