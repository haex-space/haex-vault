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
  /** The system's file dialog is on its way: what it returns opens the import sheet. */
  const choosing = ref(false)

  /** Spec 043 (FR-002a): a vault file from elsewhere, chosen in the system's dialog; the sheet asks
   * for its passphrase. On a desktop the dialog shows `.db` files, on Android every file. */
  async function chooseVaultFileAsync() {
    choosing.value = true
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
    } finally {
      choosing.value = false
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
    } catch (error) {
      // The vault is open by now; without a word the page would just stand there.
      toast.error(errString(error))
    } finally {
      opening.value = false
    }
  }

  return {
    importSheetOpen,
    importFile,
    importFileName,
    chooseVaultFileAsync,
    choosing,
    opening,
    openedAsync,
  }
}
