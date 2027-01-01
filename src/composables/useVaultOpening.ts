import { toast } from 'vue-sonner'
import type { PickedFile } from '@bindings/PickedFile'

/**
 * What the start page and the onboarding share once a vault is there (spec 127): choosing a vault
 * file to import, and going into a vault that was just created, imported or unlocked.
 */
export function useVaultOpening() {
  const { t } = useI18n()
  const { errString } = useErrorString()
  const store = useInstancesStore()
  const language = useLanguage()
  const { pickOneAsync, nameOfAsync } = usePickedFile()

  const importSheetOpen = ref(false)
  const importFile = ref<PickedFile | null>(null)
  const importFileName = ref('')
  /** A vault is there and its workspace is not open yet. */
  const opening = ref(false)

  /** Spec 043 (FR-002a): a vault file from elsewhere, chosen in the system's dialog; the sheet asks
   * for its passphrase. On a desktop the dialog shows `.db` files, on Android every file. */
  async function chooseVaultFileAsync() {
    try {
      const file = await pickOneAsync([
        { name: t('onboarding.import.title'), extensions: ['db'] },
      ])
      if (file === null) return
      importFileName.value = await nameOfAsync(file)
      importFile.value = file
      importSheetOpen.value = true
    } catch (error) {
      toast.error(errString(error))
    }
  }

  /** Makes the vault the active one and opens its workspace. */
  async function openedAsync(name: string) {
    opening.value = true
    store.setActiveInstance(name)
    // Spec 042 (FR-009): the vault's language wins, a vault without one stores the active one. A
    // read error never keeps the vault from opening.
    try {
      await language.loadAsync()
    } catch (error) {
      console.error('[settings] reading the language failed', error)
    }
    try {
      await navigateTo(`/workspace/${encodeURIComponent(name)}`, {
        replace: true,
      })
    } finally {
      opening.value = false
    }
  }

  return {
    importSheetOpen,
    importFile,
    importFileName,
    chooseVaultFileAsync,
    opening,
    openedAsync,
  }
}
