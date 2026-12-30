<script setup lang="ts">
/**
 * An own address for the permitted sources (spec 130 US2): for a web address the user chooses how
 * much of the site it permits and sees the pattern before adding it. Rust says what is no pattern.
 * The slot takes the rows of the own addresses already permitted.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import { reachPattern, takesReach, type Reach } from '~/lib/settings/knowledge'
import type { SourceRefusal } from '~/types/bindings/SourceRefusal'

const props = defineProps<{
  permitted: string[]
  /** Permits `address`; `false` when that failed. */
  add: (address: string) => Promise<boolean>
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()

const draft = ref('')
const reach = ref<Reach>('page')
const subdomains = ref(false)
const refusal = ref<SourceRefusal | null>(null)

const choosable = computed(() => takesReach(draft.value))
const pattern = computed(() =>
  reachPattern(draft.value, reach.value, subdomains.value),
)
const canAdd = computed(
  () => pattern.value !== '' && !props.permitted.includes(pattern.value),
)

watch(pattern, () => (refusal.value = null))

async function addAsync() {
  const typed = draft.value
  const address = pattern.value
  if (!canAdd.value) return
  try {
    const refused = await invoke<SourceRefusal | null>('brain_check_source', {
      address,
    })
    if (pattern.value !== address) return
    refusal.value = refused
    if (refused) return
  } catch (error) {
    toast.error(errString(error))
    return
  }
  // Clear the form only if neither the address nor the reach changed while saving.
  const added = await props.add(address)
  if (added && draft.value === typed && pattern.value === address) {
    draft.value = ''
    reach.value = 'page'
    subdomains.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <SettingsGroup :label="t('settings.knowledge.sources.own')">
      <slot />
      <li class="flex flex-col gap-2 p-4">
        <div class="flex flex-wrap items-end gap-2">
          <UiInput
            id="knowledge-source-new"
            v-model="draft"
            class="min-w-0 flex-1"
            :label="t('settings.knowledge.sources.add')"
            :labels="fieldLabels.input.value"
            label-bg="var(--muted)"
            autocomplete="off"
            placeholder="https://developer.mozilla.org"
            data-testid="knowledge-source-new"
            @keydown.enter.prevent="addAsync"
          />
          <UiButton
            type="button"
            :disabled="!canAdd"
            data-testid="knowledge-source-add"
            @click="addAsync"
          >
            {{ t('settings.knowledge.sources.addButton') }}
          </UiButton>
        </div>
        <p
          v-if="refusal"
          role="alert"
          class="text-sm text-error"
          data-testid="knowledge-source-refused"
        >
          {{ t(`settings.knowledge.sources.refusal.${refusal}`) }}
        </p>
        <p
          v-else-if="pattern"
          class="text-sm break-all text-muted-foreground"
          data-testid="knowledge-source-pattern"
        >
          {{ t('settings.knowledge.sources.preview', { pattern }) }}
        </p>
      </li>
    </SettingsGroup>
    <template v-if="choosable">
      <SettingsGroup
        v-model="reach"
        radio
        :label="t('settings.knowledge.sources.reach.label')"
      >
        <SettingsOptionRow
          v-for="value in ['page', 'path', 'site']"
          :key="value"
          type="radio"
          :value="value"
          :title="t(`settings.knowledge.sources.reach.${value}`)"
          :data-testid="`knowledge-source-reach-${value}`"
        />
      </SettingsGroup>
      <SettingsGroup>
        <SettingsOptionRow
          type="checkbox"
          :checked="subdomains"
          :title="t('settings.knowledge.sources.subdomains')"
          :description="t('settings.knowledge.sources.subdomainsHint')"
          data-testid="knowledge-source-subdomains"
          @change="subdomains = $event"
        />
      </SettingsGroup>
    </template>
  </div>
</template>
