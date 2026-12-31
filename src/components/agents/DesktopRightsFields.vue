<script setup lang="ts">
/**
 * The rights group "Bildschirm" of an agent profile (spec 126): whether its agent may see the
 * screen. Operating pointer and keyboard is not offered while nothing does it; a profile that
 * already holds that level shows as "yes". External agents do not get the tools.
 */
import type { DesktopLevel } from '~/types/bindings/DesktopLevel'

const props = defineProps<{ modelValue: DesktopLevel; disabled?: boolean }>()
const emit = defineEmits<{ 'update:modelValue': [DesktopLevel] }>()

const { t } = useI18n()
const { capabilities } = useDeviceCapabilities()

const options = computed(() =>
  (['off', 'look'] as const).map((value) => ({
    value,
    label: t(`desktop.${value}`),
  })),
)

function choose(value: unknown) {
  if (value === 'off' || value === 'look') emit('update:modelValue', value)
}
</script>

<template>
  <SettingsGroup :label="t('desktop.title')">
    <SettingsRow
      :title="t('desktop.level')"
      :description="
        capabilities?.desktopControl === false
          ? t('desktop.unavailable')
          : t('desktop.hint')
      "
      label-for="agent-desktop-level"
    >
      <SettingsSelect
        id="agent-desktop-level"
        :model-value="props.modelValue === 'off' ? 'off' : 'look'"
        class="w-40 max-w-full"
        :options="options"
        :disabled="disabled"
        data-testid="agent-desktop-level"
        @update:model-value="choose"
      />
    </SettingsRow>
  </SettingsGroup>
</template>
