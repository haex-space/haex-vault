<script setup lang="ts">
/**
 * The content of the model picker (spec 120 FR-002): provider rail, model list and the reasoning
 * panel of the chosen model, with a footer below. The popover of a regular window and the drawer of
 * a compact one both hold it. The footer holds the active-profile select (spec 083 FR-006b) when
 * there is more than one profile, and the approval mode (FR-028). The picker's state comes from
 * `useModelPicker`.
 */
import type { EffortState } from '~/composables/useReasoningPreference'
import type { ModelPicker } from '~/composables/useModelPicker'

defineProps<{
  picker: ModelPicker
  effortChoices: { id: string; label: string }[]
  /** The effective level id; `null` is Auto. */
  effortLevel: string | null
  effortState: EffortState
  loadPending: boolean
  /** The chosen model's vendor has no reasoning setting (the panel says so). */
  noEffortSetting?: boolean
  /** The composer is busy: nothing can be changed. */
  disabled?: boolean
  /** No model is offered or a load is pending: the model rows cannot be chosen. */
  modelDisabled?: boolean
  /** A compact window: chips above the list and the levels below it, no shortcut hints (FR-023). */
  compact?: boolean
  permissionMode: 'manual' | 'auto' | 'plan'
  /** The mode is being saved or no device is known: it cannot be changed now. */
  permissionDisabled?: boolean
}>()

// The profile select hides itself with one profile, so the footer only exists with more.
const profileStore = useAgentProfilesStore()

const search = useTemplateRef<{ focus: () => void }>('search')
defineExpose({ focusSearch: () => search.value?.focus() })

const { t } = useI18n()

const emit = defineEmits<{
  pick: [modelId: string]
  'update:effortLevel': [level: string | null]
  'update:permissionMode': [mode: 'manual' | 'auto' | 'plan']
  openSettings: []
}>()
</script>

<template>
  <div class="flex min-h-0 flex-col" @keydown="picker.navigate($event)">
    <div class="flex min-h-0" :class="compact ? 'flex-col' : 'h-80'">
      <ChatModelPickerRail
        :entries="picker.entries"
        :selection="picker.selection"
        :compact="compact"
        @select="picker.select($event)"
        @open-settings="emit('openSettings')"
      />
      <div
        class="flex min-w-0 flex-1 flex-col gap-2"
        :class="compact ? '' : 'px-2 pb-2 pt-4'"
      >
        <!-- `pt-4`: the focused field floats its label above the border; the drawer's scroll box has
             the same room (`-mt-2 pt-2` in `UiDrawerModal`). -->
        <UiInput
          ref="search"
          type="search"
          :model-value="picker.query"
          :label="t('chat.composer.settingsPopover.modelSearch.placeholder')"
          data-testid="chat-model-search"
          @update:model-value="picker.setQuery(String($event ?? ''))"
        />
        <ChatModelPickerList
          :rows="picker.view.rows"
          :empty-reason="picker.view.emptyReason"
          :locked="Boolean(disabled || modelDisabled)"
          :has-more="picker.view.hasMore"
          :stars-locked="picker.starsLocked"
          :show-shortcuts="!compact"
          @pick="emit('pick', $event)"
          @toggle-favorite="picker.toggleFavorite($event)"
          @expand="picker.expand()"
        />
      </div>
      <ChatModelPickerReasoning
        :effort-state="effortState"
        :choices="effortChoices"
        :level="effortLevel"
        :load-pending="loadPending"
        :no-effort-setting="noEffortSetting"
        :disabled="disabled"
        :compact="compact"
        @update:level="emit('update:effortLevel', $event)"
      />
    </div>
    <div
      class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-t border-border"
      :class="compact ? 'mt-3 pt-3' : 'p-2'"
    >
      <ChatComposerProfileSelect
        v-if="profileStore.profiles.length > 1"
        id="chat-profile-picker"
        :disabled="disabled"
      />
      <ChatPermissionModeSwitch
        class="ml-auto"
        :mode="permissionMode"
        :disabled="permissionDisabled"
        @update:mode="emit('update:permissionMode', $event)"
      />
    </div>
  </div>
</template>
