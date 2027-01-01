<script setup lang="ts">
/**
 * The fields to create a vault, shown by the sheet of the start page and by the onboarding (spec
 * 127). The button to submit stands outside, tied to the form by its id.
 */
import { toast } from 'vue-sonner'

import { errorKey } from '~/lib/onboarding/errorKey'

// `onCreated` is a prop and not an event: Vue drops the event of a form that was removed while the
// vault was being made (back, or a closed sheet), and the vault is open by then.
const props = defineProps<{
  formId: string
  /** Another vault is on its way; Enter in a field must not start this one beside it. */
  disabled?: boolean
  onCreated: (name: string) => void
  /** A prop for the same reason: whoever holds still needs the end also of a removed form. */
  onSubmitting?: (submitting: boolean) => void
}>()

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const { createAsync } = useInstance()

const name = ref('')
const passphrase = ref('')
const passphraseConfirm = ref('')
const submitting = ref(false)

function reset() {
  name.value = ''
  passphrase.value = ''
  passphraseConfirm.value = ''
}

const canSubmit = computed(
  () =>
    name.value.length > 0 &&
    passphrase.value.length >= 8 &&
    passphrase.value === passphraseConfirm.value &&
    !submitting.value &&
    !props.disabled,
)

/** Shown under the repeat field (red) once it holds something that differs from the passphrase. */
const confirmError = computed(() =>
  passphraseConfirm.value && passphraseConfirm.value !== passphrase.value
    ? t('onboarding.create.passphraseMismatch')
    : undefined,
)

async function onSubmit() {
  if (!canSubmit.value) return
  submitting.value = true
  props.onSubmitting?.(true)
  try {
    const result = await createAsync({
      name: name.value,
      passphrase: passphrase.value,
    })
    // FR-016: keep the value only until the create succeeds. Clear it here, before the call —
    // whoever is called navigates away, so nothing else would clear it.
    passphrase.value = ''
    passphraseConfirm.value = ''
    props.onCreated(result.info.name)
  } catch (e: unknown) {
    toast.error(t(`errors.${errorKey(e)}`, t('errors.openFailed')))
  } finally {
    submitting.value = false
    props.onSubmitting?.(false)
  }
}

defineExpose({ canSubmit, submitting, reset })
</script>

<template>
  <form :id="props.formId" class="space-y-4" @submit.prevent="onSubmit">
    <UiInput
      id="create-name"
      v-model="name"
      :label="t('onboarding.create.name')"
      :labels="fieldLabels.input.value"
      autofocus
    />
    <UiInputPassword
      id="create-passphrase"
      v-model="passphrase"
      :label="t('onboarding.create.passphrase')"
      :labels="fieldLabels.password.value"
    />
    <UiInputPassword
      id="create-passphrase-confirm"
      v-model="passphraseConfirm"
      :label="t('onboarding.create.passphraseConfirm')"
      :error="confirmError"
      :labels="fieldLabels.password.value"
    />
  </form>
</template>
