<script setup lang="ts">
/**
 * "Allgemein → Daten auf diesem Gerät" (spec 112, US1): every kind of data that stays on this device
 * with its size, what it is for and whether a person may delete it. The sizes add up to the total;
 * the vault file is shown apart. The backend returns ids and numbers; the texts are keyed by the
 * kind's id (`lib/localData.ts`). Opening or pressing the button reads the sizes again, and an answer
 * that arrives after a newer request was sent is ignored. A deletion (US2) is confirmed first and runs
 * one at a time (so is the deletion of everything, US4, behind one confirmation); the page reads the sizes again when it ends and whenever the backend says the data
 * changed (`local-data://changed`). An extension's data its author did not declare safe to delete is
 * deleted at the person's own risk, behind a warning they tick (US5, FR-015); before either kind of
 * an extension goes, the extension's tabs close.
 */
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type { LocalDataKind } from '@bindings/LocalDataKind'
import type { LocalDataOverview } from '@bindings/LocalDataOverview'
import type { LocalDataReport } from '@bindings/LocalDataReport'
import { useActionOrThrow } from '~/composables/useActionOrThrow'
import {
  clearAllPlan,
  clearAllResultOf,
  deletionFailureOf,
  deletionResultOf,
  formatKindSize,
  groupKinds,
  isExtensionKind,
  needsAcknowledgement,
  textKey,
  type KindGroup,
} from '~/lib/localData'
import { tabOfExtension } from '~/lib/extensions/apps'

const { t } = useI18n()
const { errString } = useErrorString()
const extensions = useExtensionsStore()
const wm = useWindowManagerStore()

const overview = ref<LocalDataOverview | null>(null)
const loading = ref(false)
let disposed = false
let request = 0

/** The kind the person is asked to confirm, and the one being deleted. */
const pending = ref<LocalDataKind | null>(null)
/** The at-own-risk kind whose warning is open (FR-015). */
const risky = ref<LocalDataKind | null>(null)
const clearing = ref(false)
const clearKind = useActionOrThrow('settings.localData.clear')
const clearEverything = useActionOrThrow('settings.localData.clearAll')
const askingAll = ref(false)
const includeShared = ref(false)
let unlisten: UnlistenFn | null = null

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
      id: 'at-own-risk',
      label: t('settings.localData.atOwnRisk'),
      kinds: section.atOwnRisk,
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

function paramsOf(kind: LocalDataKind): Record<string, string> {
  return {
    name: extensionNameOf(kind.extensionId) ?? kind.extensionId ?? '',
  }
}

function titleOf(kind: LocalDataKind): string {
  return t(textKey(kind, 'name'), paramsOf(kind))
}

function ask(kind: LocalDataKind) {
  if (clearing.value) return
  if (needsAcknowledgement(kind)) risky.value = kind
  else pending.value = kind
}

/** Closes every tab of the extension, so no frame keeps working with data that is about to go.
 * Gives `false` when a tab would not close: the deletion must not run while one is open. */
function closeTabsOf(extensionId: string): boolean {
  let last = ''
  for (;;) {
    const found = tabOfExtension(wm.windows, extensionId)
    if (!found) return true
    // The same tab twice in a row: closing it did nothing.
    if (found.tabId === last) return false
    last = found.tabId
    // action-exempt: closing the extension's tabs is part of the deletion the person confirmed
    // (the dialog says so); no agent action covers it, the deletion itself is a guardrail.
    wm.closeTab(found.windowId, found.tabId)
  }
}

/** Closes the tabs of the extension of `kind`, if it is one of an extension's; throws when one stays
 * open, which the caller shows as a toast. */
function closeTabsOfKind(kind: LocalDataKind) {
  if (!isExtensionKind(kind) || !kind.extensionId) return
  if (!closeTabsOf(kind.extensionId)) {
    throw new Error(
      t('settings.localData.tabsStillOpen', { name: titleOf(kind) }),
    )
  }
}

/** Whether anything may be deleted at all, with the shared kinds counted. */
const somethingToClear = computed(
  () => clearAllPlan(overview.value?.kinds ?? [], true).length > 0,
)

function askAll() {
  if (clearing.value) return
  includeShared.value = false
  askingAll.value = true
}

function nameOfKind(id: string): string {
  const kind = overview.value?.kinds.find((candidate) => candidate.id === id)
  return kind ? titleOf(kind) : id
}

