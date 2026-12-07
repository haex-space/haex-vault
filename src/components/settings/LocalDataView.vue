<script setup lang="ts">
/**
 * "Allgemein → Daten auf diesem Gerät" (spec 112, US1): every kind of data that stays on this device
 * with its size, what it is for and whether a person may delete it. The sizes add up to the total;
 * the vault file is shown apart. The backend returns ids and numbers; the texts are keyed by the
 * kind's id (`lib/localData.ts`). Opening or pressing the button reads the sizes again, and an answer
 * that arrives after a newer request was sent is ignored.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { LocalDataOverview } from '@bindings/LocalDataOverview'
import {
  formatKindSize,
  groupKinds,
  isExtensionKind,
  type KindGroup,
} from '~/lib/localData'

const { t } = useI18n()
const { errString } = useErrorString()
const extensions = useExtensionsStore()

const overview = ref<LocalDataOverview | null>(null)
const loading = ref(false)
let disposed = false
let request = 0

const grouped = computed(() =>
  overview.value ? groupKinds(overview.value.kinds) : null,
)

const sections = computed(() => {
  const found = grouped.value
  if (!found) return []
  return [
    {
      id: 'vault',
      label: t('settings.localData.sectionVault'),
      ...found.vault,
    },
    {
      id: 'shared',
      label: t('settings.localData.sectionShared'),
      ...found.shared,
    },
  ]
})

function groups(section: KindGroup) {
  return [
    {
      id: 'clearable',
      label: t('settings.localData.clearable'),
      kinds: section.clearable,
    },
    {
      id: 'protected',
      label: t('settings.localData.protected'),
      kinds: section.protected,
    },
  ].filter((group) => group.kinds.length > 0)
}

function extensionNameOf(extensionId: string | undefined): string | undefined {
  if (!extensionId) return undefined
  return extensions.list.find((extension) => extension.id === extensionId)
    ?.title
}

async function reloadAsync() {
  const current = ++request
  loading.value = true
  try {
    const loaded = await invoke<LocalDataOverview>('local_data_list')
    if (!disposed && current === request) overview.value = loaded
  } catch (error: unknown) {
    if (!disposed && current === request) {
      toast.error(`${t('settings.localData.loadFailed')}: ${errString(error)}`)
    }
  } finally {
    if (!disposed && current === request) loading.value = false
  }
}

onMounted(() => {
  void extensions.loadAsync().catch(() => undefined)
  void reloadAsync()
})

onBeforeUnmount(() => {
  disposed = true
})
</script>

<template>
  <section class="flex flex-col gap-4" data-testid="local-data-view">
    <p class="px-1 text-sm text-muted-foreground">
      {{ t('settings.localData.description') }}
    </p>

    <div class="flex justify-end">
      <UiButton
        variant="outline"
        size="sm"
        :disabled="loading"
        data-testid="local-data-refresh"
        @click="reloadAsync"
      >
        <Icon name="lucide:refresh-cw" class="size-4" />
        {{ t('settings.localData.refresh') }}
      </UiButton>
    </div>

    <template v-if="overview !== null">
      <SettingsGroup>
        <SettingsRow
          :title="t('settings.localData.total')"
          :description="t('settings.localData.totalHint')"
          data-testid="local-data-total"
        >
          <span class="font-medium tabular-nums">
            {{ formatKindSize(overview.totalBytes) }}
          </span>
        </SettingsRow>
      </SettingsGroup>

      <template v-for="section in sections" :key="section.id">
        <template v-if="groups(section).length > 0">
          <h2 class="px-1 text-sm font-semibold">{{ section.label }}</h2>
          <SettingsGroup
            v-for="group in groups(section)"
            :key="group.id"
            :label="group.label"
            :data-testid="`local-data-${section.id}-${group.id}`"
          >
            <SettingsLocalDataKindRow
              v-for="kind in group.kinds"
              :key="kind.id"
              :kind="kind"
              :extension-name="
                isExtensionKind(kind)
                  ? extensionNameOf(kind.extensionId)
                  : undefined
              "
            />
          </SettingsGroup>
        </template>
      </template>

      <SettingsGroup>
        <SettingsRow
          :title="t('settings.localData.vaultFile')"
          :description="t('settings.localData.vaultFileHint')"
          data-testid="local-data-vault-file"
        >
          <span class="tabular-nums">
            {{ formatKindSize(overview.vaultFileBytes) }}
          </span>
        </SettingsRow>
        <SettingsRow
          :title="t('settings.localData.freeInFile')"
          data-testid="local-data-free-in-file"
        >
          <span class="tabular-nums">
            {{ formatKindSize(overview.freeInFileBytes) }}
          </span>
        </SettingsRow>
      </SettingsGroup>
    </template>
  </section>
</template>
