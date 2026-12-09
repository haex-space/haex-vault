import type { FilesError } from '@bindings/FilesError'
import type { SourceRef } from '@bindings/SourceRef'
import type { FilesPanelContext } from '~/composables/useFilesSplit'
import { isRemoteStorage } from '~/lib/files/registry'

/**
 * The storage a file browser panel shows (spec 038, 050, US5): its id and the name it is shown
 * under, whether a failed folder load can be fixed in the storage's settings, and the load again
 * when the tab comes to the front. Takes the panel's source, the name of a received share (which
 * has no storage of its own) and the folder's error and reload.
 */
export function useFilesPanelStorage(options: {
  context: FilesPanelContext
  source: Readonly<Ref<SourceRef>>
  receivedShareName: () => string | undefined
  error: Readonly<Ref<FilesError | null>>
  reload: (force?: boolean) => unknown
}) {
  const { context, source, error } = options

  const storageId = computed(() =>
    source.value.kind === 'storage' ? source.value.storageId : null,
  )
  const storageName = computed(
    () =>
      context.sources.value?.storages.find(
        (storage) => storage.id === storageId.value,
      )?.name ??
      context.sources.value?.devices.find(
        (device) => device.id === storageId.value,
      )?.name ??
      options.receivedShareName() ??
      undefined,
  )

  /** A storage's credentials or host key failed: its settings can fix them (spec 038, 050). Another
   * own device has no storage settings. */
  const settingsLink = computed(
    () =>
      storageId.value !== null &&
      !isRemoteStorage(storageId.value) &&
      (error.value?.code === 'credentials' ||
        error.value?.code === 'noAccess' ||
        error.value?.code === 'hostKey'),
  )

  // A storage is not watched: it loads again when its tab comes to the front.
  watch(context.tabActive, (active) => {
    if (active && storageId.value !== null) void options.reload(true)
  })

  return { storageId, storageName, settingsLink }
}
