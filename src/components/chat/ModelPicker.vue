<script setup lang="ts">
/**
 * The composer's model picker (spec 120): the trigger in the controls row and the picker it opens.
 * One body (`ModelPickerBody`: provider rail, model list, reasoning panel of the chosen model)
 * sits in a popover on a regular window and in a drawer on a compact one. A model, a level or a
 * star applies at once and leaves the picker open; Escape, an outside click and a not-installed
 * delegate close it. Replaces the three stacked selects of the old settings popover.
 */
import type { EffortState } from '~/composables/useReasoningPreference'
import { useModelPicker } from '~/composables/useModelPicker'
import { isNotInstalledEntry } from '~/lib/cli-tools'
import { hasNoEffortSetting } from '~/lib/models/pickerOrder'
import { providerIcon } from '~/lib/models/providerIcon'
import type { ModelGroup } from '~/lib/models/types'

const MODEL_NAME_MAX_LENGTH = 20

const props = defineProps<{
  /** The displayed model. */
  modelId: string
  modelName?: string
  /** Already limited to the models the active profile offers. */
  modelGroups: ModelGroup[]
  /** Levels of the displayed model, already labelled for display. Only used while `selectable`. */
  effortChoices: { id: string; label: string }[]
  /** The effective level id; `null` is Auto. */
  effortLevel: string | null
  /** Trigger text for the current choice; empty when there is none to show (spec 012 FR-005). */
  effortLabel: string
  effortState: EffortState
  /** A model load is pending: the reasoning panel is empty until the new model's levels are known. */
  loadPending: boolean
  disabled?: boolean
  modelDisabled?: boolean
  /** The approval mode of the chat; its switch sits in the picker's footer (FR-028). */
  permissionMode: 'manual' | 'auto' | 'plan'
  permissionDisabled?: boolean
}>()

const emit = defineEmits<{
  'update:modelId': [modelId: string]
  'update:effortLevel': [effortLevel: string | null]
  'update:permissionMode': [mode: 'manual' | 'auto' | 'plan']
}>()

const { t } = useI18n()
const wm = useWindowManagerStore()
const openSettings = useAction('wm.app.open')

const open = ref(false)
/**
 * While the composer is busy, no model is offered or a model load is pending, the model, the level
 * and the stars cannot be changed (FR-026). The picker still opens, because the approval mode in its
 * footer can be changed at any time (FR-028). An open picker stays open when a pick starts a load:
 * the model rows lock, the panel is empty until the new model's levels are known.
 */
const locked = computed(() => Boolean(props.disabled || props.modelDisabled))

const displayedGroup = computed(() =>
  props.modelGroups.find((g) => g.models.some((m) => m.id === props.modelId)),
)

/** The mark of the displayed model's provider in the trigger; a generic one while it is not offered. */
const triggerIcon = computed(() =>
  displayedGroup.value
    ? providerIcon(
        displayedGroup.value.vendor,
        displayedGroup.value.providerName,
      )
    : { icon: 'lucide:sparkles' },
)

/** Models of a vendor without any reasoning setting: the panel says so. */
const noEffortSetting = computed(() =>
  hasNoEffortSetting(displayedGroup.value?.vendor),
)

// A window resized across the compact boundary closes the picker; the other variant opens again by hand.
watch(
  () => wm.compact,
  () => {
    open.value = false
  },
)

const body = useTemplateRef<{ focusSearch: () => void }>('body')

const picker = useModelPicker({
  groups: toRef(props, 'modelGroups'),
  chosenId: toRef(props, 'modelId'),
})
watch(open, (isOpen) => {
  if (isOpen) picker.reset()
})

const truncatedModelName = computed(() => {
  const name = props.modelName || t('chat.model.choose')
  const characters = Array.from(name)
  return characters.length > MODEL_NAME_MAX_LENGTH
    ? `${characters.slice(0, MODEL_NAME_MAX_LENGTH - 1).join('')}…`
    : name
})

/** A click chooses the model and keeps the picker open; a delegate that is not installed opens the
 * settings (the composer does that) and closes it. */
function onPick(modelId: string) {
  emit('update:modelId', modelId)
  if (isNotInstalledEntry(modelId)) open.value = false
}

/**
 * The search field takes the focus when the picker opens, so typing filters right away. Not on a
 * touch screen: focusing the field opens the on-screen keyboard, which shrinks the window and moves
 * the list under the finger; there the field is tapped on purpose (spec 031).
 */
function onOpenAutoFocus(event: Event) {
  event.preventDefault()
  if (window.matchMedia('(pointer: coarse)').matches) return
  body.value?.focusSearch()
}

