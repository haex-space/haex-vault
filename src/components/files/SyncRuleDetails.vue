<script setup lang="ts">
/**
 * The details of one sync rule under its row (spec 061 US4, FR-025): when it last ran, its
 * direction and how it deletes, why its source is invalid or why it waits, the deletions waiting
 * for the user, the conflict copies, the deviations and the files that failed.
 */
import type { SyncRuleSide } from '@bindings/SyncRuleSide'
import type { SyncRuleView } from '@bindings/SyncRuleView'

defineProps<{
  view: SyncRuleView
  /** The names of both places, as the overview shows them. */
  labels: Record<SyncRuleSide, string>
  /** The text of the rule's last run, as its row shows it. */
  lastRun: string
}>()

const emit = defineEmits<{ changed: [] }>()

const { t, te } = useI18n()

/** The reason a file rule's source is invalid, translated; the status carries a key. */
function invalidReason(reason: string | null): string {
  const key = `files.syncRules.file.invalidReason.${reason}`
  return reason && te(key)
    ? t(key)
    : t('files.syncRules.file.invalidReason.noFile')
}
</script>

<template>
  <div
    class="flex flex-col gap-1 bg-muted/30 px-3 py-2 text-xs text-muted-foreground"
    :data-testid="`files-sync-rule-details-${view.rule.name}`"
  >
    <span>{{ lastRun }}</span>
    <span>
      {{ t('files.syncRules.direction.label') }}:
      {{ t(`files.syncRules.direction.${view.rule.direction}`) }}
      <template v-if="view.rule.sourceKind === 'folder'">
        · {{ t('files.syncRules.deleteMode.label') }}:
        {{ t(`files.syncRules.deleteMode.${view.rule.deleteMode}`) }}
      </template>
    </span>
    <span
      v-if="view.status.state === 'invalidSource'"
      class="text-warning"
      :data-testid="`files-sync-rule-invalid-reason-${view.rule.name}`"
      >{{ invalidReason(view.status.reason) }}</span
    >
    <FilesSyncRulePending
      v-if="view.status.pendingDeletes > 0"
      :view="view"
      :labels="labels"
      @changed="emit('changed')"
    />
    <div
      v-if="view.status.conflictCopies.length"
      class="flex flex-col gap-1"
      :data-testid="`files-sync-rule-conflicts-${view.rule.name}`"
    >
      <span class="text-xs text-muted-foreground">{{
        t('files.syncRules.conflicts', view.status.conflictCopies.length)
      }}</span>
      <ul class="flex flex-col gap-1">
        <li
          v-for="copy in view.status.conflictCopies"
          :key="copy"
          class="truncate text-xs"
        >
          {{ copy }}
        </li>
      </ul>
    </div>
    <span
      v-if="
        view.status.reason &&
        (view.status.state === 'waiting' || view.status.state === 'error')
      "
      class="text-warning"
      >{{ view.status.reason }}</span
    >
    <span v-if="view.status.deviations > 0">{{
      t('files.syncRules.deviations', {
        count: view.status.deviations,
      })
    }}</span>
    <ul v-if="view.status.errors.length" class="flex flex-col gap-1">
      <li
        v-for="failure in view.status.errors"
        :key="failure.path"
        class="text-destructive"
      >
        {{ failure.path }}: {{ failure.reason }}
      </li>
    </ul>
  </div>
</template>
