import { invoke } from '@tauri-apps/api/core'
import type { LocalDataReport } from '@bindings/LocalDataReport'
import type { useWindowManagerStore } from '~/stores/windowManager'

type WmStore = ReturnType<typeof useWindowManagerStore>

/**
 * The action of "Daten auf diesem Gerät" (spec 112, `lib/actions/localDataActions.ts`): deletes one
 * kind. A guardrail, so no agent calls it; the Tauri command refuses a protected or unknown id and
 * a kind in use with the code of the contract.
 */
export function registerLocalDataActionHandlers(wm: WmStore): void {
  wm.registerGlobalActionHandler('settings.localData.clear', ({ input }) =>
    invoke<LocalDataReport>('local_data_clear', {
      kindId: String(input.kindId ?? ''),
      acknowledgeRisk: input.acknowledgeRisk === true,
    }),
  )
  wm.registerGlobalActionHandler('settings.localData.clearAll', ({ input }) =>
    invoke<LocalDataReport[]>('local_data_clear_all', {
      kindIds: Array.isArray(input.kindIds) ? input.kindIds.map(String) : [],
      includeShared: input.includeShared === true,
    }),
  )
}
