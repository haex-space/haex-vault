import { invoke } from '@tauri-apps/api/core'
import { computed, readonly, ref, shallowRef } from 'vue'
import { toast } from 'vue-sonner'
import {
  onboardingPages,
  type OnboardingPageId,
} from '../lib/onboarding/pages.ts'

/**
 * The onboarding of this device (spec 127, data-model.md), kept in the window from `/onboarding` to
 * the workspace and lost on a restart. One state per process.
 */
const running = ref(false)
const page = ref<OnboardingPageId>('welcome')
const hasPermissions = ref(false)
/** A page over the workspace asks something; what lies below takes no input, not even back. */
const covering = ref(false)
/** What the page before the vault does with back while it has something open; else `null`. */
const pageBack = shallowRef<(() => void) | null>(null)
/** The person left the onboarding: it does not come back, even if the mark could not be written. */
let left = false

const reason = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

/** The pages before a vault is open. */
const pages = computed(() =>
  onboardingPages({
    onboarding: true,
    hasPermissions: hasPermissions.value,
    openSteps: null,
  }),
)

function move(by: 1 | -1) {
  const next = pages.value[pages.value.indexOf(page.value) + by]
  if (next) page.value = next
}

export function useOnboarding() {
  async function dueAsync(): Promise<boolean> {
    return !left && (await invoke<boolean>('onboarding_due'))
  }

  function start() {
    running.value = true
    page.value = 'welcome'
  }

  /** For the start page, or because it is finished. */
  async function leaveAsync(): Promise<void> {
    left = true
    running.value = false
    try {
      await invoke('onboarding_leave')
    } catch (error) {
      toast.error(reason(error), { id: 'onboarding-leave' })
    }
  }

  /**
   * The system's back gesture (research R12). One page back before a vault is open, out of the app
   * on the first one, nothing over the workspace. `false` when the onboarding has no say.
   */
  function backPressed(): boolean {
    if (covering.value) return true
    if (!running.value) return false
    if (pageBack.value) {
      pageBack.value()
      return true
    }
    if (page.value !== pages.value[0]) move(-1)
    else
      void invoke('platform_leave_app').catch((error: unknown) =>
        toast.error(reason(error), { id: 'onboarding-leave-app' }),
      )
    return true
  }

  return {
    running: readonly(running),
    page: readonly(page),
    pages,
    hasPermissions,
    covering,
    pageBack,
    dueAsync,
    start,
    next: () => move(1),
    back: () => move(-1),
    leaveAsync,
    backPressed,
  }
}
