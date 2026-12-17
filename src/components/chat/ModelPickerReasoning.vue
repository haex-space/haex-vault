<script setup lang="ts">
/**
 * The reasoning levels of the chosen model, inside the model picker (spec 120 FR-012 to FR-014; the
 * states of spec 012). `selectable` lists "Auto" first, then the model's levels, with a check on the
 * effective one; `managed` and `unknown` say why there is nothing to choose; `hidden` and a pending
 * model load show nothing. A model of a vendor that has no reasoning setting at all (`none`, Abacus AI)
 * says so. Replaces the effort select of the old composer settings.
 */
import type { EffortState } from '~/composables/useReasoningPreference'

/** `level` of "Auto" in `data-value`; the parent's `null` never appears in the DOM. */
const AUTO_VALUE = 'auto'

const props = defineProps<{
  effortState: EffortState
  /** Levels of the chosen model, already labelled for display. Only used while `selectable`. */
  choices: { id: string; label: string }[]
  /** The effective level id; `null` is Auto. */
  level: string | null
  loadPending: boolean
  disabled?: boolean
  /** The chosen model's vendor has no reasoning setting: the panel says so instead of "not known yet". */
  noEffortSetting?: boolean
  /** A section below the list instead of the column beside it. */
  compact?: boolean
}>()

const emit = defineEmits<{
  'update:level': [level: string | null]
}>()

const { t } = useI18n()

/** The state the panel shows; absent while there is nothing to show. */
const shown = computed<Exclude<EffortState, 'hidden'> | 'none' | undefined>(
  () => {
    if (props.loadPending) return undefined
    if (props.noEffortSetting) return 'none'
    return props.effortState === 'hidden' ? undefined : props.effortState
  },
)

const options = computed(() => [
  { value: AUTO_VALUE, label: t('chat.effort.auto') },
  ...props.choices.map((choice) => ({ value: choice.id, label: choice.label })),
])

function isEffective(value: string): boolean {
  return value === (props.level ?? AUTO_VALUE)
}

function navigateOptions(event: KeyboardEvent) {
  const keys = ['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp']
  if (!keys.includes(event.key)) return
  const group = event.currentTarget as HTMLElement
  const radios = Array.from(
    group.querySelectorAll<HTMLButtonElement>('[role="radio"]:not(:disabled)'),
  )
  if (radios.length === 0) return
  const current = radios.indexOf(document.activeElement as HTMLButtonElement)
  const direction =
    event.key === 'ArrowRight' || event.key === 'ArrowDown' ? 1 : -1
  const next = radios[(current + direction + radios.length) % radios.length]!
  event.preventDefault()
  next.focus()
  emit(
    'update:level',
    next.dataset.value === AUTO_VALUE ? null : next.dataset.value!,
  )
}
</script>

<template>
  <section
    data-testid="chat-model-reasoning"
    :data-state="shown"
    :aria-label="t('chat.composer.modelPicker.reasoning.title')"
    class="shrink-0 flex-col gap-1 overflow-y-auto border-border p-2"
    :class="[
      shown ? 'flex' : 'hidden',
      compact ? 'mt-2 border-t' : 'w-44 border-l',
    ]"
  >
    <h3 class="px-2 py-1 text-xs font-medium text-muted-foreground">
      {{ t('chat.composer.modelPicker.reasoning.title') }}
    </h3>
    <div
      v-if="shown === 'selectable'"
      role="radiogroup"
      :aria-label="t('chat.composer.modelPicker.reasoning.title')"
      class="flex flex-col gap-0.5"
      @keydown="navigateOptions"
    >
      <button
        v-for="option in options"
        :key="option.value"
        type="button"
        role="radio"
        data-testid="chat-reasoning-option"
        :data-value="option.value"
        :aria-checked="isEffective(option.value)"
        :tabindex="isEffective(option.value) ? 0 : -1"
        :disabled="disabled"
        class="flex cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-ring"
        :class="isEffective(option.value) ? 'bg-hover' : ''"
        @click="
          emit(
            'update:level',
            option.value === AUTO_VALUE ? null : option.value,
          )
        "
      >
        <span class="min-w-0 flex-1 truncate">{{ option.label }}</span>
        <Icon
          v-if="isEffective(option.value)"
          name="lucide:check"
          class="size-4 shrink-0"
          :aria-hidden="true"
        />
      </button>
    </div>
    <!-- Nothing to choose, but worth saying why: the model reasons on its own, or its capabilities
         are not known yet (spec 012). -->
    <p
      v-else-if="shown === 'managed'"
      class="px-2 py-1.5 text-sm text-muted-foreground"
    >
      {{ t('chat.effort.managed') }}
    </p>
    <p
      v-else-if="shown === 'unknown'"
      class="px-2 py-1.5 text-sm text-muted-foreground"
    >
      {{ t('chat.effort.unknown') }}
    </p>
    <p
      v-else-if="shown === 'none'"
      class="px-2 py-1.5 text-sm text-muted-foreground"
    >
      {{ t('chat.composer.modelPicker.reasoning.none') }}
    </p>
  </section>
</template>
