// The list of a provider's models in its view (spec 121 FR-020), as pure functions: the filter and
// the counts. The order is the stored one (by name): neither a star nor the switch moves a model.
// `scripts/check-provider-models.ts` proves them. Relative `.ts` imports only.
/** What the list needs of a model. */
export interface ListedModel {
  id: string
  name: string
  hidden: boolean
  userAdded: boolean
}

/** The models whose name or identifier holds every word of `query`, case ignored; an empty query
 * keeps all. The identifier is shown without the provider's id in front of it. */
export function filterModels<T extends { id: string; name: string }>(
  models: readonly T[],
  query: string,
): T[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  if (words.length === 0) return [...models]
  return models.filter((model) => {
    const text = `${model.name} ${remoteId(model.id)}`.toLowerCase()
    return words.every((word) => text.includes(word))
  })
}

/** The identifier a provider knows a model under: the stored id without `<provider id>:`. */
export function remoteId(modelId: string): string {
  const at = modelId.indexOf(':')
  return at === -1 ? modelId : modelId.slice(at + 1)
}

export interface ModelCounts {
  total: number
  favorites: number
  hidden: number
}

/** Counts over the whole list, not the filtered one: the filter narrows what is shown. */
export function modelCounts(
  models: readonly ListedModel[],
  favorites: ReadonlySet<string>,
): ModelCounts {
  return {
    total: models.length,
    favorites: models.filter((m) => favorites.has(m.id)).length,
    hidden: models.filter((m) => m.hidden).length,
  }
}

/** The ids "Enable all" and "Disable all" act on: what the filter shows, which still is hidden or
 * shown respectively. */
export function idsToSwitch(
  models: readonly ListedModel[],
  hide: boolean,
): string[] {
  return models.filter((m) => m.hidden !== hide).map((m) => m.id)
}

/** Why an identifier cannot be added, or `null`: empty, or already in the list (FR-023). */
export type AddProblem = 'empty' | 'listed'

export function addProblem(
  identifier: string,
  models: readonly { id: string }[],
): AddProblem | null {
  const wanted = identifier.trim()
  if (wanted === '') return 'empty'
  return models.some((m) => remoteId(m.id) === wanted) ? 'listed' : null
}
