<script setup lang="ts">
import type { LinkJoinState } from '@bindings/LinkJoinState'
import type { PausedVaultInfo } from '@bindings/PausedVaultInfo'
import { toast } from 'vue-sonner'
import logo from '~/assets/branding/haex-vault-logo.webp'

const { t } = useI18n()
const { errString } = useErrorString()
const colorScheme = useColorScheme()
const language = useLanguage()
const { language: activeLanguage, options: languageOptions } = language
const store = useInstancesStore()
const { activeNameAsync } = useInstance()
const { dueAsync } = useOnboarding()
const {
  importSheetOpen,
  importFile,
  importFileName,
  chooseVaultFileAsync,
  choosing,
  opening,
  openedAsync,
} = useVaultOpening()
const createSheet = useTemplateRef('createSheet')
const importSheet = useTemplateRef('importSheet')
const unlockSheet = useTemplateRef('unlockSheet')
const linkSheet = useTemplateRef('linkSheet')
const pausedLinks = useTemplateRef('pausedLinks')
/** While a vault is being made, read in, unlocked or opened, nothing else starts beside it, also
 * when the sheet that does it was closed. */
const heldByOthers = computed(
  (): boolean =>
    createSheet.value?.submitting === true ||
    importSheet.value?.submitting === true ||
    unlockSheet.value?.submitting === true ||
    linkSheet.value?.openingLinked === true ||
    choosing.value ||
    opening.value,
)
/** The paused links stay usable while they work themselves: made inert, their passphrase field
 * would lose the focus and a wrong passphrase would leave the keyboard elsewhere. */
const holding = computed(
  (): boolean => heldByOthers.value || pausedLinks.value?.busy === true,
)
const { pausedVaultsAsync } = useDeviceLink()
// A failed read of the vault list shows as a toast.
watch(
  () => store.lastError,
  (message) => {
    if (message) toast.error(message)
  },
)

const createSheetOpen = ref(false)
const linkSheetOpen = ref(false)
const unlockSheetOpen = ref(false)
const selectedName = ref<string | null>(null)
/** Nothing shows before it is known that this page stays: no flash before the onboarding. */
const ready = ref(false)
/** Vaults whose link was paused when the app closed (spec 106). */
const pausedVaults = ref<PausedVaultInfo[]>([])
/** The paused link the person went on with: the link sheet follows it. */
const resumedLink = ref<LinkJoinState | null>(null)
const resumingLink = ref(false)

/** Re-syncs so a vault created or closed by another app process appears without a restart (spec
 * 013 US4, FR-021: this process's own `instance-list-changed` listener above only ever hears
 * about its own local changes). */
useAppReturn(() => {
  void store.syncAsync()
  void readPausedAsync()
})

/** Reads the paused links again; a failure is a toast and the list stays as it was. */
async function readPausedAsync() {
  try {
    pausedVaults.value = await pausedVaultsAsync()
  } catch (e) {
    toast.error(errString(e), {
      id: 'link-paused-read',
    })
  }
}

/** A paused link goes on: the link sheet opens and follows it. */
function onResumed(state: LinkJoinState) {
  resumingLink.value = false
  resumedLink.value = state
  linkSheetOpen.value = true
}

onMounted(async () => {
  // The landing page is outside a vault and must always follow the operating system. This also
  // matters when the user reaches it from a workspace without restarting the webview.
  colorScheme.startSystem()
  let listenerError: unknown
  try {
    await store.startListening()
  } catch (e) {
    listenerError = e
  }

  let activeName: string | null = null
  try {
    activeName = await activeNameAsync()
  } catch (e) {
    listenerError ??= e
  }
  if (activeName) {
    store.setActiveInstance(activeName)
    await navigateTo(`/workspace/${encodeURIComponent(activeName)}`, {
      replace: true,
    })
    return
  }

  try {
    if (await dueAsync()) {
      await navigateTo('/onboarding', { replace: true })
      return
    }
  } catch (e) {
    listenerError ??= e
  }
  ready.value = true

  await store.syncAsync()
  await readPausedAsync()
  if (listenerError !== undefined) {
    store.lastError = errString(listenerError)
  }
})

