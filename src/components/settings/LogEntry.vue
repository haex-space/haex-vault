<script setup lang="ts">
/**
 * One entry of a log or message list (spec 117 plan "UI Building Blocks"): the kind as text,
 * colour only in addition, the time, an optional origin, the text with its line breaks and an
 * optional technical detail. Opens on click or Enter when the list offers details.
 */
export type SettingsLogEntryKind = 'error' | 'warning' | 'success' | 'info'

const props = defineProps<{
  kind: SettingsLogEntryKind
  /** The kind or level as the person reads it. */
  levelLabel: string
  /** Unix milliseconds. */
  at: number
  origin?: string | null
  title: string
  text?: string | null
  detail?: string | null
  repeats?: number | null
  clickable?: boolean
}>()

const emit = defineEmits<{ open: [] }>()
const { t } = useI18n()

const kindClass = computed(
  () =>
    ({
      error: 'text-destructive',
      warning: 'text-warning',
      success: 'text-success',
      info: '',
    })[props.kind],
)

const open = () => {
  if (props.clickable) emit('open')
}
</script>

<template>
  <li
    class="flex flex-col gap-1 px-4 py-3"
    :class="{
      'cursor-pointer hover:bg-muted/50 focus-visible:bg-muted/50 focus-visible:outline-none':
        clickable,
    }"
    :role="clickable ? 'button' : undefined"
    :tabindex="clickable ? 0 : undefined"
    data-testid="log-entry"
    @click="open"
    @keydown.enter.prevent="open"
  >
    <span
      class="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground"
    >
      <span class="font-medium uppercase" :class="kindClass">{{
        levelLabel
      }}</span>
      <span>{{ new Date(at).toLocaleString() }}</span>
      <span v-if="origin" class="truncate">{{ origin }}</span>
      <span v-if="repeats && repeats > 1">{{
        t('settings.messageHistory.entry.repeats', { count: repeats })
      }}</span>
    </span>
    <span class="text-sm break-words whitespace-pre-wrap">{{ title }}</span>
    <span
      v-if="text"
      class="text-sm break-words whitespace-pre-wrap text-muted-foreground"
      >{{ text }}</span
    >
    <span
      v-if="detail"
      class="font-mono text-xs break-all text-muted-foreground"
      >{{ detail }}</span
    >
  </li>
</template>
