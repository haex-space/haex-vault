import { useExtensionBackgroundActivityStore } from '~/stores/extensionBackgroundActivity'
import { useExtensionsStore } from '~/stores/extensions'
import { useWindowManagerStore } from '~/stores/windowManager'
import { tabsOfExtension } from '~/lib/extensions/apps'
import {
  closeGuardResult,
  type ActivityKind,
} from '~/lib/extensions/backgroundActivity'
import type { WmTabApi } from '~/composables/useWmTab'

/**
 * The tab's one close guard (a tab has a single slot): the extension's unsaved-changes warning
 * and, for an extension with a backend, the question what to do with what it keeps running
 * (spec 110 FR-028..FR-031), asked only when the close removes the extension's last frame. The
 * answer is read when the frame closes.
 */
export function useExtensionCloseGuard(
  tab: Pick<WmTabApi, 'registerCloseGuard'>,
  extensionId: string,
) {
  const { t } = useI18n()
  const background = useExtensionBackgroundActivityStore()
  const extensions = useExtensionsStore()
  const wm = useWindowManagerStore()
  let unsaved = false
  let keep = false
  void background.startAsync()
  const unregister = tab.registerCloseGuard((context) =>
    closeGuardResult({
      state: background.stateOf(extensionId),
      unsaved,
      // Another tab of the extension that stays open keeps its frame: this close is not the last.
      lastFrame: !tabsOfExtension(wm.windows, extensionId).some(
        (id) => !context.closing.has(id),
      ),
      name:
        extensions.list.find((e) => e.id === extensionId)?.title ?? extensionId,
      describeKind: (kind: ActivityKind, count: number) =>
        t(`extensions.frame.activityKind.${kind}`, count),
      choose: (value) => {
        keep = value
      },
    }),
  )
  return {
    /** The extension says it has unsaved changes. */
    setUnsaved(active: boolean) {
      unsaved = active
    },
    /** What the user chose for the frame that closes now; the next frame starts without a choice. */
    takeKeep(): boolean {
      const chosen = keep
      keep = false
      return chosen
    },
    unregister,
  }
}
