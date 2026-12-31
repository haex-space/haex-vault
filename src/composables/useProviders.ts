import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { ModelCapabilities } from '~/composables/useModels'
import { rememberAccountNames } from '~/lib/providers/accountNames'

export type ProviderKind = 'local' | 'api_key' | 'cli_delegate'

export type DelegateVendor = 'claude' | 'codex' | 'abacusai'

export interface Provider {
  id: string
  kind: ProviderKind
  adapter: string | null
  name: string
  baseUrl: string | null
  hasCredentials: boolean
  createdAt: number
  /** False while the provider is switched off (spec 121 FR-013). */
  enabled: boolean
  /** The name the person chose (spec 121 FR-014); `name` already is the one to show. */
  displayName: string | null
  /** The name the provider was given: the default of an empty display name. */
  defaultName: string
}

export interface AddProviderArgs {
  kind: ProviderKind
  name: string
  adapter?: string
  baseUrl?: string
  apiKey?: string
}

/**
 * Result of an [`add_provider`] call. The provider is always inserted
 * on success; `refreshError` reports the auto-refresh outcome for
 * `api_key` providers — a non-null value means the row exists but
 * the model list could not be populated, so the frontend should toast
 * `refreshError` and let the operator retry [`refreshModelsAsync`].
 */
export interface AddProviderResult {
  provider: Provider
  modelCount: number | null
  refreshError: string | null
}

/** What to change on an OpenAI-compatible endpoint (spec 121 FR-017); a field left out stays. The
 * key goes in and never comes back (FR-018). */
export interface SetProviderConnectionArgs {
  providerId: string
  baseUrl?: string
  apiKey?: string
  clearKey?: boolean
}

export interface ProviderModel {
  id: string
  name: string
  providerId: string
  contextWindow: number | null
  capabilities: ModelCapabilities | null
  /** The person hid it from every offer (spec 121 FR-020); it stays in the list. */
  hidden: boolean
  /** The person added it by its identifier; a refresh keeps it (FR-023). */
  userAdded: boolean
}

/** What the user states about a model of an OpenAI-compatible server (spec 055 FR-019); a field
 * left out is not stated, both left out withdraw the statement. */
export interface SetModelCapabilitiesArgs {
  modelId: string
  acceptsImages?: boolean
  effortLevels?: string[]
}

export interface RefreshProviderModelsResult {
  providerId: string
  modelCount: number
  fetchedAt: number
}

export interface ConnectCliDelegateArgs {
  vendor: DelegateVendor
  name: string
  /** The account to sign in; without it the sign-in is for a new one (spec 128). */
  providerId?: string
  /** The e-mail address of the account; `abacusai` signs in with it (spec 096). */
  email?: string
}

/**
 * Result of [`connectCliDelegateAsync`]. `codex` completes the whole flow
 * in one call and returns `'connected'`; `claude` needs a real pty and a
 * paste-back authorization code (research.md §5), so it returns
 * `'awaiting_code'` and the flow is completed by
 * [`submitCliDelegateCodeAsync`].
 */
export type ConnectCliDelegateResult =
  | { status: 'awaiting_code'; vendor: DelegateVendor }
  | { status: 'connected'; provider: Provider }

export interface SubmitCliDelegateCodeArgs {
  code: string
}

/** Progress during `connectCliDelegateAsync`/`submitCliDelegateCodeAsync`.
 * `awaitingCode` is Claude-specific (contracts/tauri-commands.md); Codex
 * never emits it since its own process polls instead of taking a pasted
 * code back. */
export interface DelegateConnectProgressEvent {
  vendor: DelegateVendor
  /** The account signed in to; on success the one that was written. */
  providerId?: string
  status: 'awaiting_browser' | 'awaiting_code' | 'success' | 'error'
  url?: string
  code?: string
  message?: string
}

/**
 * Provider CRUD + refresh. `addAsync` auto-refreshes the model list
 * for `api_key` providers as part of the same round trip; explicit
 * [`refreshModelsAsync`] is available for re-fetching later.
 */
