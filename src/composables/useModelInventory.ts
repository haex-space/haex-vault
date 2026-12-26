import { computed, ref } from 'vue'
import type {
  InstalledModel,
  ModelCapabilities,
  useModels,
} from '~/composables/useModels'
import { kindOf } from '~/lib/models/servers'
import type { ModelGroup } from '~/lib/models/types'
import type { CatalogEntryWithFit, useCatalog } from '~/composables/useCatalog'
import type {
  Provider,
  ProviderModel,
  useProviders,
} from '~/composables/useProviders'

export type { ModelGroup, ModelEntry } from '~/lib/models/types'

/** The subset of vue-i18n's `t` this module needs. */
export type Translate = (key: string, named?: Record<string, unknown>) => string

/**
 * The `cli_delegate` vendors (spec 007-cli-delegate, spec 096). Always shown in
 * the picker, connected or not — unlike `api_key` providers, which only
 * appear once a row (and models) exist, a delegate vendor is a fixed,
 * known option the user can discover before ever connecting one
 * (spec.md FR-004, Acceptance Scenario 2).
 */
const DELEGATE_VENDORS = ['claude', 'codex', 'abacusai'] as const

export interface ModelInventoryDeps {
  models: ReturnType<typeof useModels>
  catalog: ReturnType<typeof useCatalog>
  providers: ReturnType<typeof useProviders>
  t: Translate
  errString: (error: unknown) => string
  /** Reports a non-fatal failure through the owning store's error state. */
  setError: (message: string) => void
  /** Whether this device runs CLI delegates (spec 043 FR-016); without them the picker shows none. */
  cliDelegates?: () => boolean
  /** The active local model: the only local one the picker offers. */
  activeLocalModelId: () => string | null
  /**
   * Whether each delegate vendor's tool is installed in the open vault (spec 094), by vendor.
   * Without it, or when it fails, nothing is known and no delegate is marked as missing its tool.
   */
  cliToolInstalled?: () => Promise<Record<string, boolean>>
  /**
   * The delegate vendors whose installed version is not started (spec 122 FR-011). Without it, or
   * when it fails, none is marked (the request itself is refused all the same).
   */
  cliToolRefused?: () => Promise<string[]>
  /**
   * The delegate vendors that are not offered because it is not yet shown that every tool of
   * theirs asks before it acts (spec 096 plan D6, FR-010). Without it, or when it fails, none is
   * held back here (the request itself is refused all the same).
   */
  approvalsUnverified?: () => Promise<string[]>
}

/**
 * Installed/catalog/provider model lists and the picker's grouping over
 * them, extracted from `useModelsStore` (spaex 500-LoC boundary). Takes its
 * collaborators as parameters instead of calling Nuxt auto-imports, so the
 * store stays the only place that wires composables together.
 */
