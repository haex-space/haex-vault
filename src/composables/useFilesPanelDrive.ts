import type { Drive } from '@bindings/Drive'
import type { DriveOpened } from '@bindings/DriveOpened'
import type { SourceRef } from '@bindings/SourceRef'
import type { FilesPanelContext } from '~/composables/useFilesSplit'

/**
 * A file browser panel and the drives (spec 064): the notice of a folder on a drive that is not open
 * (`useFilesDriveRestore`), the move to the nearest folder that exists (`useFilesNearestFolder`) and
 * the drive waiting for its password. Takes the panel's folder (`useFilesFolder`).
 */
export function useFilesPanelDrive(options: {
  context: FilesPanelContext
  source: Readonly<Ref<SourceRef>>
  path: Readonly<Ref<string | null>>
  folder: ReturnType<typeof useFilesFolder>
}) {
  const { context, source, path, folder } = options
  // A folder on a drive that is plugged in but not open waits for it (spec 064 FR-025); any other
  // vanished folder of this device moves the panel up to one that exists (R10).
  const {
    notice: driveNotice,
    open: openOnDrive,
    claimAsync,
  } = useFilesDriveRestore(context, folder.error, () => folder.reload())
  useFilesNearestFolder(context, source, path, folder.error, claimAsync)
  /** The drive of the notice waiting for its password; the dialog stays once the notice is gone. */
  const unlocking = ref<{
    drive: Drive
    answer: Extract<DriveOpened, { kind: 'needsPassword' }>
  } | null>(null)
  const unlockOpen = computed({
    get: () => unlocking.value !== null,
    set: (open: boolean) => {
      if (!open) unlocking.value = null
    },
  })

  function onNeedsPassword(
    answer: Extract<DriveOpened, { kind: 'needsPassword' }>,
  ) {
    const drive = driveNotice.value
    if (drive) unlocking.value = { drive, answer }
  }

  return { driveNotice, openOnDrive, unlocking, unlockOpen, onNeedsPassword }
}
