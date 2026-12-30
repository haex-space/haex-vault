<script setup lang="ts">
/**
 * The confirmation before a stored version is removed for good (haex-brain T068a, FR-061): it
 * names what goes and what stays and asks for a reason. Rust removes only what was named here.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { BrainRemoval } from '~/types/bindings/BrainRemoval'
import type { RemovableVersion } from '~/types/bindings/RemovableVersion'

const props = defineProps<{
  version: RemovableVersion | null
  date: string
}>()

const emit = defineEmits<{
  close: []
  reload: []
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const reason = ref('')
/** While it removes, the page leaves the dialog alone: its own removal is not "gone". */
const busy = defineModel<boolean>('busy', { default: false })
/** The last answer was that the version holds something else than shown. */
const changed = ref(false)

watch(
  () => props.version?.id,
  () => {
    reason.value = ''
    changed.value = false
  },
)

async function confirmAsync() {
  const version = props.version
  if (!version || busy.value || !reason.value.trim()) return
  busy.value = true
  try {
    const answer = await invoke<BrainRemoval>('brain_remove_permanently', {
      args: {
        id: version.id,
        reason: reason.value,
        quotes: version.quotes,
        fullCopy: version.fullCopy,
      },
    })
    busy.value = false
    if (answer.outcome === 'changed') {
      changed.value = true
    } else {
      if (answer.filesLeft) {
        toast.warning(t('settings.knowledge.stored.dialog.filesLeft'))
      }
      emit('close')
    }
    emit('reload')
  } catch (error) {
    toast.error(errString(error))
    // A part may have happened: the page shows what is there now.
    busy.value = false
    emit('reload')
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <ShadcnAlertDialog
    :open="version !== null"
    @update:open="(open: boolean) => !open && !busy && emit('close')"
  >
    <ShadcnAlertDialogContent data-testid="knowledge-remove-dialog">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>{{
          t('settings.knowledge.stored.dialog.title')
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription class="break-all">
          {{ version?.address }} ·
          {{ t('settings.knowledge.stored.version', { date }) }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <div v-if="version" class="flex flex-col gap-3 text-sm">
        <div>
          <p>{{ t('settings.knowledge.stored.dialog.goes') }}</p>
          <ul class="list-disc pl-5" data-testid="knowledge-remove-goes">
            <li>
              {{ t('settings.knowledge.stored.dialog.quotes', version.quotes) }}
            </li>
            <li>{{ t('settings.knowledge.stored.dialog.texts') }}</li>
            <li v-if="version.fullCopy">
              {{ t('settings.knowledge.stored.dialog.fullCopy') }}
            </li>
            <li>{{ t('settings.knowledge.stored.dialog.drafts') }}</li>
            <li>{{ t('settings.knowledge.stored.dialog.made') }}</li>
          </ul>
        </div>
        <div>
          <p>{{ t('settings.knowledge.stored.dialog.stays') }}</p>
          <ul class="list-disc pl-5">
            <li>{{ t('settings.knowledge.stored.dialog.claims') }}</li>
            <li>{{ t('settings.knowledge.stored.dialog.source') }}</li>
          </ul>
        </div>
        <p>{{ t('settings.knowledge.stored.dialog.never') }}</p>
        <p v-if="changed" class="text-destructive" role="alert">
          {{ t('settings.knowledge.stored.dialog.changed') }}
        </p>
        <UiTextarea
          id="knowledge-remove-reason"
          v-model="reason"
          :label="t('settings.knowledge.stored.dialog.reason')"
          label-bg="var(--background)"
          rows="2"
          data-testid="knowledge-remove-reason"
        />
        <p class="text-muted-foreground">
          {{ t('settings.knowledge.stored.dialog.reasonHint') }}
        </p>
      </div>
      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel :disabled="busy">{{
          t('settings.knowledge.stored.dialog.cancel')
        }}</ShadcnAlertDialogCancel>
        <UiButton
          variant="destructive"
          :loading="busy"
          :disabled="!reason.trim()"
          data-testid="knowledge-remove-confirm"
          @click="confirmAsync"
        >
          {{ t('settings.knowledge.stored.dialog.confirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
