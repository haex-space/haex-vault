import { invoke } from '@tauri-apps/api/core'
import type { ContactsDuplicatePairArg } from '@bindings/ContactsDuplicatePairArg'
import type { ContactsDuplicatesMergeArgs } from '@bindings/ContactsDuplicatesMergeArgs'
import type { DuplicatesOverview } from '@bindings/DuplicatesOverview'

/** "Merge duplicates" (spec 119): thin `invoke` wrappers; the decisions live in `lib/contacts/duplicates.ts`. */
export function useContactsDuplicates() {
  const listAsync = () => invoke<DuplicatesOverview>('contacts_duplicates_list')
  /** Returns how many contacts merged away. */
  const mergeAsync = (args: ContactsDuplicatesMergeArgs) =>
    invoke<number>('contacts_duplicates_merge', { args })
  const keepApartAsync = (args: ContactsDuplicatePairArg) =>
    invoke('contacts_duplicates_keep_apart', { args })
  return { listAsync, mergeAsync, keepApartAsync }
}
