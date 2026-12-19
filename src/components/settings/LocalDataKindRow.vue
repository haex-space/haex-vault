<script setup lang="ts">
/**
 * One kind of device-local data (spec 112): its name, what it is for, its size and class. A protected
 * kind shows why it cannot be deleted; an at-own-risk kind (an extension's data its author did not
 * declare safe, FR-015) says so; a clearable or at-own-risk kind that holds data offers the deletion,
 * which the page confirms and runs.
 */
import type { LocalDataKind } from '@bindings/LocalDataKind'
import {
  formatKindSize,
  offersDeletion,
  reasonKey,
  testIdOf,
  textKey,
} from '~/lib/localData'

const props = defineProps<{
  kind: LocalDataKind
  /** The extension's name for the kind of an extension; its id when the extension was removed. */
  extensionName?: string
  /** A deletion runs: no second one starts. */
  disabled?: boolean
}>()

const emit = defineEmits<{
  clear: [kind: LocalDataKind]
}>()

const { t } = useI18n()

const params = computed(() => ({
  name: props.extensionName ?? props.kind.extensionId ?? '',
}))
const protectedKind = computed(() => props.kind.class === 'protected')
const purpose = computed(() => t(textKey(props.kind, 'purpose'), params.value))
const atOwnRisk = computed(() => props.kind.class === 'atOwnRisk')
const reason = computed(() => {
  if (protectedKind.value) return t(reasonKey(props.kind), params.value)
  if (atOwnRisk.value) return t(textKey(props.kind, 'risk'), params.value)
  return ''
})
const title = computed(() => t(textKey(props.kind, 'name'), params.value))
const size = computed(() =>
  props.kind.bytes === 0
    ? t('settings.localData.noData')
    : formatKindSize(props.kind.bytes),
)
</script>

<template>
  <SettingsRow
    :title="title"
    :data-testid="`local-data-kind-${testIdOf(kind)}`"
    inline
  >
    <template #description>
      <span class="block">{{ purpose }}</span>
      <span
        v-if="protectedKind || atOwnRisk"
        class="mt-1 block"
        :class="{ 'text-destructive': atOwnRisk }"
        :data-testid="`local-data-reason-${testIdOf(kind)}`"
      >
        {{ reason }}
      </span>
    </template>
    <ShadcnBadge v-if="kind.busy" variant="outline">
      {{ t('settings.localData.busy') }}
    </ShadcnBadge>
    <ShadcnBadge variant="secondary" class="whitespace-nowrap tabular-nums">
      {{ size }}
    </ShadcnBadge>
    <UiButton
      v-if="offersDeletion(kind)"
      variant="outline"
      size="sm"
      :disabled="disabled || kind.busy"
      :data-testid="`local-data-clear-${testIdOf(kind)}`"
      @click="emit('clear', kind)"
    >
      <Icon name="lucide:trash-2" class="size-4" />
      {{ t('settings.localData.clear') }}
    </UiButton>
  </SettingsRow>
</template>