/** Ctrl+1 to Ctrl+5 choose the model of that row and close the picker (FR-020). The handler sits on
 * the picker's content, not on the document, so nothing leaks while it is closed. */
function onKeydown(event: KeyboardEvent) {
  if (locked.value) return
  const modelId = picker.shortcutPick(event)
  if (modelId === null) return
  onPick(modelId)
  open.value = false
}

function onOpenSettings() {
  open.value = false
  void openSettings({ appId: 'system.settings', at: '/ai/providers' })
}
</script>

<template>
  <div class="shrink-0">
    <ShadcnPopover v-model:open="open">
      <ShadcnPopoverTrigger as-child>
        <button
          type="button"
          data-testid="chat-settings-trigger"
          class="flex max-w-[min(17rem,calc(100vw-7rem))] cursor-pointer items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs text-muted-foreground outline-none transition-colors hover:bg-muted/60 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          :aria-label="
            [
              `${t('chat.composer.settingsButton')}: ${modelName ?? t('chat.model.choose')}`,
              effortLabel,
            ]
              .filter(Boolean)
              .join(', ')
          "
          :title="modelName || t('chat.model.choose')"
        >
          <!-- The mark of the model's provider, then the model and its effort. Too narrow a composer
               (`composer` container in Composer.vue) shows the mark alone. -->
          <Icon
            v-if="'icon' in triggerIcon"
            :name="triggerIcon.icon"
            class="size-4 shrink-0"
            :aria-hidden="true"
          />
          <span
            v-else
            class="flex size-4 shrink-0 items-center justify-center text-xs font-medium"
            aria-hidden="true"
            >{{ triggerIcon.letter }}</span
          >
          <span
            class="hidden max-w-[8rem] truncate text-foreground @lg/composer:inline @xl/composer:max-w-[11rem] @2xl/composer:max-w-[15rem]"
            >{{ truncatedModelName }}</span
          >
          <span
            v-if="effortLabel"
            class="hidden shrink-0 @lg/composer:inline"
            >{{ effortLabel }}</span
          >
        </button>
      </ShadcnPopoverTrigger>

      <ShadcnPopoverContent
        v-if="!wm.compact"
        side="top"
        align="start"
        data-testid="chat-model-picker"
        class="w-[min(36rem,calc(100vw-2rem))] p-0"
        @keydown="onKeydown"
        @open-auto-focus="onOpenAutoFocus"
      >
        <ChatModelPickerBody
          ref="body"
          :picker="picker"
          :effort-choices="effortChoices"
          :effort-level="effortLevel"
          :effort-state="effortState"
          :load-pending="loadPending"
          :no-effort-setting="noEffortSetting"
          :disabled="disabled"
          :model-disabled="modelDisabled"
          :permission-mode="permissionMode"
          :permission-disabled="permissionDisabled"
          @pick="onPick"
          @update:effort-level="emit('update:effortLevel', $event)"
          @update:permission-mode="emit('update:permissionMode', $event)"
          @open-settings="onOpenSettings"
        />
      </ShadcnPopoverContent>
    </ShadcnPopover>

    <UiDrawerModal
      v-if="wm.compact"
      v-model:open="open"
      :title="t('chat.composer.modelPicker.title')"
    >
      <!-- The shared drawer has no close button of its own; dragging it down is not enough on a phone. -->
      <template #header>
        <div class="flex items-center justify-between gap-2">
          <ShadcnDrawerTitle>{{
            t('chat.composer.modelPicker.title')
          }}</ShadcnDrawerTitle>
          <button
            type="button"
            data-testid="chat-model-picker-close"
            class="rounded p-1.5 text-muted-foreground hover:bg-hover hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            :aria-label="t('chat.composer.modelPicker.close')"
            @click="open = false"
          >
            <Icon name="lucide:x" class="size-5" aria-hidden="true" />
          </button>
        </div>
      </template>
      <template #content>
        <div data-testid="chat-model-picker">
          <ChatModelPickerBody
            compact
            :picker="picker"
            :effort-choices="effortChoices"
            :effort-level="effortLevel"
            :effort-state="effortState"
            :load-pending="loadPending"
            :no-effort-setting="noEffortSetting"
            :disabled="disabled"
            :model-disabled="modelDisabled"
            :permission-mode="permissionMode"
            :permission-disabled="permissionDisabled"
            @pick="onPick"
            @update:effort-level="emit('update:effortLevel', $event)"
            @update:permission-mode="emit('update:permissionMode', $event)"
            @open-settings="onOpenSettings"
          />
        </div>
      </template>
    </UiDrawerModal>
  </div>
</template>
