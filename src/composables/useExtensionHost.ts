import { computed, nextTick, onScopeDispose, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { toast } from 'vue-sonner'
import type { DevModeState } from '@bindings/DevModeState'
import type { ExtensionPeerInvitation } from '@bindings/ExtensionPeerInvitation'
import type { ExtensionPeerInvitationGone } from '@bindings/ExtensionPeerInvitationGone'
import { useAppearance } from '~/composables/useAppearance'
import { useColorScheme } from '~/composables/useColorScheme'
import { readyFrames } from '~/lib/extensions/agentFrames'
import { extensionAppId } from '~/lib/extensions/apps'
import { hostTokensOf } from '~/lib/extensions/hostTokens'
import { throttleLatest } from '~/lib/extensions/throttleLatest'
import { revealTab } from '~/lib/wm/layoutState'
import { useExtensionBackgroundActivityStore } from '~/stores/extensionBackgroundActivity'
import { useExtensionPeerInvitationsStore } from '~/stores/extensionPeerInvitations'
import { useExtensionModelReplacementStore } from '~/stores/extensionModelReplacement'
import { useExtensionPermissionsStore } from '~/stores/extensionPermissions'
import { useExtensionsStore } from '~/stores/extensions'
import { useWindowManagerStore } from '~/stores/windowManager'

/**
 * The extension host on the workspace page (spec 017): the extension list for the app list of the
 * window manager, and the color scheme, language and colour token values haex-vault applies, which
 * extensions read through `extension_context_get` (contracts/tauri-commands.md
 * `extension_host_context_set`, spec 108).
 */
/** How often at most the context goes to the frames while a colour control is dragged (spec 108, SC-004). */
const CONTEXT_THROTTLE_MS = 100

/** Set before the one reload for developer mode, so a document that still lacks the development
 * origins (in `tauri dev` haex-vault's hook does not run) does not reload again and again. */
const DEV_RELOAD_KEY = 'haex.extensions.devReload'

/** Developer mode is on, but this document was loaded before haex-vault knew it (before unlocking): its
 * policy cannot frame development servers yet, so the window reloads once (spec 017, US12,
 * research R16). Returns whether it reloads. */
async function reloadForDevModeAsync(): Promise<boolean> {
  let state: DevModeState
  try {
    state = await invoke<DevModeState>('extension_dev_mode_get')
  } catch {
    return false
  }
  try {
    if (!state.enabled || state.framesAllowed) {
      sessionStorage.removeItem(DEV_RELOAD_KEY)
      return false
    }
    if (sessionStorage.getItem(DEV_RELOAD_KEY) !== null) return false
    sessionStorage.setItem(DEV_RELOAD_KEY, '1')
  } catch {
    // Without session storage no loop guard: no reload.
    return false
  }
  window.location.reload()
  return true
}

/** Brings this native window to the front. Mobile has no such window calls; their failure leaves
 * the window as it is. */
/** How long a call of the agent waits for an extension's frame (spec 018, research R9). */
const AGENT_FRAME_TIMEOUT_MS = 10_000

export async function raiseWindowAsync(): Promise<void> {
  const window = getCurrentWindow()
  for (const step of [
    () => window.unminimize(),
    () => window.show(),
    () => window.setFocus(),
  ]) {
    try {
      await step()
    } catch {
      // Not offered on this platform.
    }
  }
}

export function useExtensionHost() {
  const extensions = useExtensionsStore()
  const permissions = useExtensionPermissionsStore()
  const replacements = useExtensionModelReplacementStore()
  const background = useExtensionBackgroundActivityStore()
  const invitations = useExtensionPeerInvitationsStore()
  const { scheme } = useColorScheme()
  const { tokens: appearanceTokens } = useAppearance()
  const { locale, t } = useI18n()

  // The colours are the values the appearance code derived for the scheme on screen (spec 108): no
  // second derivation. Scheme, language and map go in one call, so a frame never sees a mix.
  const hostTokens = computed(() => hostTokensOf(appearanceTokens.value))
  const reportContext = throttleLatest(
    (theme: string, language: string, tokens: Record<string, string>) => {
      void invoke('extension_host_context_set', {
        theme,
        locale: language,
        tokens,
      }).catch((error: unknown) => {
        console.error('[extensions] reporting the context failed', error)
      })
    },
    CONTEXT_THROTTLE_MS,
  )
  watch(
    [scheme, locale, hostTokens],
    ([theme, language, tokens]) => reportContext(theme, language, tokens),
    { immediate: true },
  )

  // A click on a notification of an extension brings its tab forward (spec 017 US8, FR-052), and
  // the native window that now shows the tab comes to the front, no other. The extension itself
  // hears the click through its frame. Registered once per scope; a listener that arrives after the
  // scope ended is dropped at once, and a failure does not stop the start.
  const wm = useWindowManagerStore()
  let disposed = false
  const unlisteners: UnlistenFn[] = []
  onScopeDispose(() => {
    disposed = true
    for (const unlisten of unlisteners) unlisten()
  })
  const keep = (listening: Promise<UnlistenFn>, what: string) => {
    listening
      .then((unlisten) => {
        if (disposed) unlisten()
        else unlisteners.push(unlisten)
      })
      .catch((error: unknown) => {
        console.error(`[extensions] listening to ${what} failed`, error)
      })
  }
  const showExtension = (extensionId: string) => {
    if (wm.showExtension(extensionId)) void raiseWindowAsync()
  }
  keep(
    listen<{ extensionId: string }>('extension-notification-click', (event) =>
      showExtension(event.payload.extensionId),
    ),
    'notification clicks',
  )
  // An extension leads the person to the models it may use (spec 055 US9); Rust names the calling
  // extension, never one the extension chose.
  keep(
    listen<{ extensionId: string }>(
      'extension-open-model-settings',
      (event) => {
        const id = encodeURIComponent(event.payload.extensionId)
        wm.openApp('system.settings', `/extensions/${id}?section=models`)
        void raiseWindowAsync()
      },
    ),
    'requests for the model settings',
  )
  // Where the system shows no notification of an extension (Android: the person refused the
  // permission, spec 043 FR-023), haex-vault shows it as a message; "open" brings the extension's tab.
  keep(
    listen<{
      extensionId: string
      title: string
      body: string | null
      tag: string | null
    }>('extension-notification-in-app', (event) => {
      const { extensionId, title, body, tag } = event.payload
      toast(title, {
        // Like on the system, a tagged message replaces the extension's earlier one. The id names
        // the extension, so the message history keeps it under the extension's name (spec 117 R4).
        id:
          tag === null
            ? `ext:${extensionId}:${crypto.randomUUID()}`
            : `ext:${extensionId}:${tag}`,
        description: body ?? undefined,
        action: {
          label: t('extensions.notification.open'),
          onClick: () => showExtension(extensionId),
        },
      })
    }),
    'notifications shown in HaexVault',
  )

  // An extension did not take the mail a person gave it in time (spec 063): the person hears it
  // instead of an empty tab waiting for them.
  keep(
    listen<{ extensionId: string }>('opener-request-expired', (event) => {
      const title =
        extensions.list.find((e) => e.id === event.payload.extensionId)
          ?.title ?? ''
      toast.error(t('mail.openers.notTaken', { name: title }))
    }),
    'mail requests that no extension took',
  )

  // An invitation of a contact to an extension (spec 057 US1): haex-vault's own prompt asks the user,
  // and the window comes forward when the user clicked the notification that told of it. The
  // prompt goes when the invitation does (withdrawn, expired, taken by another device).
  keep(
    listen<ExtensionPeerInvitation>('extension-peer-invitation', (event) => {
      invitations.add(event.payload)
      if (event.payload.raise) void raiseWindowAsync()
    }),
    'invitations of contacts',
  )
  keep(
    listen<ExtensionPeerInvitationGone>(
      'extension-peer-invitation-gone',
      (event) => invitations.gone(event.payload.inviteId),
    ),
    'withdrawn invitations',
  )
  // An invitation answered outside its prompt, by voice (spec 126): the prompt goes too.
  keep(
    listen<string>('consent-question-closed', (event) =>
      invitations.gone(event.payload),
    ),
    'closed questions',
  )

  // A call of the agent needs a frame of the extension (spec 018, research R9): an open tab in
  // this workspace, else a new minimized window, focus unchanged. The self-test asks for a drawn
  // frame (`drawn`, spec 111), because a video does not play in one that was never drawn. Rust
  // connects once its port is ready; `null` when none is ready in time.
  const answerAgentFrameAsync = async (
    extensionId: string,
    requestId: string,
    drawn: boolean,
  ) => {
    const tabId = wm.openApp(extensionAppId(extensionId), null, true)
    if (tabId) {
      wm.markTabMounted(tabId)
      // In a new window the frame loads anew: let the old one report that it is gone.
      if (drawn && revealTab(wm, tabId)) await nextTick()
    }
    const frame = tabId
      ? await readyFrames.waitFor(tabId, AGENT_FRAME_TIMEOUT_MS)
      : null
    await invoke('extension_agent_frame_ready', { requestId, frame })
  }
  keep(
    listen<{ extensionId: string; requestId: string; drawn: boolean }>(
      'extension-agent-frame',
      (event) =>
        void answerAgentFrameAsync(
          event.payload.extensionId,
          event.payload.requestId,
          event.payload.drawn,
        ).catch((error: unknown) => {
          console.error('[extensions] a frame for the agent failed', error)
        }),
    ),
    'frame requests of the agent',
  )

  /** Loads the extension list; the session restore waits for it, so extension tabs survive. */
  async function startAsync(): Promise<void> {
    if (await reloadForDevModeAsync()) return
    await Promise.all([
      extensions.startAsync(),
      permissions.startAsync(),
      replacements.startAsync(),
      background.startAsync(),
    ])
  }

  return { startAsync }
}
