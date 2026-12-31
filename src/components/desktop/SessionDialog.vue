<script setup lang="ts">
/**
 * The question before an agent sees the screen (spec 126 FR-009): which model gets the pictures,
 * whether they leave this device, and what the yes covers. Only its buttons answer it.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { DesktopQuestion } from '~/types/bindings/DesktopQuestion'

const { t } = useI18n()
const { errString } = useErrorString()
const { current, remove } = useConsentQueue<DesktopQuestion>(
  'desktop-session-question',
)

async function answerAsync(yes: boolean): Promise<void> {
  const question = current.value
  if (!question) return
  remove(question.requestId)
  await invoke('desktop_session_answer', {
    requestId: question.requestId,
    yes,
  }).catch((error: unknown) => {
    toast.error(t('errors.answerFailed'), {
      id: 'desktop-session-answer',
      description: errString(error),
    })
  })
}
</script>

<template>
  <ShadcnAlertDialog :open="current !== undefined">
    <ShadcnAlertDialogContent
      v-if="current"
      data-testid="desktop-session-question"
      @escape-key-down.prevent
    >
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>
          {{ t('desktop.question.title') }}
        </ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription>
          {{
            current.cloud
              ? t('desktop.question.cloud', {
                  model: current.model,
                  provider: current.provider,
                })
              : t('desktop.question.local', { model: current.model })
          }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <div class="space-y-2 text-sm">
        <p class="text-muted-foreground">
          {{ t('desktop.question.purpose') }}:
          <span class="text-foreground break-words">{{ current.purpose }}</span>
        </p>
        <p>{{ t('desktop.question.covers') }}</p>
      </div>
      <ShadcnAlertDialogFooter>
        <UiButton variant="outline" @click="answerAsync(false)">
          {{ t('desktop.question.deny') }}
        </UiButton>
        <UiButton @click="answerAsync(true)">
          {{ t('desktop.question.allow') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