async function clearAllAsync() {
  // A second press while one deletion runs does nothing.
  if (!askingAll.value || clearing.value) return
  clearing.value = true
  try {
    // The confirmation of an extension's cache says its open windows are closed (FR-005).
    for (const kind of clearAllPlan(
      overview.value?.kinds ?? [],
      includeShared.value,
    )) {
      closeTabsOfKind(kind)
    }
    const reports = (await clearEverything({
      kindIds: clearAllPlan(
        overview.value?.kinds ?? [],
        includeShared.value,
      ).map((kind) => kind.id),
      includeShared: includeShared.value,
    })) as LocalDataReport[]
    if (disposed) return
    const result = clearAllResultOf(reports)
    const lines = result.kinds.flatMap((outcome) => [
      t('settings.localData.clearAllResultKind', {
        name: nameOfKind(outcome.kindId),
        size: formatKindSize(outcome.freedBytes),
      }),
      ...(outcome.needsBytes === null
        ? []
        : [
            t('settings.localData.resultNeedsRoom', {
              size: formatKindSize(outcome.needsBytes),
            }),
          ]),
      ...outcome.left.map((item) =>
        t('settings.localData.clearAllResultKindLeft', {
          name: nameOfKind(outcome.kindId),
          what: item.what,
          why: item.why,
        }),
      ),
      ...(outcome.measurementError === null
        ? []
        : [
            t('settings.localData.resultMeasurement', {
              name: nameOfKind(outcome.kindId),
            }),
          ]),
    ])
    const description = [
      t('settings.localData.resultFreed', {
        size: formatKindSize(result.freedBytes),
      }),
      ...lines,
    ].join('\n')
    if (
      result.kinds.every(
        (outcome) => outcome.complete && outcome.measurementError === null,
      )
    ) {
      toast.success(t('settings.localData.clearAllResultTitle'), {
        description,
      })
    } else {
      toast.error(t('settings.localData.clearAllResultAttentionTitle'), {
        description,
      })
    }
  } catch (error: unknown) {
    if (disposed) return
    toast.error(`${t('settings.localData.clearFailed')}: ${errString(error)}`)
  } finally {
    clearing.value = false
    askingAll.value = false
  }
  await reloadAsync()
}

async function clearAsync() {
  const kind = pending.value ?? risky.value
  // A second press while one deletion runs does nothing.
  if (!kind || clearing.value) return
  // Only the warning the person ticked carries the acknowledgement.
  const acknowledgeRisk = risky.value !== null && kind === risky.value
  clearing.value = true
  try {
    closeTabsOfKind(kind)
    const report = (await clearKind({
      kindId: kind.id,
      acknowledgeRisk,
    })) as LocalDataReport
    if (disposed) return
    const outcome = deletionResultOf(report)
    const freed = t('settings.localData.resultFreed', {
      size: formatKindSize(outcome.freedBytes),
    })
    if (outcome.complete && outcome.measurementError === null) {
      toast.success(
        t('settings.localData.resultTitle', { name: titleOf(kind) }),
        { description: freed },
      )
    } else {
      const details = [
        freed,
        ...(outcome.needsBytes === null
          ? []
          : [
              t('settings.localData.resultNeedsRoom', {
                size: formatKindSize(outcome.needsBytes),
              }),
            ]),
        ...outcome.left.map(
          (item) =>
            `${t('settings.localData.resultLeft', { what: item.what })}: ${item.why}`,
        ),
        ...(outcome.measurementError === null
          ? []
          : [
              t('settings.localData.resultMeasurement', {
                name: titleOf(kind),
              }),
            ]),
      ].join('\n')
      toast.error(
        t('settings.localData.resultAttentionTitle', { name: titleOf(kind) }),
        { description: details },
      )
    }
  } catch (error: unknown) {
    if (disposed) return
    const failure = deletionFailureOf(error)
    toast.error(
      failure.kind === 'busy'
        ? `${t('settings.localData.busyNow')}: ${failure.reason}`
        : `${t('settings.localData.clearFailed')}: ${errString(error)}`,
    )
  } finally {
    clearing.value = false
    pending.value = null
    risky.value = null
  }
  await reloadAsync()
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
  void listen('local-data://changed', () => void reloadAsync())
    .then((stop) => {
      if (disposed) stop()
      else unlisten = stop
    })
    .catch(() => undefined)
})

onBeforeUnmount(() => {
  disposed = true
  unlisten?.()
})
</script>

<template>
  <section class="flex flex-col gap-4" data-testid="local-data-view">
    <p class="px-1 text-sm text-muted-foreground">
      {{ t('settings.localData.description') }}
    </p>

    <div class="flex flex-wrap justify-end gap-2">
      <UiButton
        variant="destructive"
        size="sm"
        :disabled="clearing || !somethingToClear"
        data-testid="local-data-clear-all"
        @click="askAll"
      >
        <Icon name="lucide:trash-2" class="size-4" />
        {{ t('settings.localData.clearAll') }}
      </UiButton>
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

    <SettingsLocalDataClearDialog
      :kind="pending"
      :title="pending ? titleOf(pending) : ''"
      :params="pending ? paramsOf(pending) : {}"
      :busy="clearing"
      @confirm="clearAsync"
      @cancel="pending = null"
    />

    <SettingsLocalDataRiskDialog
      :kind="risky"
      :name="risky ? (paramsOf(risky).name ?? '') : ''"
      :busy="clearing"
      @confirm="clearAsync"
      @cancel="risky = null"
    />

    <SettingsLocalDataClearAllDialog
      v-model:include-shared="includeShared"
      :open="askingAll"
      :kinds="overview?.kinds ?? []"
      :params-of="paramsOf"
      :busy="clearing"
      @confirm="clearAllAsync"
      @cancel="askingAll = false"
    />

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
              :disabled="clearing"
              :extension-name="
                isExtensionKind(kind)
                  ? extensionNameOf(kind.extensionId)
                  : undefined
              "
              @clear="ask"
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
