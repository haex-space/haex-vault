import { invoke } from '@tauri-apps/api/core'
import type { VaultDevice } from '@bindings/VaultDevice'

export interface DeviceInfo {
  installationUuid: string
  vaultDeviceUuid: string
  /**
   * `null` until this device is named: in the first-open drawer of the workspace (spec 104), or
   * up front when the device was linked to the vault.
   */
  alias: string | null
  /**
   * Raw OS hostname reported by `sysinfo`. `null` when the OS did not
   * return one; the first-open drawer then falls back to
   * `$t('onboarding.firstOpen.device.defaultName')` as the initial input
   * value (spec 002 §FR-020 i18n boundary).
   */
  hostname: string | null
}

export type { VaultDevice }

/**
 * Current-device identity for the active vault. Powers the first-open
 * drawer's name prefill (spec 104) and the device settings.
 */
export function useDevice() {
  async function currentDeviceInfoAsync(): Promise<DeviceInfo> {
    return await invoke<DeviceInfo>('current_device_info')
  }

  async function updateDeviceAliasAsync(alias: string): Promise<void> {
    await invoke('update_device_alias', { args: { alias } })
  }

  /** This device first, then the others by name, unnamed ones last (ordered by the backend). */
  async function listVaultDevicesAsync(): Promise<VaultDevice[]> {
    return await invoke<VaultDevice[]>('list_vault_devices')
  }

  return {
    currentDeviceInfoAsync,
    updateDeviceAliasAsync,
    listVaultDevicesAsync,
  }
}
