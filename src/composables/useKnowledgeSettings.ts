// The knowledge-base settings of haex-brain as the views of "KI → Wissensbasis" read and change
// them (haex-brain T069). Each view names the number fields it edits with `draftsFor`, so that a
// change from elsewhere keeps what is being typed. A change applies on entry (023 FR-021) through
// the guardrail action `settings.knowledge.set`, which no agent can call; Rust checks it again.
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import { onVaultTablesChanged } from '~/composables/useVaultData'
import type { KnowledgeSettings } from '~/types/bindings/KnowledgeSettings'
import type { KnowledgeSettingsView } from '~/types/bindings/KnowledgeSettingsView'

export function useKnowledgeSettings(
  draftsFor: (
    view: KnowledgeSettingsView,
  ) => Record<string, string> = () => ({}),
) {
  const { errString } = useErrorString()
  const setKnowledge = useActionOrThrow('settings.knowledge.set')

  const view = ref<KnowledgeSettingsView | null>(null)
  /** What is typed into each number field. */
  const drafts = ref<Record<string, string>>({})
  const errors = ref<Record<string, string | undefined>>({})

  function show(next: KnowledgeSettingsView) {
    view.value = next
    drafts.value = draftsFor(next)
    errors.value = {}
  }

  async function reloadAsync() {
    try {
      show(await invoke<KnowledgeSettingsView>('brain_settings'))
    } catch (error) {
      toast.error(errString(error))
    }
  }

  onMounted(reloadAsync)

  /** Refresh committed remote settings without replacing values the user is still editing. */
  async function refreshCommittedAsync() {
    if (!view.value) return reloadAsync()
    try {
      const next = await invoke<KnowledgeSettingsView>('brain_settings')
      // Both read after the await: what was typed or saved while the settings loaded counts.
      const before = draftsFor(view.value)
      const inProgress = Object.entries(drafts.value).filter(
        ([field, draft]) => draft !== before[field],
      )
      show(next)
      for (const [field, draft] of inProgress) drafts.value[field] = draft
    } catch (error) {
      toast.error(errString(error))
    }
  }

  onVaultTablesChanged(['preferences'], refreshCommittedAsync)

  /** Changes wait for each other: each one starts from the settings the one before it left. */
  let queue: Promise<unknown> = Promise.resolve()

  /** Sends the settings `change` makes of the ones shown; `false` when that failed (a toast). */
  function changeAsync(
    change: (settings: KnowledgeSettings) => KnowledgeSettings,
    isUnchanged?: (settings: KnowledgeSettings) => boolean,
  ): Promise<boolean> {
    const run = async (): Promise<boolean> => {
      if (!view.value) return false
      const settings = view.value.settings
      if (isUnchanged?.(settings)) return true
      const draftsAtStart = { ...drafts.value }
      const displayedAtStart = draftsFor(view.value)
      const dirtyAtStart = new Set(
        Object.entries(draftsAtStart)
          .filter(([field, draft]) => draft !== displayedAtStart[field])
          .map(([field]) => field),
      )
      const restoreDrafts = (draftsAfterEdit: Record<string, string>) => {
        for (const [field, draft] of Object.entries(draftsAfterEdit)) {
          if (dirtyAtStart.has(field) || draft !== draftsAtStart[field]) {
            drafts.value[field] = draft
          }
        }
      }
      try {
        const next = (await setKnowledge({
          base: settings,
          settings: change(settings),
        })) as KnowledgeSettingsView
        const draftsAfterEdit = { ...drafts.value }
        show(next)
        restoreDrafts(draftsAfterEdit)
        return true
      } catch (error) {
        toast.error(errString(error))
        const draftsAfterEdit = { ...drafts.value }
        await reloadAsync()
        restoreDrafts(draftsAfterEdit)
        return false
      }
    }
    const result = queue.then(run)
    queue = result
    return result
  }

  return { view, drafts, errors, changeAsync }
}
