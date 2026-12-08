<script setup lang="ts">
/**
 * The start page's choice of a vault on this device (spec 001 US4, FR-004): a dropdown of the
 * recent vaults with the most recently used one chosen by default, and the button that unlocks it,
 * both inside one field group so the action belongs to the choice. Beside it, the delete button
 * deletes the chosen vault after a confirmation (US6, FR-023). The list hides while there is no
 * vault yet.
 */
import type { InstanceInfo } from '@bindings/InstanceInfo'
import {
  choiceAfterChange,
  formatLastUsed,
} from '~/lib/onboarding/instanceChoice'

const props = defineProps<{
  instances: InstanceInfo[]
}>()

const emit = defineEmits<{
  select: [name: string]
}>()

const { t } = useI18n()

const selected = ref<string | null>(null)
const deleteOpen = ref(false)
// Taken when the dialog opens: the deletion moves the choice to another vault while the dialog
// is still closing, and its title must not follow.
const deleteName = ref('')

function askDelete() {
  if (selected.value === null) return
  deleteName.value = selected.value
  deleteOpen.value = true
}

// A vault created, linked or closed elsewhere changes the list: the choice stays while it is still
// there, otherwise it falls back to the most recently used one.
watch(
  () => props.instances,
  () => {
    selected.value = choiceAfterChange(props.instances, selected.value)
  },
  { immediate: true },
)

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
    <div class="flex items-center gap-2">
      <UiSelectAction
        v-model="selected"
        class="min-w-0 flex-1"
        :options="options"
        :action-label="t('landing.open')"
        :aria-label="t('landing.lastUsed')"
        data-testid="landing-vault"
        @action="open"
      />
      <UiButtonDelete
        :label="t('landing.delete.button')"
        :disabled="selected === null"
        data-testid="landing-vault-delete"
        @click="askDelete"
      />
    </div>
    <OnboardingDeleteVaultDialog v-model:open="deleteOpen" :name="deleteName" />
  </section>
</template>
