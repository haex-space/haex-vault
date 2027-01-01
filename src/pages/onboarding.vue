<script setup lang="ts">
/**
 * The pages of the first start before a vault exists (spec 127, contracts/ui.md): welcome,
 * permissions where the system has any, and the vault. The workspace shows the rest.
 */
import { toast } from 'vue-sonner'
import logo from '~/assets/branding/haex-vault-logo.webp'
import { pagePosition } from '~/lib/onboarding/pages'
import { recommendedToAsk } from '~/lib/permissions/registry'
import { parseColorScheme } from '~/lib/settings/colorScheme'

const { t } = useI18n()
const { errString } = useErrorString()
const onboarding = useOnboarding()
const { page, pages } = onboarding
const colorScheme = useColorScheme()
const { scheme } = colorScheme
const language = useLanguage()
const { language: activeLanguage, options: languageOptions } = language
const { activeNameAsync } = useInstance()
const {
  entries,
  failed,
  busy,
  requestAsync,
  openSettingsAsync,
  allowRecommendedAsync,
} = usePermissions()
const {
  importSheetOpen,
  importFile,
  importFileName,
  chooseVaultFileAsync,
  choosing,
  opening,
  openedAsync,
} = useVaultOpening()
const createForm = useTemplateRef('createForm')
const importSheet = useTemplateRef('importSheet')

/** While a vault is being made, read in or opened, nothing leads away from it. */
const holding = computed(
  (): boolean =>
    createForm.value?.submitting === true ||
    importSheet.value?.submitting === true ||
    choosing.value ||
    opening.value,
)

/** Back closes what is open on the page, and the page with what was typed on it stays. */
function closeOpen(): boolean {
  if (holding.value) return true
  if (importSheetOpen.value) {
    importSheetOpen.value = false
    return true
  }
  const list = document.querySelector('[role="listbox"]')
  list?.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
  )
  return list !== null
}

/** The number of pages is known once the system has said what it has to grant. */
const listed = computed(() => entries.value !== null || failed.value)
watch(
  entries,
  (read) => {
    if (read) onboarding.hasPermissions.value = read.length > 0
  },
  { immediate: true },
)
const position = computed(() =>
  listed.value ? pagePosition(pages.value, page.value) : null,
)
const toAsk = computed(() => recommendedToAsk(entries.value ?? []).length > 0)

const schemeOptions = computed(() =>
  (['light', 'dark', 'system'] as const).map((value) => ({
    value,
    label: t(`settings.colorScheme.${value}`),
  })),
)

async function chooseLanguage(value: string) {
  try {
    await language.showAsync(value)
  } catch (error) {
    toast.error(t('landing.languageFailed'), {
      description: errString(error),
    })
  }
}

function chooseScheme(value: string) {
  const next = parseColorScheme(value)
  if (next) colorScheme.show(next)
}

// action-exempt: the first start runs before anything of the app catalog is in use.
function leaveWelcome() {
  // Going on counts as a choice, also of the preset (research R7).
  colorScheme.show(scheme.value)
  onboarding.next()
}

// action-exempt: see above.
async function toStartPageAsync() {
  await onboarding.leaveAsync()
  await navigateTo('/', { replace: true })
}

onUnmounted(() => (onboarding.pageBack.value = null))

onMounted(async () => {
  onboarding.pageBack.value = closeOpen
  colorScheme.startSystem()
  if (!onboarding.running.value) onboarding.start()
  try {
    const active = await activeNameAsync()
    if (active) await openedAsync(active)
  } catch (error) {
    toast.error(errString(error))
  }
})
</script>

