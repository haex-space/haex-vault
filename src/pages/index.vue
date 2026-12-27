<script setup lang="ts">
import type { LinkJoinState } from '@bindings/LinkJoinState'
import type { PausedVaultInfo } from '@bindings/PausedVaultInfo'
import type { PickedFile } from '@bindings/PickedFile'
import { toast } from 'vue-sonner'
import logo from '~/assets/branding/haex-vault-logo.webp'

const { t } = useI18n()
const colorScheme = useColorScheme()
const language = useLanguage()
const { language: activeLanguage, options: languageOptions } = language
const store = useInstancesStore()
const { activeNameAsync } = useInstance()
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
const importSheetOpen = ref(false)
const selectedName = ref<string | null>(null)
const { pickOneAsync, nameOfAsync } = usePickedFile()
/** Vaults whose link was paused when the app closed (spec 106). */
const pausedVaults = ref<PausedVaultInfo[]>([])
/** The paused link the person went on with: the link sheet follows it. */
const resumedLink = ref<LinkJoinState | null>(null)
const resumingLink = ref(false)
const importFile = ref<PickedFile | null>(null)
const importFileName = ref('')

/** Re-syncs so a vault created or closed by another app process appears without a restart (spec
 * 013 US4, FR-021: this process's own `instance-list-changed` listener above only ever hears
 * about its own local changes). */
function onFocusOrVisible() {
  if (document.visibilityState === 'visible') {
    void store.syncAsync()
    void readPausedAsync()
  }
}

/** Reads the paused links again; a failure is a toast and the list stays as it was. */
async function readPausedAsync() {
  try {
    pausedVaults.value = await pausedVaultsAsync()
  } catch (e) {
    toast.error(e instanceof Error ? e.message : String(e), {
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
  window.addEventListener('focus', onFocusOrVisible)
  document.addEventListener('visibilitychange', onFocusOrVisible)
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

  await store.syncAsync()
  await readPausedAsync()
  if (listenerError !== undefined) {
    store.lastError =
      listenerError instanceof Error
        ? listenerError.message
        : String(listenerError)
  }
})

onBeforeUnmount(() => {
  store.stopListening()
  window.removeEventListener('focus', onFocusOrVisible)
  document.removeEventListener('visibilitychange', onFocusOrVisible)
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
      description: error instanceof Error ? error.message : String(error),
    })
  }
}

/** Spec 042 (FR-009): the vault's language wins, a vault without one stores the active one. A read
 * error never keeps the vault from opening. */
async function applyVaultLanguageAsync() {
  try {
    await language.loadAsync()
  } catch (error) {
    console.error('[settings] reading the language failed', error)
  }
}

/** Activates a newly created instance and opens its workspace-landing. */
async function onCreated(name: string) {
  store.setActiveInstance(name)
  await applyVaultLanguageAsync()
  await navigateTo(`/workspace/${encodeURIComponent(name)}`, { replace: true })
}

/** A link finished, but its vault did not open by itself: it is in the list and opens like any
 * other, with the passphrase chosen for it. */
async function onLinked(name: string) {
  resumedLink.value = null
  await store.syncAsync()
  await readPausedAsync()
  onSelect(name)
}

/** Spec 043 (FR-002a): a vault file from elsewhere, chosen in the system's dialog; the sheet asks
 * for its passphrase. On a desktop the dialog shows `.db` files, on Android every file. */
async function chooseVaultFileAsync() {
  const file = await pickOneAsync([
    { name: t('onboarding.import.title'), extensions: ['db'] },
  ])
  if (file === null) return
  importFileName.value = await nameOfAsync(file)
  importFile.value = file
  importSheetOpen.value = true
}

/** Activates an unlocked instance and opens its workspace-landing. */
async function onUnlocked(name: string) {
  store.setActiveInstance(name)
  await applyVaultLanguageAsync()
  await navigateTo(`/workspace/${encodeURIComponent(name)}`, { replace: true })
}
</script>

<template>
  <main class="haex-safe-area haex-keyboard-room flex min-h-screen flex-col">
    <!-- Positioned inside the safe area, so the language choice stays below the status bar. -->
    <div
      class="relative flex w-full flex-1 flex-col items-center justify-center gap-6 p-8"
    >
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

      <OnboardingPausedLinks
        :vaults="pausedVaults"
        @resume-started="resumingLink = true"
        @resume-failed="resumingLink = false"
        @resumed="onResumed"
        @changed="readPausedAsync"
      />

      <OnboardingInstancesSelect
        :instances="store.instances"
        @select="onSelect"
      />
    </div>

    <OnboardingCreateSheet
      v-model:open="createSheetOpen"
      @created="onCreated"
    />

    <OnboardingLinkSheet
      v-model:open="linkSheetOpen"
      :resumed="resumedLink"
      :resuming="resumingLink"
      @opened="onUnlocked"
      @linked="onLinked"
    />

    <OnboardingImportVaultSheet
      v-model:open="importSheetOpen"
      :file="importFile"
      :file-name="importFileName"
      @imported="onUnlocked"
    />

    <OnboardingUnlockSheet
      v-model:open="unlockSheetOpen"
      :name="selectedName"
      @unlocked="onUnlocked"
    />
  </main>
</template>
