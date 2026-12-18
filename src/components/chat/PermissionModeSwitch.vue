<script setup lang="ts">
/**
 * The approval mode of the chat (plan, manual, auto) in the footer of the model picker (spec 120
 * FR-028), laid out as T3 Code does: a button shows the active mode, a popover above it holds one
 * icon per mode. Moving the pointer or the focus over a mode shows its description without choosing
 * it; a click chooses. It sets the mode that `useChatPermissionMode` stores per device; the
 * approval dialogs themselves stay in `PermissionPrompt.vue`.
 */
type Mode = 'manual' | 'auto' | 'plan'

const props = defineProps<{
  mode: Mode
  disabled?: boolean
}>()

const emit = defineEmits<{
  'update:mode': [mode: Mode]
}>()

const { t } = useI18n()

const MODES: { id: Mode; icon: string }[] = [
  { id: 'plan', icon: 'lucide:list-checks' },
  { id: 'manual', icon: 'lucide:shield-check' },
  { id: 'auto', icon: 'lucide:zap' },
]

const open = ref(false)
const focusedMode = ref<Mode>(props.mode)
/** The mode under the pointer or the focus; its text is shown, the choice is not changed. */
const preview = ref<Mode | null>(null)
const shown = computed(() => preview.value ?? props.mode)
const activeIcon = computed(
  () => MODES.find((item) => item.id === props.mode)?.icon ?? MODES[1]!.icon,
)

watch(open, (isOpen) => {
  if (isOpen) focusedMode.value = props.mode
  else preview.value = null
})

function navigateModes(event: KeyboardEvent) {
  const keys = ['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp']
  if (!keys.includes(event.key)) return
  const radios = Array.from(
    (event.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>(
      '[role="radio"]:not(:disabled)',
    ),
  )
  if (radios.length === 0) return
  const current = radios.indexOf(document.activeElement as HTMLButtonElement)
  const direction =
    event.key === 'ArrowRight' || event.key === 'ArrowDown' ? 1 : -1
  const next = radios[(current + direction + radios.length) % radios.length]!
  event.preventDefault()
  next.focus()
}

function onModeFocus(mode: Mode) {
  focusedMode.value = mode
  preview.value = mode
}
</script>

<template>
  <ShadcnPopover v-model:open="open">
    <ShadcnPopoverTrigger as-child>
      <button
        type="button"
        data-testid="chat-permission-mode-trigger"
        :disabled="disabled"
        :aria-label="`${t('chat.permission.modeLabel')}: ${t(`chat.permission.${mode}`)}`"
        class="flex h-8 cursor-pointer items-center gap-2 rounded-lg bg-muted/30 px-3 text-sm text-foreground outline-none transition-colors hover:bg-hover focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default disabled:opacity-50"
      >
        <Icon :name="activeIcon" class="size-4 shrink-0" :aria-hidden="true" />
        <span>{{ t(`chat.permission.${mode}`) }}</span>
        <Icon
          name="lucide:chevron-up"
          class="size-4 shrink-0 text-muted-foreground"
          :aria-hidden="true"
        />
      </button>
    </ShadcnPopoverTrigger>

    <ShadcnPopoverContent
      side="top"
      align="end"
      class="w-80 p-3"
      data-testid="chat-permission-mode-popover"
    >
      <p class="mb-2 text-xs font-medium text-muted-foreground">
        {{ t('chat.permission.modeLabel') }}
      </p>
      <div
        role="radiogroup"
        data-testid="chat-permission-mode"
        :aria-label="t('chat.permission.modeLabel')"
        aria-describedby="chat-permission-mode-description"
        class="grid grid-cols-3 gap-0.5 rounded-lg border border-border p-0.5"
        @pointerleave="preview = null"
        @keydown="navigateModes"
      >
        <button
          v-for="item in MODES"
          :key="item.id"
          type="button"
          role="radio"
          :data-testid="`chat-permission-mode-${item.id}`"
          :data-value="item.id"
          :aria-checked="mode === item.id"
          :tabindex="focusedMode === item.id ? 0 : -1"
          :aria-label="t(`chat.permission.${item.id}`)"
          class="flex h-9 cursor-pointer items-center justify-center rounded-md outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring"
          :class="
            mode === item.id
              ? 'bg-hover text-foreground'
              : 'text-muted-foreground hover:bg-hover hover:text-foreground'
          "
          @pointerenter="preview = item.id"
          @focus="onModeFocus(item.id)"
          @blur="preview = null"
          @click="mode !== item.id && emit('update:mode', item.id)"
        >
          <Icon :name="item.icon" class="size-4" :aria-hidden="true" />
        </button>
      </div>
      <!-- The active mode, or the one under the pointer. All three texts sit in the same grid cell and the
           ones not shown are only invisible, so the popover keeps the height of the longest and does not
           jump from mode to mode. -->
      <div class="mt-3 grid">
        <div
          v-for="item in MODES"
          :key="item.id"
          class="col-start-1 row-start-1"
          :class="item.id === shown ? '' : 'invisible'"
          :aria-hidden="item.id !== shown ? 'true' : undefined"
        >
          <p class="text-base font-medium">
            {{ t(`chat.permission.${item.id}`) }}
          </p>
          <p
            :id="
              item.id === shown ? 'chat-permission-mode-description' : undefined
            "
            :data-testid="
              item.id === shown ? 'chat-permission-mode-description' : undefined
            "
            class="text-sm text-muted-foreground"
          >
            {{ t(`chat.permission.description.${item.id}`) }}
          </p>
        </div>
      </div>
    </ShadcnPopoverContent>
  </ShadcnPopover>
</template>
