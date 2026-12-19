<script setup lang="ts">
/**
 * The question before a disable, an update or a removal of an extension that still runs a backend
 * call (spec 110 FR-033). Wired to `useRunningChange`; one wording for all three changes.
 */
import { toast } from 'vue-sonner'
import type { RunningChange } from '~/composables/useRunningChange'
import { endsAlongText } from '~/lib/extensions/runningChange'

const props = defineProps<{ change: RunningChange }>()
const { t } = useI18n()
const { errString } = useErrorString()

const open = computed(() => props.change.phase.value !== 'idle')
const asking = computed(() => props.change.phase.value === 'asking')
const work = computed(() => props.change.work.value)
const endsAlong = computed(() =>
  work.value
    ? endsAlongText(work.value, (kind, count) =>
        t(`extensions.frame.activityKind.${kind}`, count),
      )
    : null,
)

/** Closing the question is a cancel; a change that already waits cannot be taken back. */
function onOpenChange(next: boolean) {
  if (!next && asking.value) props.change.choose('cancel')
}

async function endNowAsync() {
  try {
    await props.change.endNowAsync()
  } catch (error) {
    toast.error(errString(error))
  }
}
</script>

<template>
  <ShadcnAlertDialog :open="open" @update:open="onOpenChange">
    <ShadcnAlertDialogContent data-testid="extension-running-change">
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>{{
          asking
            ? t('extensions.runningChange.title', { name: change.name.value })
            : t('extensions.runningChange.waitingTitle', {
                name: change.name.value,
              })
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription as-child>
          <div class="flex flex-col gap-2">
            <template v-if="asking && work">
              <p>
                {{ t('extensions.runningChange.body', work.invocations) }}
              </p>
              <p v-if="work.userWaiting">
                {{ t('extensions.runningChange.userWaiting') }}
              </p>
              <p v-if="endsAlong">
                {{
                  t('extensions.runningChange.endsAlong', { items: endsAlong })
                }}
              </p>
            </template>
            <p v-else>{{ t('extensions.runningChange.waitingBody') }}</p>
          </div>
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <ShadcnAlertDialogFooter>
        <template v-if="asking">
          <UiButton
            variant="outline"
            data-testid="extension-running-cancel"
            @click="change.choose('cancel')"
          >
            {{ t('extensions.runningChange.cancel') }}
          </UiButton>
          <UiButton
            variant="outline"
            data-testid="extension-running-wait"
            @click="change.choose('wait')"
          >
            {{ t('extensions.runningChange.wait') }}
          </UiButton>
          <UiButton
            variant="destructive"
            data-testid="extension-running-end"
            @click="change.choose('end')"
          >
            {{ t('extensions.runningChange.end') }}
          </UiButton>
        </template>
        <UiButton
          v-else
          variant="destructive"
          data-testid="extension-running-end-now"
          @click="endNowAsync"
        >
          {{ t('extensions.runningChange.endNow') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
