import { readonly, ref } from 'vue'
import { usePreferences } from '~/composables/usePreferences'
import {
  COLOR_SCHEME_KEY,
  isDark,
  parseColorScheme,
  type ColorScheme,
} from '~/lib/settings/colorScheme'

/** One state per process: a process holds one vault (spec 013). */
const scheme = ref<ColorScheme>('system')
let media: MediaQueryList | null = null
/** Chosen before a vault was open (spec 127, research R7); the vault without one stores it. */
let chosen: ColorScheme | null = null

/** Called after the scheme has been applied, however it changed (spec 035, `useAppearance`). */
const listeners: (() => void)[] = []
export function onColorSchemeApplied(listener: () => void) {
  listeners.push(listener)
}

function apply() {
  const dark = isDark(scheme.value, media?.matches ?? false)
  const root = document.documentElement
  root.classList.toggle('dark', dark)
  // Native controls (radio buttons, scrollbars) follow `color-scheme`, not the class.
  root.style.colorScheme = dark ? 'dark' : 'light'
  for (const listener of listeners) listener()
}

/** Follows the system's scheme; `apply` only changes something while `system` applies. */
function watchSystem() {
  if (media) return
  media = window.matchMedia('(prefers-color-scheme: dark)')
  media.addEventListener('change', apply)
}

/**
 * The color scheme of the app (spec 023-settings-app, FR-013, FR-014, FR-024, contracts §4):
 * light, dark or the system's, one value for the whole vault. It sets the `dark` class of the
 * haex-ui theme on `<html>`; all windows share one webview, so that is the whole app. Before the
 * vault is open there is nothing to read and the system's scheme applies.
 */
export function useColorScheme() {
  const { getPrefAsync, setPrefAsync } = usePreferences()

  function startSystem() {
    watchSystem()
    apply()
  }

  /** The first start's choice: applies without storing anything. */
  function show(next: ColorScheme) {
    chosen = next
    scheme.value = next
    watchSystem()
    apply()
  }

  /**
   * Reads the vault's value once it is open; a read error leaves the system's scheme. A vault
   * without one takes the scheme chosen before it was open.
   */
  async function loadAsync(): Promise<void> {
    watchSystem()
    // Do not display the previous vault's value while the new vault is loading.
    const picked = chosen
    scheme.value = picked ?? 'system'
    apply()
    const stored = await getPrefAsync({ kind: 'vault' }, COLOR_SCHEME_KEY)
    scheme.value = parseColorScheme(stored) ?? picked ?? 'system'
    apply()
    if (picked && stored == null) {
      await setPrefAsync({ kind: 'vault' }, COLOR_SCHEME_KEY, picked)
    }
    chosen = null
  }

  /**
   * Re-reads the vault's value after a synced change (spec 024, FR-032): unlike `loadAsync` it keeps
   * the shown scheme while reading, so nothing flashes. A read error keeps what is shown.
   */
  async function refreshAsync(): Promise<void> {
    const stored = await getPrefAsync({ kind: 'vault' }, COLOR_SCHEME_KEY)
    scheme.value = parseColorScheme(stored) ?? 'system'
    apply()
  }

  /** Writes the vault's value and applies it at once (SC-005). */
  async function setAsync(next: ColorScheme): Promise<ColorScheme> {
    await setPrefAsync({ kind: 'vault' }, COLOR_SCHEME_KEY, next)
    scheme.value = next
    watchSystem()
    apply()
    return next
  }

  return {
    scheme: readonly(scheme),
    startSystem,
    show,
    loadAsync,
    refreshAsync,
    setAsync,
  }
}
