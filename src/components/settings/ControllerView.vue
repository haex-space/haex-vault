<script setup lang="ts">
/**
 * "Allgemein → Controller" (spec 131): which button means what, in haex-vault and in every
 * extension. The person chooses an action and presses the button for it; a button in use changes
 * places. Saved at once, for this device.
 */
import { controllerOperating } from '#haex-ui/composables/useController'
import { buttonName, connectedPadId } from '#haex-ui/lib/controller/names'
import {
  CONTROLLER_ACTIONS,
  DEFAULT_CONTROLLER_SCHEME,
  assignButton,
  controllerScheme,
  mayAssign,
  type ControllerAction,
} from '#haex-ui/lib/controller/scheme'

/** Ends the wait for someone without a controller at hand. */
const WAIT_MS = 8000

const { t } = useI18n()
const { saveAsync } = useControllerSettings()

const asked = ref<ControllerAction | null>(null)
const refused = ref(false)
const padId = ref('')
let waitUntil = 0
/** The button of the action asked for; the wait lasts only while it has the focus. */
let asker: HTMLElement | null = null
/** Down when the wait began, or not released since: such a button answers nothing. */
let held = new Set<number>()

const isDefault = computed(() =>
  CONTROLLER_ACTIONS.every(
    (action) =>
      controllerScheme.value[action] === DEFAULT_CONTROLLER_SCHEME[action],
  ),
)

function nameOf(action: ControllerAction): string {
  const name = buttonName(controllerScheme.value[action], padId.value)
  return action === 'menu' ? `Select + ${name}` : name
}

function pressedButtons(): number[] {
  return [...(navigator.getGamepads?.() ?? [])].flatMap((pad) =>
    pad?.mapping === 'standard'
      ? pad.buttons.flatMap((button, index) => (button.pressed ? [index] : []))
      : [],
  )
}

function stop() {
  asked.value = null
  // Another settings page may have taken over.
  if (controllerAskedBy.value === asker) controllerAskedBy.value = null
  pause()
}

function ask(action: ControllerAction, event: MouseEvent) {
  refused.value = false
  if (asked.value === action) return stop()
  asked.value = action
  held = new Set(pressedButtons())
  waitUntil = performance.now() + WAIT_MS
  // WebKit on macOS does not focus a button that is clicked.
  asker = event.currentTarget as HTMLElement
  asker.focus()
  // Extensions beside the settings must not take the press for theirs.
  controllerAskedBy.value = asker
  resume()
}

function reset() {
  refused.value = false
  stop()
  void saveAsync({ ...DEFAULT_CONTROLLER_SCHEME })
}

const { pause, resume } = useRafFn(
  () => {
    const action = asked.value
    if (!action) return pause()
    // A press for a dialog that came up, or for another window or tab, is not the answer.
    if (
      performance.now() > waitUntil ||
      controllerOperating.value ||
      document.hidden ||
      !document.hasFocus() ||
      document.activeElement !== asker ||
      !asker?.getClientRects().length
    )
      return stop()
    const pressed = pressedButtons()
    for (const button of held)
      if (!pressed.includes(button)) held.delete(button)
    // Select belongs to the action for the menu and may be held for it.
    const button = pressed.find((one) => !held.has(one) && one !== 8)
    if (button === undefined) return
    padId.value = connectedPadId()
    held.add(button)
    refused.value = !mayAssign(action, button)
    if (refused.value) return
    stop()
    void saveAsync(assignButton(controllerScheme.value, action, button))
  },
  { immediate: false },
)

onBeforeUnmount(stop)
onMounted(() => (padId.value = connectedPadId()))
useEventListener('gamepadconnected', () => (padId.value = connectedPadId()))
</script>

<template>
  <div class="flex flex-col gap-4">
    <p class="px-1 text-sm text-muted-foreground">
      {{ t('settings.controller.intro') }}
    </p>
    <SettingsGroup>
      <SettingsRow
        v-for="action in CONTROLLER_ACTIONS"
        :key="action"
        :title="t(`settings.controller.actions.${action}`)"
        :description="t(`settings.controller.hints.${action}`)"
      >
        <ShadcnButton
          variant="outline"
          class="min-w-28"
          :aria-label="
            t('settings.controller.change', {
              action: t(`settings.controller.actions.${action}`),
              button: nameOf(action),
            })
          "
          :data-testid="`settings-controller-${action}`"
          @click="ask(action, $event)"
        >
          {{
            asked === action ? t('settings.controller.press') : nameOf(action)
          }}
        </ShadcnButton>
      </SettingsRow>
    </SettingsGroup>
    <p role="status" class="min-h-5 px-1 text-sm">
      <template v-if="refused">{{ t('settings.controller.refused') }}</template>
      <template v-else-if="asked">{{
        t('settings.controller.waiting')
      }}</template>
    </p>
    <ShadcnButton
      variant="outline"
      class="self-start"
      :disabled="isDefault"
      data-testid="settings-controller-reset"
      @click="reset"
    >
      {{ t('settings.controller.reset') }}
    </ShadcnButton>
  </div>
</template>
