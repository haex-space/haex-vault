<script setup lang="ts">
/**
 * What the workspace asks on a first open (spec 104): the name on the own contact card, on the very
 * first open of a vault and skippable, then a name for this device, on every device that has none
 * and not skippable. One page per question over the workspace (spec 127); they leave by themselves
 * when nothing is left. In the onboarding a last page follows, with the way into the vault.
 */
import { toast } from 'vue-sonner'
import type { FirstOpenStep } from '~/lib/onboarding/firstOpen'
import {
  onboardingPages,
  pagePosition,
  type OnboardingPageId,
} from '~/lib/onboarding/pages'

/** Nothing is left to ask, now or from the start: the next question of the workspace may come. */
const emit = defineEmits<{ done: [] }>()
/** True while a page lies over the workspace, which then takes no input. */
const covering = defineModel<boolean>('covering', { default: false })

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const firstOpen = useFirstOpen()
const onboarding = useOnboarding()
const wm = useWindowManagerStore()

/** Reading what is known failed: the page stays up with a retry, so an unnamed device never slips by. */
const loadFailed = ref(false)
const loading = ref(false)
/** The names were read, so it is known what is left. */
const loaded = ref(false)
const step = computed<'loadFailed' | FirstOpenStep | 'finish' | null>(() => {
  if (loadFailed.value) return 'loadFailed'
  const open = firstOpen.steps.value[0]
  if (open) return open
  return loaded.value && onboarding.running.value ? 'finish' : null
})
watch(
  step,
  (current) => {
    covering.value = current !== null
    onboarding.covering.value = current !== null
  },
  { immediate: true },
)
onUnmounted(() => (onboarding.covering.value = false))

/** The pages as they were when the names were read, so an answer does not change their number. */
const pages = ref<OnboardingPageId[]>([])
const position = computed(() =>
  step.value && step.value !== 'loadFailed'
    ? pagePosition(pages.value, step.value)
    : null,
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
    pages.value = onboardingPages({
      onboarding: onboarding.running.value,
      hasPermissions: onboarding.hasPermissions.value,
      openSteps: firstOpen.steps.value,
    })
    deviceName.value =
      firstOpen.hostname.value ?? t('onboarding.firstOpen.device.defaultName')
    givenName.value = firstOpen.contactNameParts.value.givenName
    familyName.value = firstOpen.contactNameParts.value.familyName
    loadFailed.value = false
    loaded.value = true
    if (step.value === null) emit('done')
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
    if (step.value === null) emit('done')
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

/** The vault is there: the onboarding is over, and the pages leave. */
// action-exempt: see above.
async function finishAsync() {
  await onboarding.leaveAsync()
  emit('done')
}
// action-exempt: see above.
async function setUpAiAsync() {
  await finishAsync()
  wm.openApp('system.settings', '/ai')
}
</script>

<template>
  <div
    v-if="step"
    class="haex-safe-area haex-keyboard-room fixed inset-0 z-40 bg-background"
  >
    <OnboardingPage
      :key="step"
      :page="step"
      :title="t(`onboarding.firstOpen.${step}.title`)"
      :description="
        step === 'loadFailed'
          ? undefined
          : t(`onboarding.firstOpen.${step}.description`)
      "
      :position="position"
    >
      <form
        v-if="step === 'contact'"
        id="first-open-contact-form"
        class="space-y-4"
        @submit.prevent="saveContactAsync"
      >
        <UiInput
          v-model="givenName"
          :label="t('contacts.fields.givenName')"
          :labels="fieldLabels.input.value"
          data-testid="first-open-contact-given-name"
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
        @submit.prevent="saveDeviceAsync"
      >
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
          @update:model-value="showRequired = false"
        />
      </form>
      <template #main>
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
        <UiButton
          v-else-if="step === 'contact'"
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
          v-else-if="step === 'finish'"
          type="button"
          class="w-full"
          data-testid="onboarding-finish"
          @click="finishAsync"
        >
          {{ t('onboarding.firstOpen.finish.open') }}
        </UiButton>
        <UiButton
          v-else
          form="first-open-device-form"
          type="submit"
          :loading="submitting"
          class="w-full"
          data-testid="first-open-device-save"
        >
          {{
            onboarding.running.value
              ? t('onboarding.firstOpen.device.next')
              : t('onboarding.firstOpen.device.submit')
          }}
        </UiButton>
      </template>
      <template v-if="step === 'contact' || step === 'finish'" #second>
        <UiButton
          v-if="step === 'finish'"
          type="button"
          variant="ghost"
          class="w-full"
          data-testid="onboarding-setup-ai"
          @click="setUpAiAsync"
        >
          {{ t('onboarding.firstOpen.finish.setupAi') }}
        </UiButton>
        <UiButton
          v-else
          type="button"
          variant="ghost"
          :disabled="submitting"
          class="w-full"
          data-testid="first-open-contact-skip"
          @click="skipContactAsync"
        >
          {{ t('onboarding.firstOpen.contact.skip') }}
        </UiButton>
      </template>
    </OnboardingPage>
  </div>
</template>
