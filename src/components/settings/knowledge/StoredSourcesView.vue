<script setup lang="ts">
/**
 * "KI → Wissensbasis → Gespeicherte Quellen" (haex-brain T068a): every fetched version the
 * knowledge base keeps, and the owner's way to remove one for good (FR-061).
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import { onVaultTablesChanged } from '~/composables/useVaultData'
import type { RemovableVersion } from '~/types/bindings/RemovableVersion'

const { t, locale } = useI18n()
const { errString } = useErrorString()

/** `null` until the first load: nothing is called empty before it is known. */
const versions = ref<RemovableVersion[] | null>(null)
/** The version the dialog asks about. */
const asked = ref<RemovableVersion | null>(null)
const removing = ref(false)

const sources = computed(() => {
  const bySource = new Map<string, RemovableVersion[]>()
  for (const version of versions.value ?? []) {
    const listed = bySource.get(version.sourceId)
    if (listed) listed.push(version)
    else bySource.set(version.sourceId, [version])
  }
  return [...bySource.values()]
})

const dateOf = (version: RemovableVersion) =>
  new Date(version.retrievedAt).toLocaleString(locale.value, {
    dateStyle: 'medium',
    timeStyle: 'short',
  })

function holds(version: RemovableVersion) {
  return [
    version.revision &&
      t('settings.knowledge.stored.commit', {
        commit: version.revision.slice(0, 12),
      }),
    t('settings.knowledge.stored.quotes', version.quotes),
    version.fullCopy && t('settings.knowledge.stored.fullCopy'),
  ]
    .filter(Boolean)
    .join(' · ')
}

/** Only the newest answer counts: a slower one of before a removal would bring the row back. */
let latest = 0
async function reloadAsync() {
  const load = ++latest
  try {
    const next = await invoke<RemovableVersion[]>('brain_removable_versions')
    if (load !== latest) return
    versions.value = next
    // The dialog always names what is there now.
    if (asked.value && !removing.value) {
      const { id } = asked.value
      asked.value = next.find((version) => version.id === id) ?? null
      if (!asked.value) {
        toast.info(t('settings.knowledge.stored.dialog.gone'), {
          id: `knowledge-stored-changed-${id}`,
        })
      }
    }
  } catch (error) {
    toast.error(errString(error))
  }
}

onMounted(reloadAsync)
onVaultTablesChanged(
  ['source', 'source_version', 'quote', 'full_copy', 'removed_content'],
  reloadAsync,
)
</script>

<template>
  <section
    v-if="versions"
    class="flex flex-col gap-3"
    data-testid="knowledge-stored-view"
  >
    <p class="px-1 text-sm text-muted-foreground">
      {{ t('settings.knowledge.stored.hint') }}
    </p>
    <p
      v-if="!versions.length"
      class="px-1 text-sm text-muted-foreground"
      data-testid="knowledge-stored-empty"
    >
      {{ t('settings.knowledge.stored.empty') }}
    </p>
    <div
      v-for="source in sources"
      :key="source[0]!.sourceId"
      class="flex flex-col gap-1"
      data-testid="knowledge-stored-source"
    >
      <p class="px-1 text-sm font-medium break-all">{{ source[0]!.address }}</p>
      <SettingsGroup>
        <SettingsRow
          v-for="version in source"
          :key="version.id"
          inline
          :title="
            t('settings.knowledge.stored.version', { date: dateOf(version) })
          "
          :description="holds(version)"
          data-testid="knowledge-stored-version"
        >
          <UiButtonDelete
            :label="
              t('settings.knowledge.stored.remove', { date: dateOf(version) })
            "
            data-testid="knowledge-stored-remove"
            @click="asked = version"
          />
        </SettingsRow>
      </SettingsGroup>
    </div>
    <SettingsKnowledgeRemoveDialog
      v-model:busy="removing"
      :version="asked"
      :date="asked ? dateOf(asked) : ''"
      @close="asked = null"
      @reload="reloadAsync"
    />
  </section>
</template>
