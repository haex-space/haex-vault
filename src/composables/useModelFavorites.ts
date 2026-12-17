/**
 * The model picker's favorites (spec 120 FR-015 to FR-019): the starred model ids, oldest star first,
 * kept once per vault in the preference `chat.model.favorites` (a JSON list, vault scope, so the vault's
 * devices share it; ADR 0001). The state machine is `lib/models/favoritesStore.ts`; this wraps it with
 * the preference read and write, the reactive list and the error toast. State is module-level so every
 * picker shares one list.
 */
import { toast } from 'vue-sonner'
import { onVaultTablesChanged } from '~/composables/useVaultData'
import { usePreferences } from '~/composables/usePreferences'
import { createFavoritesStore } from '~/lib/models/favoritesStore'
import { parseFavorites } from '~/lib/models/pickerOrder'

const PREF_KEY = 'chat.model.favorites'
const SCOPE = { kind: 'vault' } as const

const favorites = ref<readonly string[]>([])
const loaded = ref(false)
let store: ReturnType<typeof createFavoritesStore> | null = null

export function useModelFavorites() {
  const { t } = useI18n()
  const { getPrefAsync, setPrefAsync } = usePreferences()

  store ??= createFavoritesStore({
    read: async () => parseFavorites(await getPrefAsync(SCOPE, PREF_KEY)),
    write: (list) => setPrefAsync(SCOPE, PREF_KEY, JSON.stringify(list)),
    onChange: (list) => {
      favorites.value = list
    },
    onError: () => toast.error(t('chat.composer.modelPicker.favoritesError')),
  })
  const current = store

  /** Reads the stored list; the stars stay locked until a read has succeeded (FR-018). */
  async function loadAsync(): Promise<void> {
    await current.load()
    loaded.value = current.loaded
  }

  // A star set on another device shows without reopening anything (FR-016).
  onVaultTablesChanged(['preferences'], loadAsync)
  // The component-scoped subscription may have ended while every chat tab was closed. Reconcile
  // the singleton on every new consumer before its next whole-list write can miss synced favorites.
  void loadAsync()

  return {
    favorites,
    loaded,
    loadAsync,
    /** Stars or unstars a model; refused until the list has been read. */
    toggleAsync: (modelId: string) => current.toggle(modelId),
  }
}