onBeforeUnmount(() => {
  store.stopListening()
})

/** Opens the unlock sheet for the selected instance. */
function onSelect(name: string) {
  selectedName.value = name
  unlockSheetOpen.value = true
  void store.syncAsync()
}

/** Spec 042 (FR-007): the start page's choice lasts until the app restarts; nothing is stored. */
async function chooseLanguage(value: string) {
  try {
    await language.showAsync(value)
  } catch (error) {
    toast.error(t('landing.languageFailed'), {
      description: errString(error),
    })
  }
}

/** A link finished, but its vault did not open by itself: it is in the list and opens like any
 * other, with the passphrase chosen for it. */
async function onLinked(name: string) {
  resumedLink.value = null
  await store.syncAsync()
  await readPausedAsync()
  onSelect(name)
}
</script>

<template>
  <main
    v-if="ready"
    class="haex-safe-area haex-keyboard-room flex min-h-screen flex-col"
  >
    <!-- Positioned inside the safe area, so the language choice stays below the status bar. -->
    <div
      class="relative flex w-full flex-1 flex-col items-center justify-center gap-6 p-8"
      :class="{ 'opacity-60': holding }"
      data-testid="landing-content"
    >
      <div class="contents" :inert="holding">
        <SettingsSelect
          class="absolute top-4 right-4 w-auto sm:w-36"
          :model-value="activeLanguage"
          :options="languageOptions"
          :aria-label="t('landing.language')"
          choice-label-class="hidden sm:block"
          data-testid="landing-language"
          @update:model-value="chooseLanguage"
        />
        <div class="flex flex-col items-center gap-4">
          <img
            :src="logo"
            alt=""
            aria-hidden="true"
            class="h-28 w-auto select-none sm:h-32"
            draggable="false"
            data-testid="landing-logo"
          />
          <h1
            class="bg-linear-to-r from-primary to-secondary bg-clip-text text-3xl font-black text-transparent"
          >
            {{ t('landing.welcome') }}
          </h1>
        </div>

        <div class="flex flex-col gap-2 w-full max-w-md">
          <UiButton
            class="w-full"
            data-testid="landing-create"
            @click="createSheetOpen = true"
          >
            {{ t('landing.create') }}
          </UiButton>
          <UiButton
            class="w-full"
            variant="outline"
            data-testid="landing-link"
            @click="linkSheetOpen = true"
          >
            {{ t('landing.link') }}
          </UiButton>
          <UiButton
            class="w-full"
            variant="ghost"
            data-testid="landing-import"
            @click="chooseVaultFileAsync"
          >
            {{ t('landing.import') }}
          </UiButton>
        </div>
      </div>

      <div class="contents" :inert="heldByOthers">
        <OnboardingPausedLinks
          ref="pausedLinks"
          :vaults="pausedVaults"
          @resume-started="resumingLink = true"
          @resume-failed="resumingLink = false"
          @resumed="onResumed"
          @changed="readPausedAsync"
        />
      </div>

      <div class="contents" :inert="holding">
        <OnboardingInstancesSelect
          :instances="store.instances"
          @select="onSelect"
        />
      </div>
    </div>

    <OnboardingCreateSheet
      ref="createSheet"
      v-model:open="createSheetOpen"
      @created="openedAsync"
    />

    <OnboardingLinkSheet
      ref="linkSheet"
      v-model:open="linkSheetOpen"
      :resumed="resumedLink"
      :resuming="resumingLink"
      @opened="openedAsync"
      @linked="onLinked"
    />

    <OnboardingImportVaultSheet
      ref="importSheet"
      v-model:open="importSheetOpen"
      :file="importFile"
      :file-name="importFileName"
      @imported="openedAsync"
    />

    <OnboardingUnlockSheet
      ref="unlockSheet"
      v-model:open="unlockSheetOpen"
      :name="selectedName"
      @unlocked="openedAsync"
    />
  </main>
</template>