export function useProviders() {
  /** Lists every provider configured for the active instance. */
  async function listAsync(): Promise<Provider[]> {
    const providers = await invoke<Provider[]>('list_providers')
    rememberAccountNames(providers)
    return providers
  }

  /** Adds a provider to the active instance. */
  async function addAsync(args: AddProviderArgs): Promise<AddProviderResult> {
    return await invoke<AddProviderResult>('add_provider', { args })
  }

  /** Deletes a provider from the active instance. */
  async function deleteAsync(id: string): Promise<void> {
    await invoke('delete_provider', { id })
  }

  /** Switches a provider on or off; its key, models, grants and memberships are kept. */
  async function setEnabledAsync(
    providerId: string,
    enabled: boolean,
  ): Promise<void> {
    await invoke('set_provider_enabled', { providerId, enabled })
  }

  /** Sets the name a provider is shown under; an empty name clears it. */
  async function setDisplayNameAsync(
    providerId: string,
    displayName: string | null,
  ): Promise<void> {
    await invoke('set_provider_display_name', { providerId, displayName })
  }

  /** Changes an endpoint's address and/or key and reads its models again; a failed read is `refreshError`. */
  async function setConnectionAsync(
    args: SetProviderConnectionArgs,
  ): Promise<AddProviderResult> {
    return await invoke<AddProviderResult>('set_provider_connection', { args })
  }

  /** Hides or shows models of one provider; hidden models stay listed and are offered nowhere. */
  async function setModelsHiddenAsync(
    providerId: string,
    modelIds: string[],
    hidden: boolean,
  ): Promise<void> {
    await invoke('set_provider_models_hidden', { providerId, modelIds, hidden })
  }

  /** Adds a model by the identifier its provider knows it under; the name is optional. */
  async function addModelAsync(
    providerId: string,
    modelId: string,
    name?: string,
  ): Promise<ProviderModel> {
    return await invoke<ProviderModel>('add_provider_model', {
      providerId,
      modelId,
      name: name ?? null,
    })
  }

  /** Renames a model the person added. */
  async function renameModelAsync(
    modelId: string,
    name: string,
  ): Promise<void> {
    await invoke('rename_provider_model', { modelId, name })
  }

  /** Removes a model the person added. */
  async function removeModelAsync(modelId: string): Promise<void> {
    await invoke('remove_provider_model', { modelId })
  }

  /** Signs a subscription account out: its credentials and cached models go, the row and program stay. */
  async function signOutCliDelegateAsync(providerId: string): Promise<void> {
    await invoke('sign_out_cli_delegate', { providerId })
  }

  /** Re-fetches the given provider's model list and replaces its cache. */
  async function refreshModelsAsync(
    providerId: string,
  ): Promise<RefreshProviderModelsResult> {
    return await invoke<RefreshProviderModelsResult>(
      'refresh_provider_models',
      {
        providerId,
      },
    )
  }

  /** Reads the cached models for one provider. Does not trigger a fetch. */
  async function listModelsAsync(providerId: string): Promise<ProviderModel[]> {
    return await invoke<ProviderModel[]>('list_provider_models', { providerId })
  }

  /** Stores what the user states about a model; returns the record every reader now sees. */
  async function setModelCapabilitiesAsync(
    args: SetModelCapabilitiesArgs,
  ): Promise<ModelCapabilities> {
    return await invoke<ModelCapabilities>('set_model_user_capabilities', {
      args,
    })
  }

  /**
   * Starts a `cli_delegate` connect flow. For `codex` this resolves once
   * fully connected; for `claude` it resolves as soon as the OAuth URL is
   * known and must be followed by {@link submitCliDelegateCodeAsync}.
   */
  async function connectCliDelegateAsync(
    args: ConnectCliDelegateArgs,
  ): Promise<ConnectCliDelegateResult> {
    return await invoke<ConnectCliDelegateResult>('connect_cli_delegate', {
      args,
    })
  }

  /** Stops a sign-in that waits for the person in the browser (the dialog was closed). */
  async function cancelConnectCliDelegateAsync(
    vendor: DelegateVendor,
  ): Promise<void> {
    await invoke('cancel_cli_delegate_connect', { vendor })
  }

  /**
   * The delegate vendors that are not offered under the approving posture because it is not yet
   * shown that every tool of theirs asks first (spec 096 plan D6, FR-010).
   */
  async function unverifiedApprovalsAsync(): Promise<DelegateVendor[]> {
    return invoke<DelegateVendor[]>('cli_delegate_unverified_approvals')
  }

  /** Completes a Claude connect flow with the code copied from the browser. */
  async function submitCliDelegateCodeAsync(
    args: SubmitCliDelegateCodeArgs,
  ): Promise<Provider> {
    return await invoke<Provider>('submit_cli_delegate_code', { args })
  }

  /** Subscribes to connect-flow progress; call the returned unlisten on unmount. */
  async function onDelegateConnectProgress(
    handler: (event: DelegateConnectProgressEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<DelegateConnectProgressEvent>(
      'delegate-connect-progress',
      (event) => handler(event.payload),
    )
  }

  return {
    listAsync,
    addAsync,
    deleteAsync,
    setEnabledAsync,
    signOutCliDelegateAsync,
    setDisplayNameAsync,
    setConnectionAsync,
    setModelsHiddenAsync,
    addModelAsync,
    renameModelAsync,
    removeModelAsync,
    refreshModelsAsync,
    listModelsAsync,
    setModelCapabilitiesAsync,
    connectCliDelegateAsync,
    cancelConnectCliDelegateAsync,
    unverifiedApprovalsAsync,
    submitCliDelegateCodeAsync,
    onDelegateConnectProgress,
  }
}
