<script setup lang="ts">
import type { RowState, Tone } from '~/lib/providers/rowState'

/**
 * The line that says how a provider stands (spec 121 FR-005): a dot for the tone and, always beside
 * it, the words; a mark when a newer version is known. The provider's row and the status of its view
 * both show it, so they cannot say different things.
 */
const props = defineProps<{
  vendor: string
  state: RowState
}>()

const { t } = useI18n()
const text = useProviderText()

const DOT: Record<Tone, string> = {
  ready: 'bg-success',
  warning: 'bg-warning',
  error: 'bg-destructive',
  off: 'bg-muted-foreground/40',
  neutral: 'bg-muted-foreground',
}

const lineTitle = computed(() => text.line(props.state))
</script>

<template>
  <span class="flex items-center gap-2">
    <span
      class="size-2 shrink-0 rounded-full"
      :class="DOT[state.tone]"
      aria-hidden="true"
    />
    <span
      class="min-w-0 truncate"
      :title="lineTitle"
      :data-testid="`cli-tool-line-${vendor}`"
    >
      <template v-for="(part, index) in state.lead" :key="index"
        ><template v-if="index > 0"> · </template
        >{{ text.render(part) }}</template
      ><template v-if="state.tail">
        ·
        <span :class="state.tail.success ? 'text-success' : ''">{{
          text.render(state.tail.msg)
        }}</span></template
      >
    </span>
    <span
      v-if="state.updateMark"
      class="flex shrink-0 items-center gap-1 text-primary"
      :data-testid="`provider-update-mark-${vendor}`"
    >
      <Icon name="lucide:circle-arrow-up" class="size-4" />
      {{
        state.updateUntested
          ? t('settings.providers.row.updateUntested')
          : t('settings.providers.row.update')
      }}
    </span>
  </span>
</template>
