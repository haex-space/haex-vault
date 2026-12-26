import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { InstanceInfo } from '@bindings/InstanceInfo'
import type { LinkCodeInfo } from '@bindings/LinkCodeInfo'
import type { LinkJoinState } from '@bindings/LinkJoinState'
import type { LinkJoinStartArgs } from '@bindings/LinkJoinStartArgs'
import type { LinkingStatus } from '@bindings/LinkingStatus'
import type { LinkText } from '@bindings/LinkText'
import type { PausedVaultInfo } from '@bindings/PausedVaultInfo'

const LINK_HOST_STATE_CHANGED = 'link-host-state-changed'
const LINK_JOIN_STATE_CHANGED = 'link-join-state-changed'

/**
 * The commands and events of linking a device (spec 024, user story 5,
 * contracts/tauri-commands.md). Two sides:
 *
 * - the host, a main device with an open vault, shows a code
 *   (`createCodeAsync`) and answers the question about the new device
 *   (`confirmAsync`, `rejectAsync`);
 * - the joining installation, on the landing page with no vault open,
 *   enters the code (`joinStartAsync`) and follows `LinkJoinState`.
 *
 * The state of each side comes as an event; `onHostState` and `onJoinState`
 * return the function that stops listening.
 */
export function useDeviceLink() {
  // Every way a person starts a link asks for the local network first (spec 106, FR-021), here so
  // that no screen can forget it.
  const { ensureAskedAsync } = useLocalNetwork()

  async function createCodeAsync(): Promise<LinkCodeInfo> {
    await ensureAskedAsync()
    return await invoke<LinkCodeInfo>('link_code_create')
  }

  async function cancelCodeAsync(): Promise<void> {
    await invoke('link_code_cancel')
  }

  async function confirmAsync(asMainDevice: boolean): Promise<void> {
    await invoke('link_confirm', { args: { asMainDevice } })
  }

  async function rejectAsync(): Promise<void> {
    await invoke('link_reject')
  }

  async function joinStartAsync(
    args: LinkJoinStartArgs,
  ): Promise<LinkJoinState> {
    await ensureAskedAsync()
    return await invoke<LinkJoinState>('link_join_start', { args })
  }

  /** Reads a link text or a plain code (spec 085); works with no vault open. */
  async function parseTextAsync(text: string): Promise<LinkText> {
    return await invoke<LinkText>('link_text_parse', { args: { text } })
  }

  async function joinCancelAsync(): Promise<void> {
    await invoke('link_join_cancel')
  }

  /**
   * Opens the vault of the link that has just finished, with the passphrase the backend kept from
   * its start (spec 127). Works once; afterwards the vault opens like any other.
   */
  async function joinOpenAsync(): Promise<InstanceInfo> {
    return await invoke<InstanceInfo>('link_join_open')
  }

  /** The name the system knows for this device; works with no vault open. */
  async function suggestedDeviceNameAsync(): Promise<string | null> {
    return await invoke<string | null>('device_suggested_name')
  }

  /** Tries to continue a paused link now instead of at the next retry (spec 106). */
  async function joinResumeNowAsync(): Promise<void> {
    await invoke('link_join_resume_now')
  }

  /** Gives up a link a new device broke off; a new device that returns is refused (spec 106). */
  async function pausedCancelAsync(linkId: string): Promise<void> {
    await invoke('link_paused_cancel', { args: { linkId } })
  }

  /** The vaults whose link was paused when the app closed and may still be continued (spec 106). */
  async function pausedVaultsAsync(): Promise<PausedVaultInfo[]> {
    return await invoke<PausedVaultInfo[]>('link_paused_vaults')
  }

  /**
   * Goes on with the link of a paused vault: opens it with its own passphrase and dials the main
   * device. Rejects with `WrongPassphrase` for a wrong passphrase and changes nothing then.
   */
  async function resumeAfterRestartAsync(
    vaultName: string,
    passphrase: string,
  ): Promise<LinkJoinState> {
    await ensureAskedAsync()
    return await invoke<LinkJoinState>('link_join_resume_after_restart', {
      args: { vaultName, passphrase },
    })
  }

  /** Gives up a paused link whose vault waits on this device; the vault is removed. */
  async function pausedVaultRemoveAsync(vaultName: string): Promise<void> {
    await invoke('link_paused_vault_remove', { args: { vaultName } })
  }

  function onHostState(
    handler: (status: LinkingStatus | null) => void,
  ): Promise<UnlistenFn> {
    return listen<LinkingStatus | null>(LINK_HOST_STATE_CHANGED, (event) =>
      handler(event.payload),
    )
  }

  function onJoinState(
    handler: (state: LinkJoinState) => void,
  ): Promise<UnlistenFn> {
    return listen<LinkJoinState>(LINK_JOIN_STATE_CHANGED, (event) =>
      handler(event.payload),
    )
  }

  return {
    createCodeAsync,
    cancelCodeAsync,
    confirmAsync,
    rejectAsync,
    joinStartAsync,
    joinCancelAsync,
    joinOpenAsync,
    suggestedDeviceNameAsync,
    joinResumeNowAsync,
    pausedCancelAsync,
    pausedVaultsAsync,
    resumeAfterRestartAsync,
    pausedVaultRemoveAsync,
    parseTextAsync,
    onHostState,
    onJoinState,
  }
}
