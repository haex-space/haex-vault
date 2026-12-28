<script setup lang="ts">
/**
 * The last step of the import (spec 034, US7, FR-023): the numbers of the report and the places to
 * rework by hand, grouped by entry, with a button that opens the entry and one that saves the report
 * as a text file.
 */
import { toast } from 'vue-sonner'
import type { ImportReport } from '@bindings/ImportReport'
import { groupReport } from '~/lib/passwords/importReport'

const LIMIT_MIB = 25

const props = defineProps<{ report: ImportReport }>()

const emit = defineEmits<{ another: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const { importReportSaveAsync } = usePasswords()
const { pickSaveTargetAsync } = usePickedFile()

const groups = computed(() => groupReport(props.report.needsAttention))

async function saveReportAsync() {
  const target = await pickSaveTargetAsync('import-report.txt')
  if (!target) return
  try {
    await importReportSaveAsync(props.report, target)
    toast.success(t('passwords.import.reportSaved'))
  } catch (cause) {
    toast.error(errString(cause))
  }
}

function rowText(row: ImportReport['needsAttention'][number]): string {
  return t(`passwords.import.kinds.${row.kind}`, {
    field: row.field ?? '',
    file: row.fileName ?? '',
    size:
      row.sizeMib === null || row.sizeMib === undefined
        ? ''
        : row.sizeMib.toFixed(2),
    limit: LIMIT_MIB,
  })
}
</script>

<template>
  <SettingsGroup :label="t('passwords.import.done')">
    <SettingsRow :title="t('passwords.import.report.imported')">
      <span
        class="tabular-nums"
        data-testid="passwords-import-report-imported"
        >{{ report.imported }}</span
      >
    </SettingsRow>
    <SettingsRow :title="t('passwords.import.report.folders')">
      <span class="tabular-nums">{{ report.folders }}</span>
    </SettingsRow>
    <SettingsRow :title="t('passwords.import.report.attachments')">
      <span class="tabular-nums">{{ report.attachments }}</span>
    </SettingsRow>
    <SettingsRow :title="t('passwords.import.report.passkeys')">
      <span class="tabular-nums">{{ report.passkeys }}</span>
    </SettingsRow>
    <SettingsRow :title="t('passwords.import.report.trashed')">
      <span class="tabular-nums">{{ report.trashed }}</span>
    </SettingsRow>
    <SettingsRow :title="t('passwords.import.report.historyStates')">
      <span class="tabular-nums">{{ report.historyStates }}</span>
    </SettingsRow>
    <SettingsRow :title="t('passwords.import.report.skippedDuplicates')">
      <span class="tabular-nums">{{ report.skippedDuplicates }}</span>
    </SettingsRow>
    <SettingsRow
      v-if="report.referencesConverted + report.referencesLeftAsText > 0"
      :title="t('passwords.import.report.referencesConverted')"
      :description="
        report.referencesLeftAsText > 0
          ? t('passwords.import.report.referencesLeftAsText', {
              count: report.referencesLeftAsText,
            })
          : undefined
      "
      data-testid="passwords-import-references"
    >
      <span class="tabular-nums">{{ report.referencesConverted }}</span>
    </SettingsRow>
  </SettingsGroup>

  <template v-if="groups.length">
    <h2 class="px-1 text-sm font-semibold">
      {{ t('passwords.import.needsAttention') }}
    </h2>
    <ul class="flex flex-col gap-2" data-testid="passwords-import-attention">
      <li
        v-for="group in groups"
        :key="group.key"
        class="rounded-xl bg-muted px-4 py-3"
      >
        <div class="flex flex-wrap items-center gap-2">
          <div class="flex min-w-0 flex-1 flex-col">
            <span class="truncate font-medium">
              {{
                group.key === 'source'
                  ? t('passwords.import.sourceGroup')
                  : group.title || t('passwords.untitled')
              }}
            </span>
            <span
              v-if="group.folderPath"
              class="truncate text-sm text-muted-foreground"
            >
              {{ group.folderPath }}
            </span>
          </div>
          <UiButton
            v-if="group.itemId"
            variant="outline"
            size="sm"
            @click="router.push(`/entry/${group.itemId}`)"
          >
            {{ t('passwords.import.openEntry') }}
          </UiButton>
        </div>
        <ul class="mt-2 list-disc pl-5 text-sm">
          <li v-for="(row, index) in group.rows" :key="index">
            {{ rowText(row) }}
          </li>
        </ul>
      </li>
    </ul>
  </template>
  <p v-else class="text-sm text-muted-foreground">
    {{ t('passwords.import.nothingToDo') }}
  </p>

  <div class="flex flex-wrap justify-end gap-2">
    <UiButton
      variant="outline"
      data-testid="passwords-import-save-report"
      @click="saveReportAsync"
    >
      <Icon name="lucide:file-down" class="size-4" />
      {{ t('passwords.import.saveReport') }}
    </UiButton>
    <UiButton variant="outline" @click="emit('another')">{{
      t('passwords.import.another')
    }}</UiButton>
    <UiButton @click="router.push('/')">{{
      t('passwords.import.toList')
    }}</UiButton>
  </div>
</template>
