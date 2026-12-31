import { accountName } from '~/lib/providers/accountNames'
import { profileErrorCode } from '~/lib/agents/profiles'
import { cliToolErrorCode, unavailableTool } from '~/lib/cli-tools'
import { reasonKey } from '~/lib/marketplace/errors'

/** contracts/tauri-commands.md (spec 009-autonomous-delegate-mode): the
 * `send_message` `InvalidInput` reason prefix for an autonomy mode the
 * connected delegate's installed CLI does not support (FR-013/SC-006).
 * Checked before the generic `InvalidInput` fallback below — other
 * `InvalidInput` errors keep their existing mapping. */
const AUTONOMY_UNAVAILABLE_PREFIX =
  'adapter start: backend unavailable: autonomy mode unavailable:'

/** `ChatState::acquire_operation` (src-tauri/src/chat/session.rs): another chat turn, a model load
 * or a vault transition still runs, for example a spoken round that is just ending. The e2e flows
 * match the same text (scripts/e2e/lib/flows.ts). */
export const OPERATION_BUSY_REASON =
  'a chat or vault operation is still in progress'

// `InvalidInput` is deliberately excluded: unlike the kinds below, it's a
// generic catch-all bucket reused across the whole backend (providers,
// chat, voice, device commands — see src-tauri/src/providers/mod.rs
// map_adapter_error), not something only HF commands return, so it must
// fall through to the `reason`-based generic mapping below instead of
// this HF-flavored one.
const HF_ERROR_KINDS = new Set([
  'Network',
  'Timeout',
  'HttpStatus',
  'RateLimited',
  'UnsupportedFormat',
  'TokenizerRequired',
  'HardwareConfirmationRequired',
  'ModelDownload',
  'ModelRegistrationFailed',
  'ModelNotFound',
])

/**
 * Converts backend and JavaScript failures into displayable text. Shared by
 * the chat page (composer/thread errors) and `useModelsStore` (model
 * lifecycle errors) so the HF/idempotency-kind mapping has one source.
 */
