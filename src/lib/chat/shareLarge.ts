/**
 * What the dialog for files above the chat limit has to ask before it can share them (spec 125 FR-001,
 * research R4). A share is served later, from another start of the app on, so it needs a path; Android's
 * dialog answers a `content://` address that may be gone by then.
 */
export type ShareStep =
  /** No confirmed address of the contact is stored: nothing can be shared with them. */
  | { kind: 'noContact' }
  /** This file has to be picked again in HaexVault's own picker, which answers a path. */
  | { kind: 'pick'; index: number; needsAccess: boolean }
  | { kind: 'confirm' }

export function shareStep(
  files: readonly { path: string }[],
  hasContact: boolean,
  /** "Zugriff auf alle Dateien": `null` while it is not known yet; always given on a desktop. */
  access: boolean | null,
): ShareStep {
  if (!hasContact) return { kind: 'noContact' }
  const index = files.findIndex((file) => file.path.startsWith('content://'))
  if (index < 0) return { kind: 'confirm' }
  return { kind: 'pick', index, needsAccess: access !== true }
}
