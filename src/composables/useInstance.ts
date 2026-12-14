import { invoke } from '@tauri-apps/api/core'
import type { InstanceInfo } from '@bindings/InstanceInfo'
import type { CreateInstanceArgs } from '@bindings/CreateInstanceArgs'
import type { CreateInstanceResult } from '@bindings/CreateInstanceResult'
import type { OpenInstanceArgs } from '@bindings/OpenInstanceArgs'
import type { ImportInstanceArgs } from '@bindings/ImportInstanceArgs'
import type { ChangePassphraseArgs } from '@bindings/ChangePassphraseArgs'
import type { DeleteInstanceArgs } from '@bindings/DeleteInstanceArgs'
import type { WmSession } from '../lib/wm/session.ts'

/**
 * Thin wrapper around the Tauri command surface. Each function is a
 * one-shot `invoke()` that re-throws typed HaexError on failure.
 */
export function useInstance() {
  async function activeNameAsync(): Promise<string | null> {
    return await invoke<string | null>('active_instance_name')
  }

  async function listAsync(): Promise<InstanceInfo[]> {
    return await invoke<InstanceInfo[]>('list_instances')
  }

  async function createAsync(
    args: CreateInstanceArgs,
  ): Promise<CreateInstanceResult> {
    return await invoke<CreateInstanceResult>('create_instance', { args })
  }

  async function openAsync(args: OpenInstanceArgs): Promise<InstanceInfo> {
    return await invoke<InstanceInfo>('open_instance', { args })
  }

  /** Spec 043: copies a chosen vault file into the app's storage and opens the copy. */
  async function importAsync(
    args: ImportInstanceArgs,
  ): Promise<CreateInstanceResult> {
    return await invoke<CreateInstanceResult>('import_instance', { args })
  }

  /** Spec 001 US6: deletes a vault that is not open from this device for good. */
  async function deleteAsync(args: DeleteInstanceArgs): Promise<void> {
    await invoke('delete_instance', { args })
  }

  async function closeAsync(session: WmSession | null = null): Promise<void> {
    await invoke('close_instance', { args: { session } })
  }

  /** Spec 042: re-keys the active vault on this device; not an action, so no agent can call it. */
  async function changePassphraseAsync(
    args: ChangePassphraseArgs,
  ): Promise<void> {
    await invoke('change_vault_passphrase', { args })
  }

  return {
    activeNameAsync,
    listAsync,
    createAsync,
    openAsync,
    importAsync,
    deleteAsync,
    closeAsync,
    changePassphraseAsync,
  }
}
