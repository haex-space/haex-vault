<script setup lang="ts">
/**
 * What an option of a `SettingsSelect` shows: its label, after it its badges and, under it, its description (a second line, such as an address). The select's
 * item puts all of this inside its item text, so the badges stand in the list and, for the chosen
 * option, in the closed select too. An option may start with an icon (an image URL or an icon name).
 */
import type { SettingsSelectBadge } from '~/components/settings/Select.vue'

defineProps<{
  label: string
  badges?: readonly SettingsSelectBadge[]
  description?: string
  icon?: string
  iconUrl?: string
  /** Extra classes of the label, e.g. `hidden sm:block` to show only the icon on a narrow window. */
  labelClass?: string
}>()

const TONES: Record<SettingsSelectBadge['tone'], string> = {
  success: 'bg-success/10 text-success',
  warning: 'bg-warning/10 text-warning',
  neutral: 'bg-muted text-muted-foreground',
}
</script>

<template>
  <span class="flex min-w-0 items-center gap-2">
    <img
      v-if="iconUrl"
      :src="iconUrl"
      alt=""
      class="h-5 w-auto shrink-0 object-contain"
      draggable="false"
    />
    <Icon v-else-if="icon" :name="icon" class="size-5 shrink-0" />
    <span class="flex min-w-0 flex-col text-left">
      <span class="truncate" :class="labelClass">{{ label }}</span>
      <span
        v-if="description"
        class="truncate text-xs text-muted-foreground"
        data-testid="settings-select-option-description"
      >
        {{ description }}
      </span>
    </span>
    <span
      v-for="badge in badges ?? []"
      :key="badge.text"
      class="shrink-0 rounded-full px-2 py-0.5 text-xs"
      :class="TONES[badge.tone]"
    >
      {{ badge.text }}
    </span>
  </span>
</template>
