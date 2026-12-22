// The list of a provider's models in its view (spec 121 FR-020), as pure functions: the filter, the
// counts and the order. Favorites first, then the other shown models by kind, then the hidden ones in
// a group of their own. `scripts/check-provider-models.ts` proves them. Relative `.ts` imports only.
import {
  groupByKind,
  type DescribedCapabilities,
  type ModelKind,
} from '../models/servers.ts'

/** What the list needs of a model. */
export interface ListedModel {
  id: string
  name: string
  hidden: boolean
  userAdded: boolean
  capabilities?: DescribedCapabilities | null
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

export type ModelSectionKey =
  | { section: 'favorites' }
  | { section: 'kind'; kind: ModelKind }
  | { section: 'hidden' }

export interface ModelSection<T extends ListedModel = ListedModel> {
  key: ModelSectionKey
  models: T[]
}

/** The sections of the list, without empty ones: the starred shown models, the other shown models
 * by kind, the hidden ones last. A hidden favorite stays starred but is listed with the hidden. */
export function modelSections<T extends ListedModel>(
  models: readonly T[],
  favorites: ReadonlySet<string>,
): ModelSection<T>[] {
  const shown = models.filter((m) => !m.hidden)
  const starred = shown.filter((m) => favorites.has(m.id))
  const rest = shown.filter((m) => !favorites.has(m.id))
  const sections: ModelSection<T>[] = []
  if (starred.length > 0)
    sections.push({ key: { section: 'favorites' }, models: starred })
  for (const group of groupByKind(rest)) {
    sections.push({
      key: { section: 'kind', kind: group.kind },
      models: group.models,
    })
  }
  const hidden = models.filter((m) => m.hidden)
  if (hidden.length > 0)
    sections.push({ key: { section: 'hidden' }, models: hidden })
  return sections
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
