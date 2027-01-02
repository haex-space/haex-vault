import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { SystemPermission } from '@bindings/SystemPermission'
import type { SystemPermissionEntry } from '@bindings/SystemPermissionEntry'
import type { SystemPermissionState } from '@bindings/SystemPermissionState'
import { recommendedToAsk } from '~/lib/permissions/registry'

/** The answer any view got last. A hint stays mounted while its window is hidden, so what the
 * permissions page reads meanwhile has to reach it. */
const latest = shallowRef<SystemPermissionEntry[] | null>(null)
/** Reads of all views in the order they were asked, and the one `latest` answers. */
let asked = 0
let answered = 0

/**
 * The states of the system's permissions (spec 127, FR-010, FR-011): read when a view opens and
 * whenever the person comes back. Failures are toasts; `reportUnread: false` is for a view that
 * shows only some permissions and leaves a single unreadable one to the permissions page.
 */
export function usePermissions({ reportUnread = true } = {}) {
  const { t } = useI18n()
  const { errString } = useErrorString()

  /** `null` until the first answer. */
  const entries = ref<SystemPermissionEntry[] | null>(null)
  /** Whether the last read failed. */
  const failed = ref(false)
  /** The permission a question or a page of the system is open for. */
  const busy = ref<SystemPermission | null>(null)
  let request = 0

  async function readAsync(): Promise<void> {
    const mine = ++request
    const order = ++asked
    try {
      const read = await invoke<SystemPermissionEntry[]>(
        'system_permissions_list',
      )
      // An answer a newer read has overtaken says what was, not what is.
      if (mine !== request) return
      // Another view may have asked later and been answered first: its answer holds.
      if (order > answered) {
        answered = order
        latest.value = read
      }
      entries.value = latest.value
      failed.value = false
      if (reportUnread && read.some((entry) => entry.state === 'unknown'))
        toast.error(t('permissions.readFailed'), { id: 'permissions-read' })
    } catch (error) {
      if (mine !== request) return
      failed.value = true
      toast.error(errString(error), { id: 'permissions-read' })
    }
  }

  async function requestAsync(permission: SystemPermission): Promise<void> {
    busy.value = permission
    try {
      await invoke<SystemPermissionState | null>('system_permission_request', {
        permission,
      })
    } catch (error) {
      toast.error(errString(error), { id: 'permissions-request' })
    } finally {
      busy.value = null
      await readAsync()
    }
  }

  async function openSettingsAsync(): Promise<void> {
    try {
      await invoke('system_permissions_open_settings')
    } catch (error) {
      toast.error(errString(error), { id: 'permissions-settings' })
    }
  }

  /** One question after the other; a refusal does not stop the rest (research R5). */
  async function allowRecommendedAsync(): Promise<void> {
    for (const permission of recommendedToAsk(entries.value ?? [])) {
      await requestAsync(permission)
    }
  }

  // A view without an answer of its own stays as it is: it says itself that its read failed.
  watch(latest, (read) => {
    if (read && entries.value) entries.value = read
  })

  onMounted(readAsync)
  useAppReturn(() => void readAsync())

  return {
    entries: shallowReadonly(entries),
    failed: readonly(failed),
    busy: readonly(busy),
    readAsync,
    requestAsync,
    openSettingsAsync,
    allowRecommendedAsync,
  }
}
