<script setup lang="ts">
/**
 * "KI → Wissensbasis" (haex-brain T069): the settings of the knowledge base, one set for the whole
 * vault (the project of haex-brain FR-028 is the vault): the sources it may fetch from, how often a
 * rejected proposal is revised, after how many days the archive report is stale, and the validity
 * per claim type. A change applies on entry (023 FR-021) and runs the guardrail action
 * `settings.knowledge.set`, which no agent can call; Rust checks the settings again. A wrong number
 * says why under its field, any other failure is a toast.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import { addSource, parseCount } from '~/lib/settings/knowledge'
import { onVaultTablesChanged } from '~/composables/useVaultData'
import type { KnowledgeSettings } from '~/types/bindings/KnowledgeSettings'
import type { KnowledgeSettingsView } from '~/types/bindings/KnowledgeSettingsView'

/** The number fields of the limits and the setting each one writes. */
const COUNT_FIELDS = {
  revisions: 'maxRevisionAttempts',
  archiveAge: 'archiveReportMaxAgeDays',
} as const
type CountField = keyof typeof COUNT_FIELDS
const COUNT_FIELD_NAMES = Object.keys(COUNT_FIELDS) as CountField[]

const { t } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const setKnowledge = useActionOrThrow('settings.knowledge.set')

const view = ref<KnowledgeSettingsView | null>(null)
const sourceDraft = ref('')
/** What is typed into each number field: a count field or a claim type. */
const drafts = ref<Record<string, string>>({})
const errors = ref<Record<string, string | undefined>>({})

const canAdd = computed(
  () =>
    view.value !== null &&
    addSource(view.value.settings.permittedSources, sourceDraft.value) !== null,
)

function draftsFor(next: KnowledgeSettingsView): Record<string, string> {
  const { settings } = next
  return {
    revisions: String(settings.maxRevisionAttempts),
    archiveAge: String(settings.archiveReportMaxAgeDays),
    ...Object.fromEntries(
      next.claimTypes.map(({ claimType }) => [
        claimType,
        settings.freshness[claimType]?.toString() ?? '',
      ]),
    ),
  }
}

function show(next: KnowledgeSettingsView) {
  view.value = next
  drafts.value = draftsFor(next)
  errors.value = {}
}

async function reloadAsync() {
  try {
    show(await invoke<KnowledgeSettingsView>('brain_settings'))
  } catch (error) {
    toast.error(errString(error))
  }
}

onMounted(reloadAsync)

/** Refresh committed remote settings without replacing values the user is still editing. */
async function refreshCommittedAsync() {
  if (!view.value) return reloadAsync()
  const before = draftsFor(view.value)
  const inProgress = Object.entries(drafts.value).filter(
    ([field, draft]) => draft !== before[field],
  )
  try {
    const next = await invoke<KnowledgeSettingsView>('brain_settings')
    show(next)
    for (const [field, draft] of inProgress) drafts.value[field] = draft
  } catch (error) {
    toast.error(errString(error))
  }
}

onVaultTablesChanged(['preferences'], refreshCommittedAsync)

/** Changes wait for each other: each one starts from the settings the one before it left. */
let queue: Promise<unknown> = Promise.resolve()

/** Sends the settings `change` makes of the ones shown; `false` when that failed (a toast). */
function changeAsync(
  change: (settings: KnowledgeSettings) => KnowledgeSettings,
  isUnchanged?: (settings: KnowledgeSettings) => boolean,
): Promise<boolean> {
  const run = async (): Promise<boolean> => {
    if (!view.value) return false
    const settings = view.value.settings
    if (isUnchanged?.(settings)) return true
    const draftsAtStart = { ...drafts.value }
    const sourceDraftAtStart = sourceDraft.value
    const displayedAtStart = draftsFor(view.value)
    const dirtyAtStart = new Set(
      Object.entries(draftsAtStart)
        .filter(([field, draft]) => draft !== displayedAtStart[field])
        .map(([field]) => field),
    )
    const restoreDrafts = (
      draftsAfterEdit: Record<string, string>,
      sourceDraftAfterEdit: string,
    ) => {
      for (const [field, draft] of Object.entries(draftsAfterEdit)) {
        if (dirtyAtStart.has(field) || draft !== draftsAtStart[field]) {
          drafts.value[field] = draft
        }
      }
      if (
        sourceDraftAtStart !== '' ||
        sourceDraftAfterEdit !== sourceDraftAtStart
      ) {
        sourceDraft.value = sourceDraftAfterEdit
      }
    }
    try {
      const next = (await setKnowledge({
        base: settings,
        settings: change(settings),
      })) as KnowledgeSettingsView
      const draftsAfterEdit = { ...drafts.value }
      const sourceDraftAfterEdit = sourceDraft.value
      show(next)
      restoreDrafts(draftsAfterEdit, sourceDraftAfterEdit)
      return true
    } catch (error) {
      toast.error(errString(error))
      const draftsAfterEdit = { ...drafts.value }
      const sourceDraftAfterEdit = sourceDraft.value
      await reloadAsync()
      restoreDrafts(draftsAfterEdit, sourceDraftAfterEdit)
      return false
    }
  }
  const result = queue.then(run)
  queue = result
  return result
}

async function addSourceAsync() {
  const typed = sourceDraft.value
  if (!canAdd.value) return
  const added = await changeAsync((settings) => ({
    ...settings,
    permittedSources:
      addSource(settings.permittedSources, typed) ?? settings.permittedSources,
  }))
  if (added && sourceDraft.value === typed) sourceDraft.value = ''
}

