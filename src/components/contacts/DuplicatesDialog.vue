<script setup lang="ts">
/**
 * "Merge duplicates" (spec 119, US4): the groups that look like one person (ticked, they merge)
 * and the uncertain pairs, each with "decide later" (the default), "merge" or "two people". Nothing
 * is written before the confirmation; a merge cannot be undone.
 */
import type { DuplicatesOverview } from '@bindings/DuplicatesOverview'
import { toast } from 'vue-sonner'
import {
  describeContact,
  expectedMerges,
  hasWork,
  initialSelection,
  mergeArgs,
  pairKey,
  type PairChoice,
} from '~/lib/contacts/duplicates'

const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ done: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const store = useContactsStore()
const duplicates = useContactsDuplicates()

const overview = shallowRef<DuplicatesOverview | null>(null)
const winners = ref<Set<string>>(new Set())
const pairs = ref<Record<string, PairChoice>>({})
const loading = ref(false)
const busy = ref(false)
let loadGeneration = 0

watch(
  open,
  async (now) => {
    const generation = ++loadGeneration
    if (!now) return
    overview.value = null
    winners.value = new Set()
    pairs.value = {}
    loading.value = true
    try {
      const found = await duplicates.listAsync()
      if (generation !== loadGeneration || !open.value) return
      overview.value = found
      winners.value = new Set(initialSelection(found).winners)
      pairs.value = {}
    } catch (cause) {
      if (generation === loadGeneration && open.value) {
        toast.error(errString(cause))
      }
    } finally {
      if (generation === loadGeneration) loading.value = false
    }
  },
  { immediate: true },
)

const selection = computed(() => ({
  winners: winners.value,
  pairs: pairs.value,
}))
const workToDo = computed(
  () => !!overview.value && hasWork(overview.value, selection.value),
)
const isEmpty = computed(
  () =>
    !!overview.value &&
    overview.value.clear.length === 0 &&
    overview.value.uncertain.length === 0,
)

function tick(winner: string, on: boolean) {
  const next = new Set(winners.value)
  if (on) next.add(winner)
  else next.delete(winner)
  winners.value = next
}

async function confirmAsync() {
  const found = overview.value
  if (!found) return
  const generation = loadGeneration
  const args = mergeArgs(found, selection.value)
  busy.value = true
  try {
    if (
      args.groups.length > 0 ||
      args.pairs.length > 0 ||
      args.keepApart.length > 0
    ) {
      // action-exempt: the merge is the person's own decision; no agent action covers it.
      const merged = await duplicates.mergeAsync(args)
      if (merged < expectedMerges(args)) {
        toast.error(t('contacts.duplicates.notAllMerged'))
      }
    }
    await store.quietReloadAsync()
    if (generation !== loadGeneration || !open.value) return
    open.value = false
    emit('done')
  } catch (cause) {
    if (generation === loadGeneration && open.value) {
      toast.error(errString(cause))
    }
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <ShadcnAlertDialog
    :open="open"
    @update:open="(value: boolean) => !busy && (open = value)"
  >
    <ShadcnAlertDialogContent
      class="max-h-[85vh] overflow-y-auto"
      data-testid="contacts-duplicates"
    >
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>{{
          t('contacts.duplicates.title')
        }}</ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription>
          {{ t('contacts.duplicates.description') }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>

      <p v-if="loading" class="text-sm text-muted-foreground" role="status">
        {{ t('contacts.duplicates.loading') }}
      </p>
      <p
        v-else-if="isEmpty"
        class="text-sm text-muted-foreground"
        data-testid="contacts-duplicates-none"
      >
        {{ t('contacts.duplicates.none') }}
      </p>

      <template v-if="overview && !loading">
        <p
          v-if="overview.heldBack"
          class="rounded-lg bg-muted p-3 text-sm"
          data-testid="contacts-duplicates-held-back"
        >
          {{ t('contacts.duplicates.heldBack') }}
        </p>

        <section
          v-if="overview.clear.length > 0"
          class="flex flex-col gap-2"
          data-testid="contacts-duplicates-clear"
        >
          <h3 class="text-sm font-semibold">
            {{ t('contacts.duplicates.clear') }}
          </h3>
          <p class="text-xs text-muted-foreground">
            {{ t('contacts.duplicates.clearHint') }}
          </p>
          <label
            v-for="group in overview.clear"
            :key="group.winner.id"
            class="flex items-start gap-3 rounded-lg bg-muted p-3 text-sm"
            data-testid="contacts-duplicates-group"
          >
            <ShadcnCheckbox
              :disabled="busy"
              :model-value="winners.has(group.winner.id)"
              data-testid="contacts-duplicates-group-tick"
              @update:model-value="tick(group.winner.id, $event === true)"
            />
            <span class="flex min-w-0 flex-col gap-1">
              <span>{{
                describeContact(group.winner, t('contacts.duplicates.noName'))
              }}</span>
              <span
                v-for="loser in group.losers"
                :key="loser.id"
                class="text-muted-foreground"
              >
                {{
                  t('contacts.duplicates.mergeDirection', {
                    loser: describeContact(
                      loser,
                      t('contacts.duplicates.noName'),
                    ),
                    winner: describeContact(
                      group.winner,
                      t('contacts.duplicates.noName'),
                    ),
                  })
                }}
              </span>
            </span>
          </label>
        </section>

        <section
          v-if="overview.uncertain.length > 0"
          class="flex flex-col gap-3"
          data-testid="contacts-duplicates-pairs"
        >
          <h3 class="text-sm font-semibold">
            {{ t('contacts.duplicates.uncertain') }}
          </h3>
          <div
            v-for="pair in overview.uncertain"
            :key="pairKey(pair.first.id, pair.second.id)"
            class="flex flex-col gap-2 rounded-lg bg-muted p-3 text-sm"
            data-testid="contacts-duplicates-pair"
          >
            <p>
              {{ describeContact(pair.first, t('contacts.duplicates.noName')) }}
            </p>
            <p>
              {{
                describeContact(pair.second, t('contacts.duplicates.noName'))
              }}
            </p>
            <ShadcnRadioGroup
              :disabled="busy"
              :model-value="
                pairs[pairKey(pair.first.id, pair.second.id)] ?? 'later'
              "
              class="flex flex-wrap gap-4"
              @update:model-value="
                pairs[pairKey(pair.first.id, pair.second.id)] =
                  $event as PairChoice
              "
            >
              <label class="flex items-center gap-2">
                <ShadcnRadioGroupItem
                  value="later"
                  data-testid="contacts-duplicates-later"
                />
                {{ t('contacts.duplicates.later') }}
              </label>
              <label class="flex items-center gap-2">
                <ShadcnRadioGroupItem
                  value="merge"
                  data-testid="contacts-duplicates-merge"
                />
                {{ t('contacts.duplicates.merge') }}
              </label>
              <label class="flex items-center gap-2">
                <ShadcnRadioGroupItem
                  value="apart"
                  data-testid="contacts-duplicates-apart"
                />
                {{ t('contacts.duplicates.apart') }}
              </label>
            </ShadcnRadioGroup>
          </div>
        </section>
      </template>

      <ShadcnAlertDialogFooter>
        <ShadcnAlertDialogCancel :disabled="busy">{{
          t('contacts.duplicates.cancel')
        }}</ShadcnAlertDialogCancel>
        <UiButton
          :loading="busy"
          :disabled="loading || !workToDo"
          data-testid="contacts-duplicates-confirm"
          @click="confirmAsync"
        >
          {{ t('contacts.duplicates.confirm') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
