<script setup lang="ts">
/**
 * What the workspace asks on a first open (spec 104): the name on the own contact card, on the very
 * first open of a vault and skippable, then a name for this device, on every device that has none
 * and not skippable. One drawer, one question at a time; it closes by itself when nothing is left.
 */
import { toast } from 'vue-sonner'
import type { FirstOpenStep } from '~/lib/onboarding/firstOpen'

/** Nothing is left to ask, now or from the start: the next question of the workspace may come. */
const emit = defineEmits<{ done: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const firstOpen = useFirstOpen()

/** Reading what is known failed: the drawer stays up with a retry, so an unnamed device never slips by. */
const loadFailed = ref(false)
const loading = ref(false)
const step = computed<'loadFailed' | FirstOpenStep | null>(() =>
  loadFailed.value ? 'loadFailed' : (firstOpen.steps.value[0] ?? null),
)
const givenName = ref('')
const familyName = ref('')
const deviceName = ref('')
const showRequired = ref(false)
const submitting = ref(false)

async function loadAsync() {
  loading.value = true
  try {
    await firstOpen.loadAsync()
    deviceName.value =
      firstOpen.hostname.value ?? t('onboarding.firstOpen.device.defaultName')
    givenName.value = firstOpen.contactNameParts.value.givenName
    familyName.value = firstOpen.contactNameParts.value.familyName
    loadFailed.value = false
    if (firstOpen.steps.value.length === 0) emit('done')
  } catch (e) {
    loadFailed.value = true
    toast.error(`${t('errors.deviceInfoFailed')}: ${errString(e)}`, {
      id: 'first-open-load',
    })
  } finally {
    loading.value = false
  }
}

onMounted(loadAsync)

async function runAsync(action: () => Promise<void>, failed: string) {
  submitting.value = true
  try {
    await action()
    if (firstOpen.steps.value.length === 0) emit('done')
  } catch (e) {
    toast.error(`${failed}: ${errString(e)}`, { id: 'first-open-save' })
  } finally {
    submitting.value = false
  }
}

// action-exempt: the first open runs once, before anything of the app catalog is in use.
const saveContactAsync = () =>
  runAsync(
    () => firstOpen.saveContactNameAsync(givenName.value, familyName.value),
    t('onboarding.firstOpen.contact.saveFailed'),
  )
// action-exempt: see above.
const skipContactAsync = () =>
  runAsync(
    () => firstOpen.saveContactNameAsync('', ''),
    t('onboarding.firstOpen.contact.saveFailed'),
  )

async function saveDeviceAsync() {
  if (!deviceName.value.trim()) {
    showRequired.value = true
    return
  }
  // action-exempt: see above.
  await runAsync(
    () => firstOpen.saveDeviceNameAsync(deviceName.value),
    t('errors.aliasSaveFailed'),
  )
}
</script>

<template>
  <UiDrawerModal
    v-if="step"
    :open="true"
    :dismissible="false"
    :title="t(`onboarding.firstOpen.${step}.title`)"
  >
    <template #content>
      <form
        v-if="step === 'contact'"
        id="first-open-contact-form"
        class="space-y-4 px-6 py-2"
        @submit.prevent="saveContactAsync"
      >
        <p class="text-sm text-muted-foreground">
          {{ t('onboarding.firstOpen.contact.description') }}
        </p>
        <UiInput
          v-model="givenName"
          :label="t('contacts.fields.givenName')"
          :labels="fieldLabels.input.value"
          data-testid="first-open-contact-given-name"
          autofocus
        />
        <UiInput
          v-model="familyName"
          :label="t('contacts.fields.familyName')"
          :labels="fieldLabels.input.value"
          data-testid="first-open-contact-family-name"
        />
      </form>
      <form
        v-else-if="step === 'device'"
        id="first-open-device-form"
        class="space-y-4 px-6 py-2"
        @submit.prevent="saveDeviceAsync"
      >
        <p class="text-sm text-muted-foreground">
          {{ t('onboarding.firstOpen.device.description') }}
        </p>
        <UiInput
          v-model="deviceName"
          :label="t('onboarding.firstOpen.device.label')"
          :labels="fieldLabels.input.value"
          :error="
            showRequired && !deviceName.trim()
              ? t('onboarding.firstOpen.device.required')
              : undefined
          "
          data-testid="first-open-device-name"
          autofocus
          @update:model-value="showRequired = false"
        />
      </form>
    </template>
    <template #footer>
      <UiButton
        v-if="step === 'loadFailed'"
        type="button"
        :loading="loading"
        class="w-full"
        data-testid="first-open-retry"
        @click="loadAsync"
      >
        {{ t('onboarding.firstOpen.loadFailed.retry') }}
      </UiButton>
      <div v-else-if="step === 'contact'" class="flex w-full flex-col gap-2">
        <UiButton
          form="first-open-contact-form"
          type="submit"
          :disabled="!givenName.trim() && !familyName.trim()"
          :loading="submitting"
          class="w-full"
          data-testid="first-open-contact-next"
        >
          {{ t('onboarding.firstOpen.contact.next') }}
        </UiButton>
        <UiButton
          type="button"
          variant="ghost"
          :disabled="submitting"
          class="w-full"
          data-testid="first-open-contact-skip"
          @click="skipContactAsync"
        >
          {{ t('onboarding.firstOpen.contact.skip') }}
        </UiButton>
      </div>
      <UiButton
        v-else
        form="first-open-device-form"
        type="submit"
        :loading="submitting"
        class="w-full"
        data-testid="first-open-device-save"
      >
        {{ t('onboarding.firstOpen.device.submit') }}
      </UiButton>
    </template>
  </UiDrawerModal>
</template>
