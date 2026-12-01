<script setup lang="ts">
/**
 * The start page's choice of a vault on this device (spec 001 US4, FR-004): a dropdown of the
 * recent vaults with the most recently used one chosen by default, and the button that unlocks it,
 * both inside one field group so the action belongs to the choice. The list hides while there is no
 * vault yet.
 */
import type { InstanceInfo } from '@bindings/InstanceInfo'

const props = defineProps<{
  instances: InstanceInfo[]
}>()

const emit = defineEmits<{
  select: [name: string]
}>()

const { t } = useI18n()

/** The vault used last: the newest `lastAccess`, a vault never opened counting as the oldest. */
const mostRecent = computed(() =>
  props.instances.reduce<InstanceInfo | null>(
    (newest, instance) =>
      newest === null || instance.lastAccess > newest.lastAccess
        ? instance
        : newest,
    null,
  ),
)

const selected = ref<string | null>(null)

// A vault created, linked or closed elsewhere changes the list: the choice stays while it is still
// there, otherwise it falls back to the most recently used one.
watch(
  () => props.instances,
  () => {
    if (props.instances.some((instance) => instance.name === selected.value))
      return
    selected.value = mostRecent.value?.name ?? null
  },
  { immediate: true },
)

/** `DD.MM.YYYY HH:MM` in the device's zone, whatever the locale would print. */
function formatLastUsed(ms: number): string {
  const at = new Date(ms)
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${pad(at.getDate())}.${pad(at.getMonth() + 1)}.${at.getFullYear()} ${pad(at.getHours())}:${pad(at.getMinutes())}`
}

const options = computed(() =>
  props.instances.map((instance) => ({
    value: instance.name,
    label: instance.alias ?? instance.name,
    description:
      instance.lastAccess === 0
        ? undefined
        : formatLastUsed(instance.lastAccess),
  })),
)

function open() {
  if (selected.value !== null) emit('select', selected.value)
}
</script>

<template>
  <section
    v-if="props.instances.length > 0"
    class="flex w-full max-w-md flex-col gap-2"
  >
    <h2 class="text-sm font-medium text-muted-foreground">
      {{ t('landing.lastUsed') }}
    </h2>
    <ShadcnInputGroup>
      <SettingsSelect
        class="min-w-0 flex-1 border-0 bg-transparent px-2 shadow-none focus:border-0 focus:ring-0"
        :model-value="selected ?? ''"
        :options="options"
        :choice-description="false"
        :aria-label="t('landing.lastUsed')"
        data-slot="input-group-control"
        data-testid="landing-vault"
        @update:model-value="selected = $event"
      />
      <ShadcnInputGroupAddon align="inline-end">
        <ShadcnInputGroupButton
          variant="secondary"
          data-testid="landing-open"
          @click="open"
        >
          {{ t('landing.open') }}
        </ShadcnInputGroupButton>
      </ShadcnInputGroupAddon>
    </ShadcnInputGroup>
  </section>
</template>
