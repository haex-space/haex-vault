// The model list the composer's picker shows (spec 120). One definition for the inventory that builds
// it, the search and ordering that read it and the components that render it. Pure: no Vue import, so
// the scripts under `scripts/` load it with Node type stripping.

/** One choice in the model list. `disabled` marks an entry that cannot be chosen (spec 096 FR-010). */
export type ModelEntry = {
  id: string
  name: string
  disabled?: boolean
}

/**
 * The models of one provider. `vendor` is the icon key: `'local'` for the local group, the delegate
 * adapter (`claude`, `codex`, `abacusai`) for a CLI delegate, unset for an API-key provider.
 */
export type ModelGroup = {
  providerId: string
  providerName: string
  vendor?: string
  models: ModelEntry[]
}
