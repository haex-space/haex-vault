import { toast } from 'vue-sonner'
import { invoke } from '@tauri-apps/api/core'
import type { Entry } from '@bindings/Entry'
import type { SourceRef } from '@bindings/SourceRef'
import type { WalletStaging } from '@bindings/WalletStaging'
import { markShared } from '~/lib/wallet/sharedFiles'
import { routeShared } from '~/lib/wallet/sharedRoute'

/**
 * "Add to Wallet" of the file browser (spec 092 US9, FR-045, FR-046): the core hands each file a
 * path (`files_stage_for_wallet`), the pass files go to the queue of the import dialog, the PDFs
 * and pictures to the queue of the capture dialog, and Wallet opens so the dialog shows. Nothing is
 * imported or saved from here: the person confirms in the dialog. A file the core refused is named
 * in a message; the others still go.
 */
export function useFilesWallet(source: Ref<SourceRef>) {
  const { t } = useI18n()
  const wm = useWindowManagerStore()
  const imports = useWalletImportStore()
  const captures = useWalletCaptureStore()

  async function addAsync(entries: readonly Entry[]): Promise<void> {
    let staging: WalletStaging
    try {
      staging = await invoke<WalletStaging>('files_stage_for_wallet', {
        source: source.value,
        paths: entries.map((entry) => entry.path),
      })
    } catch (error) {
      console.error('[files] handing files to Wallet failed', error)
      toast.error(t('files.wallet.failed'))
      return
    }
    for (const refused of staging.refused)
      toast.error(
        t(`files.wallet.refused.${refused.reason}`, { name: refused.name }),
      )
    if (staging.staged.length === 0) return
    // A copy is removed once its dialog has read it or let it go (FR-035); a file of this device
    // is never marked, so it is never removed.
    markShared(staging.staged.filter((file) => file.copied).map((f) => f.path))
    const routed = routeShared(staging.staged)
    imports.enqueue(routed.imports)
    captures.enqueue(routed.captures)
    const outcome = await wm.runAction(
      'wm.app.open',
      { appId: 'system.wallet' },
      { kind: 'user' },
    )
    if (!outcome.ok) console.error('[wm] opening Wallet failed', outcome)
  }

  return { addAsync }
}