<template>
  <main class="haex-safe-area haex-keyboard-room h-screen">
    <OnboardingPage
      v-if="page === 'welcome'"
      page="welcome"
      :title="t('onboarding.welcome.title')"
      :description="t('onboarding.welcome.description')"
      :position="position"
    >
      <img
        :src="logo"
        alt=""
        aria-hidden="true"
        class="mx-auto h-28 w-auto select-none"
        draggable="false"
      />
      <SettingsGroup>
        <SettingsRow
          :title="t('landing.language')"
          label-for="onboarding-language"
        >
          <SettingsSelect
            id="onboarding-language"
            :model-value="activeLanguage"
            :options="languageOptions"
            data-testid="onboarding-language"
            @update:model-value="chooseLanguage"
          />
        </SettingsRow>
        <SettingsRow
          :title="t('settings.colorScheme.label')"
          label-for="onboarding-color-scheme"
        >
          <SettingsSelect
            id="onboarding-color-scheme"
            :model-value="scheme"
            :options="schemeOptions"
            data-testid="onboarding-color-scheme"
            @update:model-value="chooseScheme"
          />
        </SettingsRow>
      </SettingsGroup>
      <template #main>
        <UiButton
          type="button"
          class="w-full"
          :loading="!listed"
          :disabled="!listed"
          data-testid="onboarding-continue"
          @click="leaveWelcome"
        >
          {{ t('onboarding.welcome.next') }}
        </UiButton>
      </template>
    </OnboardingPage>

    <OnboardingPage
      v-else-if="page === 'permissions'"
      page="permissions"
      :title="t('onboarding.permissions.title')"
      :description="t('onboarding.permissions.description')"
      :position="position"
      :back="!holding"
      @back="onboarding.back"
    >
      <PermissionsList
        v-if="entries"
        :entries="entries"
        :busy="busy"
        @request="requestAsync"
        @open-settings="openSettingsAsync"
      />
      <template #main>
        <!-- action-exempt: the answers to the system are the person's own. -->
        <UiButton
          v-if="toAsk"
          type="button"
          class="w-full"
          :disabled="busy !== null"
          data-testid="onboarding-allow-recommended"
          @click="allowRecommendedAsync"
        >
          {{ t('onboarding.permissions.allowRecommended') }}
        </UiButton>
        <UiButton
          v-else
          type="button"
          class="w-full"
          data-testid="onboarding-continue"
          @click="onboarding.next"
        >
          {{ t('onboarding.permissions.next') }}
        </UiButton>
      </template>
      <template v-if="toAsk" #second>
        <UiButton
          type="button"
          variant="ghost"
          class="w-full"
          :disabled="busy !== null"
          data-testid="onboarding-continue"
          @click="onboarding.next"
        >
          {{ t('onboarding.permissions.skip') }}
        </UiButton>
      </template>
    </OnboardingPage>

    <OnboardingPage
      v-else
      page="vault"
      :title="t('onboarding.vault.title')"
      :description="t('onboarding.vault.description')"
      :position="position"
      :back="!holding"
      @back="onboarding.back"
    >
      <OnboardingCreateForm
        ref="createForm"
        form-id="onboarding-create-form"
        :disabled="holding"
        @created="openedAsync"
      />
      <UiButton
        type="button"
        variant="outline"
        class="w-full"
        :disabled="holding"
        data-testid="onboarding-open-file"
        @click="chooseVaultFileAsync"
      >
        {{ t('onboarding.vault.openFile') }}
      </UiButton>
      <template #main>
        <UiButton
          form="onboarding-create-form"
          type="submit"
          class="w-full"
          :disabled="!createForm?.canSubmit"
          :loading="createForm?.submitting"
          data-testid="onboarding-create"
        >
          {{ t('onboarding.create.submit') }}
        </UiButton>
      </template>
      <template #second>
        <UiButton
          type="button"
          variant="ghost"
          class="h-auto w-full whitespace-normal"
          :disabled="holding"
          data-testid="onboarding-other-device"
          @click="toStartPageAsync"
        >
          {{ t('onboarding.vault.otherDevice') }}
        </UiButton>
      </template>
    </OnboardingPage>

    <OnboardingImportVaultSheet
      ref="importSheet"
      v-model:open="importSheetOpen"
      :file="importFile"
      :file-name="importFileName"
      @imported="openedAsync"
    />
  </main>
</template>