export function useModelInventory(deps: ModelInventoryDeps) {
  const { models, catalog, providers, t, errString, setError } = deps
  const delegatesHere = () => deps.cliDelegates?.() ?? true

  const installedModels = ref<InstalledModel[]>([])
  const catalogEntries = ref<CatalogEntryWithFit[]>([])
  const providerList = ref<Provider[]>([])
  const providerModels = ref<Record<string, ProviderModel[]>>({})
  /** Per vendor whether the vault has the tool; `null` until known (then nothing is hidden). */
  const toolInstalled = ref<Record<string, boolean> | null>(null)
  const toolMissing = (vendor: string) =>
    toolInstalled.value !== null && toolInstalled.value[vendor] === false
  const refusedVendors = ref<string[]>([])
  /** The delegate vendors held back until their approvals are verified (spec 096 D6). */
  const unverifiedVendors = ref<string[]>([])
  const approvalStatusKnown = ref(false)

  // A connected `cli_delegate` provider's one cached model
  // (`refreshProviders` below) already lands in `providerModels`, the
  // same way an `api_key` provider's models do — so this check needs no
  // separate delegate-specific case.
  // Only a text model is a choice in the chat (see `modelGroups`): a provider that lists nothing
  // but image or audio models leaves the chat without one, so the setup panel must show. A hidden
  // model still counts: the person chose to hide it, and the setup panel would replace the
  // transcript of a chat that still uses it (spec 121 FR-021).
  const noModelsInstalled = computed(
    () =>
      installedModels.value.length === 0 &&
      Object.values(providerModels.value).every((list) =>
        list.every((m) => kindOf(m.capabilities) !== 'text'),
      ),
  )

  const isHeldBack = (p: Provider) =>
    p.kind === 'cli_delegate' &&
    (!approvalStatusKnown.value ||
      unverifiedVendors.value.includes(p.adapter ?? ''))

  /** What replaces the name of a delegate's model that cannot be chosen. */
  const heldBack = (p: Provider) => {
    if (refusedVendors.value.includes(p.adapter ?? '')) {
      return { name: t('chat.model.delegateVersionRefused'), disabled: true }
    }
    return isHeldBack(p)
      ? { name: t('chat.model.delegateApprovalsUnverified'), disabled: true }
      : {}
  }

  /** Groups selectable models by provider for the picker's <optgroup>. */
  const modelGroups = computed<ModelGroup[]>(() => {
    // Of the installed local models only the active one is in memory, so only it is a choice;
    // the settings activate another one.
    const activeLocal = installedModels.value.filter(
      (m) => m.id === deps.activeLocalModelId(),
    )
    const localGroup: ModelGroup | null =
      activeLocal.length > 0
        ? {
            providerId: 'local',
            providerName: t('chat.model.local'),
            vendor: 'local',
            models: activeLocal.map((m) => ({
              id: m.id,
              name: m.name,
            })),
          }
        : null

    // A connected `cli_delegate` provider gets real cached model rows
    // (`<providerId>:<remoteId>`) via the same `list_models`/
    // `replace_provider_models` refresh path `api_key` providers already
    // use (`providers/mod.rs::compose_model_row`,
    // `adapters/cli_delegate/mod.rs::list_models`) — so it flows through
    // `remoteGroups` unchanged, no separate synthesis needed for the
    // connected case. Claude's rows come straight from Anthropic's own
    // `/v1/models` API (e.g. `<uuid>:claude-opus-5`), Codex still gets one
    // synthetic `<uuid>:codex` row.
    const remoteGroups = providerList.value
      .filter(
        (p) =>
          p.enabled &&
          (p.kind === 'api_key' ||
            (p.kind === 'cli_delegate' &&
              p.hasCredentials &&
              delegatesHere() &&
              !toolMissing(p.adapter ?? ''))),
      )
      .map<ModelGroup>((p) => ({
        providerId: p.id,
        providerName: p.name,
        // The icon key of a CLI delegate is its adapter; an API-key provider has none.
        ...(p.kind === 'cli_delegate' && p.adapter
          ? { vendor: p.adapter }
          : {}),
        // The chat answers in text: a model that produces images or audio is no choice here
        // (spec 012 FR-024); the provider's settings page lists it.
        // A model the person hid is no choice either (spec 121 FR-021); a provider left with none
        // has no group, so the picker's rail omits it (FR-024).
        models: (providerModels.value[p.id] ?? [])
          .filter((m) => kindOf(m.capabilities) === 'text' && !m.hidden)
          .map((m) => ({
            id: m.id,
            name: m.name,
            // A delegate whose approvals are not verified cannot be chosen (spec 096 FR-010).
            ...heldBack(p),
          })),
      }))
      .filter((g) => g.models.length > 0)

    // Unlike `api_key`, a `cli_delegate` vendor the user hasn't connected
    // yet has no `providers` row at all — nothing for `remoteGroups`
    // above to find. Shown anyway, disabled, so it's discoverable
    // (spec.md FR-004, Acceptance Scenario 2); connecting happens from
    // Settings (tasks.md T027), not from this picker.
    const notConnectedDelegateGroups: ModelGroup[] = DELEGATE_VENDORS.filter(
      (vendor) =>
        delegatesHere() &&
        !toolMissing(vendor) &&
        !providerList.value.some(
          (p) =>
            p.kind === 'cli_delegate' &&
            p.adapter === vendor &&
            p.hasCredentials,
        ),
    ).map((vendor) => {
      const label = t(`chat.model.delegate.${vendor}`)
      return {
        providerId: `delegate-${vendor}`,
        providerName: label,
        vendor,
        models: [
          {
            id: `delegate-${vendor}:not-connected`,
            name: refusedVendors.value.includes(vendor)
              ? t('chat.model.delegateVersionRefused')
              : unverifiedVendors.value.includes(vendor)
                ? t('chat.model.delegateApprovalsUnverified')
                : t('chat.model.delegateNotConnected'),
            disabled: true,
          },
        ],
      }
    })

    // A vendor whose tool the vault does not have (spec 094): the entry cannot be chosen as a
    // model, and picking it opens the Settings page where the tool is installed
    // (`isNotInstalledEntry`).
    const notInstalledDelegateGroups: ModelGroup[] = DELEGATE_VENDORS.filter(
      (vendor) => delegatesHere() && toolMissing(vendor),
    ).map((vendor) => ({
      providerId: `delegate-${vendor}`,
      providerName: t(`chat.model.delegate.${vendor}`),
      vendor,
      models: [
        {
          id: `delegate-${vendor}:not-installed`,
          name: t('chat.model.delegateNotInstalled'),
        },
      ],
    }))

    const tail = [...notInstalledDelegateGroups, ...notConnectedDelegateGroups]
    return localGroup
      ? [localGroup, ...remoteGroups, ...tail]
      : [...remoteGroups, ...tail]
  })

  /** Looks up a picker entry's friendly name across every group. */
  function findModelName(id: string): string {
    for (const group of modelGroups.value) {
      const found = group.models.find((m) => m.id === id)
      if (found) return found.name
    }
    // An installed local model that is not active is no choice in the picker, but has a name; so
    // has a hidden one that a chat still uses (spec 121 FR-021).
    for (const list of Object.values(providerModels.value)) {
      const hidden = list.find((m) => m.id === id)
      if (hidden) return hidden.name
    }
    return installedModels.value.find((m) => m.id === id)?.name ?? id
  }

  /**
   * The cached capabilities of one picker model, straight from the lists the
   * store already fetched — no IPC and no second cache. `undefined` means no
   * row matches (nothing selected, lists still loading, the disabled
   * "not connected" placeholder); `null` means a row exists whose
   * capabilities are not determined.
   */
  function capabilitiesFor(
    modelId: string,
  ): ModelCapabilities | null | undefined {
    const installed = installedModels.value.find((m) => m.id === modelId)
    if (installed) return installed.capabilities ?? null
    for (const list of Object.values(providerModels.value)) {
      const found = list.find((m) => m.id === modelId)
      if (found) return found.capabilities ?? null
    }
    return undefined
  }

  /** Refreshes the installed models and their catalog metadata together. */
  async function refreshInstalledAndCatalog() {
    installedModels.value = await models.listInstalledAsync()
    catalogEntries.value = await catalog.listAsync()
  }

  /** Counts the calls of `refreshProviders`; only the newest call commits its result. */
  let providerRefreshGeneration = 0

  /**
   * Refreshes the provider list and re-fetches api_key/cli_delegate model
   * caches. Each provider's fetch is isolated: one provider being
   * unreachable (expired delegate token, network blip) must not blank out
   * every other provider's already-known models or abort the caller's
   * broader `initialize()` sequence.
   */
  async function refreshProviders() {
    // Direct callers are not serialised by the event hub: an older call that finishes after a
    // newer one (a model list read just before its provider was switched off) must not write
    // its stale lists over the newer ones.
    const generation = ++providerRefreshGeneration
    const listed = await providers.listAsync()
    if (generation !== providerRefreshGeneration) return
    providerList.value = listed
    // A provider that is switched off or signed out offers no model (spec 121 FR-010, FR-013);
    // its row stays in `providerList` so a message it once answered still names it.
    const relevant = providerList.value.filter(
      (p) =>
        p.enabled &&
        (p.kind === 'api_key' ||
          (p.kind === 'cli_delegate' && p.hasCredentials)),
    )
    const next: Record<string, ProviderModel[]> = {}
    const results = await Promise.allSettled(
      relevant.map(async (p) => {
        next[p.id] = await providers.listModelsAsync(p.id)
      }),
    )
    // A provider whose fetch failed this round keeps its last-known models
    // instead of being blanked out — `next` only ever holds currently
    // relevant providers, so one no longer connected still drops out below.
    for (const p of relevant) {
      if (!(p.id in next)) next[p.id] = providerModels.value[p.id] ?? []
    }
    const failure = results.find((r) => r.status === 'rejected') as
      PromiseRejectedResult | undefined
    if (generation !== providerRefreshGeneration) return
    if (failure) setError(errString(failure.reason))
    providerModels.value = next
    // Which tools the vault has: unknown (nothing is hidden) when the question cannot be asked.
    try {
      toolInstalled.value = (await deps.cliToolInstalled?.()) ?? null
    } catch {
      toolInstalled.value = null
    }
    try {
      refusedVendors.value = (await deps.cliToolRefused?.()) ?? []
    } catch {
      refusedVendors.value = []
    }
    try {
      const result = await deps.approvalsUnverified?.()
      if (result !== undefined) {
        unverifiedVendors.value = result
        approvalStatusKnown.value = true
      }
    } catch {
      // Keep delegate models held back until the first successful response, then preserve the
      // last verified posture when a later refresh fails.
    }
  }

  return {
    installedModels,
    catalogEntries,
    providerList,
    providerModels,
    noModelsInstalled,
    modelGroups,
    findModelName,
    capabilitiesFor,
    refreshInstalledAndCatalog,
    refreshProviders,
  }
}
