import { nextTick, watch, type Ref } from 'vue'
import { toast } from 'vue-sonner'
import {
  isLinkTextInput,
  withLinkText,
  type LinkFormFields,
} from '~/lib/sync/linkForm'
import type { LinkText } from '@bindings/LinkText'

/**
 * Filling the link form from a text (spec 085): a pasted link or typed code is read by the backend
 * and fills the code, the vault's name and the servers; a scan with the camera does the same. The
 * form's fields stay with the sheet and are handed in.
 */
export function useLinkFormText(
  form: {
    code: Ref<string>
    vaultName: Ref<string>
    nostrRelays: Ref<string[]>
    irohRelays: Ref<string[]>
    disabledRelays: Ref<string[]>
    serversFromLink: Ref<boolean>
    serversOpen: Ref<boolean>
    scannerOpen: Ref<boolean>
  },
  parseTextAsync: (text: string) => Promise<LinkText>,
) {
  const {
    code,
    vaultName,
    nostrRelays,
    irohRelays,
    disabledRelays,
    serversFromLink,
    serversOpen,
    scannerOpen,
  } = form
  const { t } = useI18n()
  const { errString } = useErrorString()
  const { usesPreview, scanAsync } = useQrScan()

  let parseRun = 0
  let parsePending: Promise<boolean> | null = null
  /** The code `applyLinkTextAsync` put into the field itself; the watcher of the field must not read
   * that change as the user editing the code, or it drops the servers the text just brought. */
  let codeFromLinkText: string | null = null

  /** Drops a read that is still running, so its result is not applied. */
  function discardPendingRead() {
    parseRun += 1
    parsePending = null
  }

  function fields(): LinkFormFields {
    return {
      code: code.value,
      vaultName: vaultName.value,
      nostrRelays: nostrRelays.value,
      irohRelays: irohRelays.value,
      disabledRelays: disabledRelays.value,
      serversFromLink: serversFromLink.value,
    }
  }

  /** The error of reading a text: its own words for the two kinds the backend names. */
  function readError(e: unknown): string {
    const kind = (e as { kind?: string })?.kind
    if (kind === 'NotALinkCode')
      return t('onboarding.import.errors.notALinkCode')
    if (kind === 'UnsupportedVersion')
      return t('onboarding.import.errors.unsupportedVersion')
    return errString(e)
  }

  /**
   * Reads a link text or code the backend, and fills the form with it. Device name and passphrases
   * stay as they are; a text that is no link code fills nothing and says so in a toast.
   */
  async function applyLinkTextAsync(raw: string): Promise<boolean> {
    const run = ++parseRun
    try {
      const parsed = await parseTextAsync(raw)
      if (run !== parseRun) return false
      const next = withLinkText(fields(), parsed)
      // An unchanged code runs no watcher, so nothing would clear the mark.
      codeFromLinkText = next.code === code.value ? null : next.code
      code.value = next.code
      vaultName.value = next.vaultName
      nostrRelays.value = next.nostrRelays
      irohRelays.value = next.irohRelays
      disabledRelays.value = next.disabledRelays
      serversFromLink.value = next.serversFromLink
      serversOpen.value = false
      if (parsed.droppedServers > 0) {
        // The message sends the person to the servers, which sit in a closed accordion.
        serversOpen.value = true
        toast.error(t('onboarding.link.serversDropped'), {
          id: 'link-servers-dropped',
        })
      }
      return true
    } catch (e: unknown) {
      if (run !== parseRun) return false
      toast.error(readError(e), { id: 'link-text-read' })
      return false
    }
  }

  function queueLinkText(raw: string): Promise<boolean> {
    const pending = applyLinkTextAsync(raw)
    parsePending = pending
    void pending.finally(() => {
      if (parsePending === pending) parsePending = null
    })
    return pending
  }

  /** Waits for the read of the code field's text that is running, or starts it. */
  async function readLinkText(): Promise<boolean> {
    return parsePending ? await parsePending : await queueLinkText(code.value)
  }

  // A pasted link (or anything longer than a code) is read as soon as it is in the field: a paste
  // changes the text by more than one character, typing does not and is read when the field is left.
  watch(code, (value, before) => {
    const setByLinkText = value === codeFromLinkText
    codeFromLinkText = null
    if (setByLinkText) return
    parseRun += 1
    parsePending = null
    if (serversFromLink.value && !isLinkTextInput(value)) {
      nostrRelays.value = []
      irohRelays.value = []
      disabledRelays.value = []
      serversFromLink.value = false
    }
    if (isLinkTextInput(value) && Math.abs(value.length - before.length) > 1)
      void queueLinkText(value)
  })

  function onFocusOut() {
    if (isLinkTextInput(code.value)) void queueLinkText(code.value)
  }

  // Closing the preview puts the focus back on the button that opened it.
  watch(scannerOpen, async (open, wasOpen) => {
    if (!wasOpen || open) return
    await nextTick()
    document.querySelector<HTMLElement>('[data-testid="link-scan"]')?.focus()
  })

  /** Scans on a phone, or opens the preview of a desktop; `true` once a code filled the form. */
  async function onScan(): Promise<boolean> {
    if (usesPreview.value) {
      scannerOpen.value = true
      return false
    }
    try {
      return await applyLinkTextAsync(await scanAsync())
    } catch (e: unknown) {
      if (!isScanCancelled(e)) toast.error(errString(e), { id: 'link-scan' })
      return false
    }
  }

  /**
   * A text the preview read: only a link code ends the scan, so a QR code of something else does
   * not close the camera the user is still holding a code in front of.
   */
  async function acceptScanned(raw: string): Promise<boolean> {
    const taken = await applyLinkTextAsync(raw)
    if (taken) scannerOpen.value = false
    return taken
  }

  return {
    fields,
    discardPendingRead,
    readLinkText,
    onFocusOut,
    onScan,
    acceptScanned,
  }
}
