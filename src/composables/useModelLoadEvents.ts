/*
 * The model-load events of the chat (spec 002 FR-015b, spec 113): the progress, status and error
 * subscriptions that drop what an older load sent, and the command that skips the checks of a new model.
 * Split from `useChat.ts`.
 */
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type {
  ModelLoadErrorEvent,
  ModelLoadProgressEvent,
  ModelLoadStatusPayload,
} from './useChatTypes'

export function useModelLoadEvents() {
  let latestVaultGeneration: number | null = null
  let latestLoadId = -1

  function acceptsModelLoadEvent(event: {
    vaultGeneration: number
    loadId: number
  }): boolean {
    if (
      latestVaultGeneration === null ||
      event.vaultGeneration > latestVaultGeneration
    ) {
      latestVaultGeneration = event.vaultGeneration
      latestLoadId = event.loadId
      return true
    }
    if (
      event.vaultGeneration < latestVaultGeneration ||
      event.loadId < latestLoadId
    ) {
      return false
    }
    latestLoadId = event.loadId
    return true
  }

  /**
   * Subscribes to `model-load-progress` and returns the unlisten
   * function. Payload carries the semantic phase + parameters; the
   * caller translates the label via `$t('chat.loading.<phase>', ...)`
   * (spec 002 §FR-020 i18n boundary).
   */
  async function onModelLoadProgress(
    handler: (e: ModelLoadProgressEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<ModelLoadProgressEvent>('model-load-progress', (ev) => {
      if (acceptsModelLoadEvent(ev.payload)) handler(ev.payload)
    })
  }

  /** Returns the current model-load state for the active Vault. */
  async function modelLoadStatusAsync(): Promise<ModelLoadStatusPayload | null> {
    const status = await invoke<ModelLoadStatusPayload>('model_load_status')
    const loadId = 'loadId' in status ? status.loadId : -1
    if (
      latestVaultGeneration !== null &&
      (status.vaultGeneration < latestVaultGeneration ||
        (status.vaultGeneration === latestVaultGeneration &&
          loadId < latestLoadId))
    )
      return null
    latestVaultGeneration = status.vaultGeneration
    latestLoadId = loadId
    return status
  }

  /** Ends the checks of the model that is loading; the model is offered at once (spec 113 FR-019). */
  async function skipModelChecksAsync(): Promise<void> {
    await invoke('skip_model_checks')
  }

  /** Subscribes to authoritative model-load snapshots emitted by lifecycle commands. */
  async function onModelLoadStatus(
    handler: (e: ModelLoadStatusPayload) => void,
  ): Promise<UnlistenFn> {
    return await listen<ModelLoadStatusPayload>('model-load-status', (ev) => {
      const payload = ev.payload
      const loadId = 'loadId' in payload ? payload.loadId : -1
      if (
        acceptsModelLoadEvent({
          vaultGeneration: payload.vaultGeneration,
          loadId,
        })
      ) {
        handler(payload)
      }
    })
  }

  /** Subscribes to structured model-load failures. */
  async function onModelLoadError(
    handler: (e: ModelLoadErrorEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<ModelLoadErrorEvent>('model-load-error', (ev) => {
      if (acceptsModelLoadEvent(ev.payload)) handler(ev.payload)
    })
  }

  return {
    onModelLoadProgress,
    modelLoadStatusAsync,
    skipModelChecksAsync,
    onModelLoadStatus,
    onModelLoadError,
  }
}