function removeSource(source: string) {
  void changeAsync((settings) => ({
    ...settings,
    permittedSources: settings.permittedSources.filter((s) => s !== source),
  }))
}

function commitCount(field: CountField) {
  const count = parseCount(drafts.value[field] ?? '')
  if (count === null) {
    errors.value[field] = t('settings.knowledge.invalidCount')
    return
  }
  errors.value[field] = undefined
  const key = COUNT_FIELDS[field]
  void changeAsync(
    (settings) => ({ ...settings, [key]: count }),
    (settings) => settings[key] === count,
  )
}

/** An empty field gives the claim type back to the built-in policy. */
function commitFreshness(claimType: string) {
  const typed = (drafts.value[claimType] ?? '').trim()
  const days = typed === '' ? null : parseCount(typed)
  if (typed !== '' && days === null) {
    errors.value[claimType] = t('settings.knowledge.invalidCount')
    return
  }
  errors.value[claimType] = undefined
  void changeAsync(
    (settings) => {
      const others = Object.entries(settings.freshness).filter(
        ([type]) => type !== claimType,
      )
      const freshness = Object.fromEntries(
        days === null ? others : [...others, [claimType, days]],
      )
      return { ...settings, freshness }
    },
    (settings) => (settings.freshness[claimType] ?? null) === days,
  )
}
</script>

<template>
  <section
    v-if="view"
    class="flex flex-col gap-3"
    data-testid="knowledge-settings"
  >
    <SettingsGroup
      :label="t('settings.knowledge.sources.title')"
      data-testid="knowledge-sources"
    >
      <SettingsRow
        v-if="view.settings.permittedSources.length === 0"
        :title="t('settings.knowledge.sources.none')"
        :description="t('settings.knowledge.sources.noneHint')"
        data-testid="knowledge-sources-none"
      />
      <SettingsRow
        v-for="source in view.settings.permittedSources"
        :key="source"
        :title="source"
        data-testid="knowledge-source"
      >
        <UiButtonDelete
          :label="t('settings.knowledge.sources.remove', { source })"
          data-testid="knowledge-source-remove"
          @click="removeSource(source)"
        />
      </SettingsRow>
      <div class="flex flex-col gap-2 p-4">
        <div class="flex flex-wrap items-end gap-2">
          <UiInput
            id="knowledge-source-new"
            v-model="sourceDraft"
            class="min-w-0 flex-1"
            :label="t('settings.knowledge.sources.add')"
            :labels="fieldLabels.input.value"
            label-bg="var(--muted)"
            autocomplete="off"
            placeholder="https://developer.mozilla.org"
            data-testid="knowledge-source-new"
            @keydown.enter.prevent="addSourceAsync"
          />
          <UiButton
            type="button"
            :disabled="!canAdd"
            data-testid="knowledge-source-add"
            @click="addSourceAsync"
          >
            {{ t('settings.knowledge.sources.addButton') }}
          </UiButton>
        </div>
        <p class="text-xs text-muted-foreground">
          {{ t('settings.knowledge.sources.hint') }}
        </p>
      </div>
    </SettingsGroup>

    <SettingsGroup :label="t('settings.knowledge.limits')">
      <SettingsRow
        v-for="field in COUNT_FIELD_NAMES"
        :key="field"
        :title="t(`settings.knowledge.${field}.title`)"
        :description="t(`settings.knowledge.${field}.hint`)"
        :label-for="`knowledge-${field}`"
      >
        <SettingsField size="xs">
          <UiInput
            :id="`knowledge-${field}`"
            v-model="drafts[field]"
            type="text"
            inputmode="numeric"
            :error="errors[field]"
            :labels="fieldLabels.input.value"
            :data-testid="`knowledge-${field}`"
            @input="errors[field] = undefined"
            @blur="commitCount(field)"
            @keydown.enter.prevent="commitCount(field)"
          />
        </SettingsField>
      </SettingsRow>
    </SettingsGroup>

    <SettingsGroup
      :label="t('settings.knowledge.freshness.title')"
      data-testid="knowledge-freshness"
    >
      <SettingsRow
        v-for="{ claimType, defaultDays } in view.claimTypes"
        :key="claimType"
        :title="t(`settings.knowledge.claimTypes.${claimType}`)"
        :description="
          defaultDays === null
            ? t('settings.knowledge.freshness.never')
            : t('settings.knowledge.freshness.defaultDays', {
                days: defaultDays,
              })
        "
        :label-for="`knowledge-freshness-${claimType}`"
      >
        <SettingsField size="xs">
          <UiInput
            :id="`knowledge-freshness-${claimType}`"
            v-model="drafts[claimType]"
            type="text"
            inputmode="numeric"
            :placeholder="t('settings.knowledge.freshness.placeholder')"
            :error="errors[claimType]"
            :labels="fieldLabels.input.value"
            :data-testid="`knowledge-freshness-${claimType}`"
            @input="errors[claimType] = undefined"
            @blur="commitFreshness(claimType)"
            @keydown.enter.prevent="commitFreshness(claimType)"
          />
        </SettingsField>
      </SettingsRow>
    </SettingsGroup>
    <p class="px-1 text-xs text-muted-foreground">
      {{ t('settings.knowledge.freshness.hint') }}
    </p>
  </section>
</template>
