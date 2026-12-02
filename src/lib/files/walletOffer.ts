// When the file browser offers "Add to Wallet" (spec 092, US9, FR-045): which files Wallet takes
// and where a double click or Enter on one leads. Pure, so `scripts/check-files-wallet.ts` runs it
// without vue. The kinds mirror `SharedKind::of` in `src-tauri/src/shared_files.rs`, which names the
// pictures the capture reads (not every picture the viewer shows).
import type { SharedKind } from '../../types/bindings/SharedKind.ts'
import { extensionOf } from './viewerKind.ts'

/** The most files one "Add to Wallet" takes (the share target holds as many, `MAX_WAITING`). */
export const WALLET_MAX_FILES = 20

const IMAGE_ENDINGS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif'])

/** The kind of file Wallet takes by its name, `null` for any other. */
export function walletKindOf(name: string): SharedKind | null {
  const ending = extensionOf(name)
  if (ending === 'pkpass') return 'pkpass'
  if (ending === 'pdf') return 'pdf'
  return IMAGE_ENDINGS.has(ending) ? 'image' : null
}

/** The parts of an entry the rules look at. */
export type WalletCandidate = {
  name: string
  kind: 'file' | 'dir'
  /** `EncryptedInfo` of an entry in an encrypted folder, `null` outside one. */
  encrypted: unknown
}

/** Whether a file is one Wallet can take from here: a decrypted copy of a file in an encrypted
 * folder would need the notice of spec 048 FR-028, so those are left out. */
function takes(entry: WalletCandidate): boolean {
  return (
    entry.kind === 'file' &&
    entry.encrypted === null &&
    walletKindOf(entry.name) !== null
  )
}

/** Whether the menu offers "Add to Wallet" for the selection: every entry is a file Wallet takes. */
export function walletOffer(entries: readonly WalletCandidate[]): boolean {
  return (
    entries.length > 0 &&
    entries.length <= WALLET_MAX_FILES &&
    entries.every(takes)
  )
}

/** Whether opening the entry (double click, Enter) adds it to Wallet: a pass file has no viewer;
 * PDFs and pictures keep opening in theirs. */
export function walletOpens(entry: WalletCandidate): boolean {
  return takes(entry) && walletKindOf(entry.name) === 'pkpass'
}
