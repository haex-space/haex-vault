<script setup lang="ts">
/**
 * The confirmation before an agent shares a contact (spec 060 FR-029 to FR-032, research R8): the
 * share dialog opens with the agent's proposal, the person may change the choice, and only what
 * they leave chosen goes to the agent, as a text. "Ablehnen" gives the agent nothing.
 * Every call asks, there is nothing to remember, and it waits as long as the agent does.
 * Requests that arrive together wait in line.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { ContactShareConfirmRequest } from '@bindings/ContactShareConfirmRequest'
import type { ShareSelection } from '~/lib/contacts/share'

const { t } = useI18n()
const { errString } = useErrorString()
const { current, remove } = useConsentQueue<ContactShareConfirmRequest>(
  'contact-share-confirm-request',
)

// Only the dialog's buttons close it (spec 065 FR-042); should it close any other way, that is a
// "no".
const open = computed({
  get: () => current.value !== undefined,
  set: (value: boolean) => {
    if (!value) void answerAsync(null)
  },
})

async function answerAsync(selection: ShareSelection | null) {
  const request = current.value
  if (!request) return
  remove(request.requestId)
  await invoke('contact_share_confirm_answer', {
    requestId: request.requestId,
    selection,
  }).catch((error: unknown) => {
    toast.error(t('errors.answerFailed'), {
      id: 'contact-share-confirm-answer',
      description: errString(error),
    })
  })
}
</script>

<template>
  <ContactsShareDialog
    v-if="current"
    :key="current.requestId"
    v-model:open="open"
    mode="confirm"
    :contact-id="current.contactId"
    :contact-name="current.contactName"
    :offered="current.options"
    :proposed="current.proposed"
    @confirm="answerAsync"
    @decline="answerAsync(null)"
  />
</template>