export function useErrorString() {
  const { t, te } = useI18n()

  /** Maps a caught value to a localized or safely serialized error message. */
  function errString(e: unknown): string {
    if (typeof e === 'string') return e
    if (e && typeof e === 'object' && 'kind' in e) {
      const kind = (e as { kind: unknown }).kind
      const reason = (e as { reason?: unknown }).reason
      if (kind === 'InvalidIdempotencyKey')
        return t('errors.invalidIdempotencyKey')
      if (kind === 'IdempotencyKeyConflict')
        return t('errors.idempotencyKeyConflict')
      // Spec 013 US4 (contracts/frontend-surface.md): fieldless variants with no `reason`, so
      // without an explicit mapping they would otherwise fall through to `JSON.stringify(e)`
      // below.
      if (kind === 'VaultAlreadyOpenElsewhere')
        return t('errors.vaultAlreadyOpenElsewhere')
      if (kind === 'VaultAlreadyActive') return t('errors.vaultAlreadyActive')
      if (kind === 'VaultClosed') return t('errors.vaultClosed')
      if (kind === 'AgentHasInput') return t('errors.agentHasInput')
      // ADR 0033: a poisoned lock of vault state; the restart toast shows the same text.
      if (kind === 'LockPoisoned') return t('errors.lockPoisoned')
      if (kind === 'PublishedTestVault') return t('errors.publishedTestVault')
      if (kind === 'TransactionTooLarge') return t('errors.transactionTooLarge')
      // Spec 043 (contract picked-file.md): a chosen file that gives nothing back, a full device.
      if (kind === 'Unreadable') return t('errors.unreadable')
      if (kind === 'NotEnoughSpace') return t('errors.notEnoughSpace')
      // Spec 043 FR-024: the server's certificate is not trusted; the connection was refused.
      if (kind === 'UntrustedCertificate')
        return t('errors.untrustedCertificate')
      // Spec 034 (contracts/tauri-commands.md §Fehlerarten): the password manager's own kinds. They
      // carry a reason or numbers, never a value, so they must not reach `JSON.stringify` below.
      if (kind === 'PasswordsNotFound') return t('errors.passwords.notFound')
      if (kind === 'PasswordsForbidden') return t('errors.passwords.forbidden')
      if (kind === 'PasswordsConflict') {
        if (reason === 'changed') return t('errors.passwords.conflictChanged')
        if (reason === 'deleted') return t('errors.passwords.conflictDeleted')
        return t('errors.passwords.conflict')
      }
      if (kind === 'PasswordsAttachmentTooLarge') {
        const limit = (e as { limit?: unknown }).limit
        const mib = typeof limit === 'number' ? Math.floor(limit / 1048576) : 0
        return t('errors.passwords.attachmentTooLarge', { limit: mib })
      }
      // Spec 036 (contracts/tauri-commands.md §Fehlerarten): references and the copy.
      if (kind === 'PasswordsReference') {
        return reason === 'missing'
          ? t('errors.passwords.referenceMissing')
          : t('errors.passwords.referenceCycle')
      }
      if (kind === 'PasswordsReferenceCycle')
        return t('errors.passwords.referenceCycleOnSave')
      if (kind === 'PasswordsIntoTrash') return t('errors.passwords.intoTrash')
      // Spec 092: the refusals of the functions of passes; the code names the cause, never a value.
      if (kind === 'PassRefused') {
        const code = (e as { code?: unknown }).code
        // A file that is no pass names why (spec 092, FR-033).
        if (code === 'not_a_pass_file') {
          const fileKey = `errors.passwords.pass.file.${String(reason)}`
          return te(fileKey)
            ? t(fileKey)
            : t('errors.passwords.pass.not_a_pass_file')
        }
        const key = `errors.passwords.pass.${String(code)}`
        return te(key) ? t(key) : t('errors.passwords.pass.refused')
      }
      if (kind === 'PasswordsImportFailed') {
        if (typeof reason === 'string' && reason.length > 0) {
          const key = `errors.passwords.importReason.${reason}`
          return te(key) ? t(key) : t('errors.passwords.importFailed')
        }
        return t('errors.passwords.importFailed')
      }
      // Spec 035 (contracts/appearance-actions.md): the appearance actions name the cause by the
      // language key in `reason`, and the field of a refused file in `field`.
      if (kind === 'AppearanceError') {
        const field = (e as { field?: unknown }).field
        return typeof reason === 'string' && te(reason)
          ? t(reason, { field: typeof field === 'string' ? field : '' })
          : t('settings.appearance.failed')
      }
      // Spec 051: the sync with the phone's address book.
      if (kind === 'ContactsDenied') return t('contacts.error.contactsDenied')
      if (kind === 'PhoneContactsUnavailable') return t('errors.notAvailable')
      // Spec 049: the External Bridge exists on the desktop only.
      if (kind === 'BrowserBridgeUnavailable') return t('errors.notAvailable')
      if (kind === 'BrowserBridgeClientNotFound')
        return t('browserBridge.clients.notFound')
      if (kind === 'CardInvalid') return t('contacts.error.cardInvalid')
      if (kind === 'CardOwn') return t('contacts.error.cardOwn')
      if (kind === 'CardOlder') return t('contacts.error.cardOlder')
      if (kind === 'CardTooLarge') return t('contacts.error.cardTooLarge')
      // Spec 060: the own contact and the shares of contacts.
      if (kind === 'ContactsSelf') return t('contacts.error.self')
      if (kind === 'ShareInvalid') return t('contacts.error.shareInvalid')
      if (kind === 'ShareTooLarge') return t('contacts.error.shareTooLarge')
      // Spec 063: links that extensions open.
      if (kind === 'OpenerLinkInvalid') return t('errors.openers.linkInvalid')
      if (kind === 'OpenerLinkTooLarge') return t('errors.openers.linkTooLarge')
      if (kind === 'OpenerNotAvailable') return t('errors.openers.notAvailable')
      // Spec 069: the marketplace commands name a reason from a fixed list, never text of a
      // marketplace (it may echo a login).
      if (kind === 'Marketplace') {
        const key = reasonKey(String(reason))
        return te(key) ? t(key) : t('marketplace.errors.generic')
      }
      // Spec 017: the extension host's kinds name a reason or a state, never data of an extension.
      if (kind === 'ExtensionInstall') {
        const key = `extensions.install.errors.${String(reason)}`
        return te(key) ? t(key) : t('errors.extensions.install')
      }
      if (kind === 'ExtensionNotFound') return t('errors.extensions.notFound')
      if (kind === 'ExtensionDisabled') return t('errors.extensions.disabled')
      if (kind === 'ExtensionNotReady') {
        const status = (e as { status?: unknown }).status
        const key = `extensions.status.${String(status)}`
        return te(key) ? t(key) : t('errors.extensions.notReady')
      }
      if (kind === 'InvalidInput' && typeof reason === 'string') {
        // Spec 083: an agent profile command names its cause by a fixed code.
        const profileCode = profileErrorCode(e)
        if (profileCode) return t(`agentProfiles.errors.${profileCode}`)
        // Spec 094: the tool manager names its cause by a stable code (`cli_tools.<name>`), and a
        // delegate that cannot start says which tool the vault lacks.
        const toolCode = cliToolErrorCode(reason)
        if (toolCode) {
          const key = `errors.cliTools.${toolCode.slice('cli_tools.'.length)}`
          return te(key)
            ? t(key, { status: /status (\d+)/.exec(reason)?.[1] ?? '' })
            : t('errors.cliTools.failed')
        }
        // Spec 096: a delegate names its cause by a stable code (`delegate.<code>: <vendor>`).
        const delegate = /delegate\.([a-z_]+): ([a-z0-9]+)(?:: )?(.*)/s.exec(
          reason,
        )
        if (delegate && te(`errors.delegate.${delegate[1]}`)) {
          return t(`errors.delegate.${delegate[1]}`, {
            // A run's error ends with the id of its account (spec 128 research R7).
            name:
              accountName(delegate[3]) ??
              t(`chat.model.delegate.${delegate[2]}`),
            detail: delegate[3] ?? '',
          })
        }
        const missingTool = unavailableTool(reason)
        if (missingTool) {
          const toolKeys = {
            not_installed: 'errors.cliTools.notInstalled',
            needs_reinstall: 'errors.cliTools.needsReinstall',
            not_runnable: 'errors.cliTools.notRunnable',
          } as const
          return t(toolKeys[missingTool.kind], {
            name: t(`chat.model.delegate.${missingTool.vendor}`),
          })
        }
        // Spec 072: the chat with contacts names its cause by a language key.
        if (
          (reason.startsWith('chat.error.') ||
            reason.startsWith('chat.file.') ||
            reason.startsWith('chat.share.')) &&
          te(reason)
        )
          return t(reason)
        if (reason.startsWith(AUTONOMY_UNAVAILABLE_PREFIX))
          return t('errors.autonomyUnavailable')
        if (reason === OPERATION_BUSY_REASON) return t('errors.operationBusy')
        // Generic across providers/chat/voice/device commands (see
        // `HF_ERROR_KINDS`'s own comment) — a localized label plus the
        // backend's own reason, the same "translated frame + raw detail"
        // shape `HuggingFaceModelManagement.vue` builds by hand from
        // `hfErrorKey`/`hfErrorDetail`, so a real reason like "claude not
        // found on PATH" stays visible instead of being replaced outright
        // by a canned message.
        return reason.length > 0
          ? `${t('errors.invalidInput')}: ${reason}`
          : t('errors.invalidInput')
      }
      if (typeof kind === 'string' && HF_ERROR_KINDS.has(kind))
        return t(hfErrorKey(e))
      // HaexError variants serialize as `{ kind, ...fields }` with no
      // Display-rendered message on the wire (see src-tauri/src/error.rs) —
      // `reason` is the closest thing to human-readable text most variants
      // carry. Falls back to the raw shape only for the few fieldless
      // variants (e.g. WrongPassphrase) that have no text at all.
      if (typeof reason === 'string' && reason.length > 0) return reason
      return JSON.stringify(e)
    }
    if (e instanceof Error) return e.message
    // A native plugin (Android/iOS) rejects with a plain object that carries a `message`.
    if (e && typeof e === 'object') {
      const message = (e as { message?: unknown }).message
      if (typeof message === 'string' && message.length > 0) return message
      return JSON.stringify(e)
    }
    return String(e)
  }

  return { errString }
}
