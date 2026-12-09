<script setup lang="ts">
/**
 * The last step of reading a code for a pass (spec 092, FR-034): where the confirmed codes go, a
 * new pass (with its title and kind) or one the vault has, searched like the list. Only the save
 * button writes anything; the dialog keeps the choices so that a step back does not lose them.
 */
import { toast } from 'vue-sonner'
import { displayTitle } from '~/lib/passwords/format'
import { whenText } from '~/lib/passwords/passDate'
import { PASS_KINDS, entryTypeOf } from '~/lib/passwords/passType'
import { filterHeaders } from '~/lib/passwords/search'
import { isInTrash, trashGroupIds } from '~/lib/passwords/tree'
import { newPassCodes, withPicked, type FoundCode } from '~/lib/wallet/capture'

const props = defineProps<{
  /** What the person confirmed in the step before. */
  chosen: FoundCode[]
  /** A save is running (the dialog owns it, see `track`). */
  saving: boolean
  /** Runs the save with the dialog's `saving` set until it ends. The dialog, not this step, owns
   * the state: a close and reopen unmounts this step while the save goes on, and an unmounted
   * component can neither emit nor be heard, so only the dialog can clear it. */
  track: (work: () => Promise<void>) => Promise<void>
}>()
const emit = defineEmits<{ back: [] }>()
const open = defineModel<boolean>('open', { required: true })
const target = defineModel<'new' | 'existing'>('target', { required: true })
const title = defineModel<string>('title', { required: true })
const passKind = defineModel<string>('passKind', { required: true })
const existingId = defineModel<string | null>('existingId', {
  required: true,
})
const query = defineModel<string>('query', { required: true })

const { t, locale } = useI18n()
const { errString } = useErrorString()
const fieldLabels = useFieldLabels()
const router = useTabRouter()
const store = usePasswordsStore()
const { createPassAsync, updatePassAsync, codesAsync } = usePasses()

const KIND_OPTIONS = PASS_KINDS.map((kind) => ({
  value: kind,
  label: t(`passwords.kinds.${kind}`),
}))
const deviceZone = Intl.DateTimeFormat().resolvedOptions().timeZone

/** The passes the vault has, searched like the list. */
const passes = computed(() => {
  const trash = trashGroupIds(store.groups)
  const live = store.headers.filter(
    (header) =>
      entryTypeOf(header) === 'pass' && !isInTrash(header.groupId, trash),
  )
  return filterHeaders(live, { query: query.value }).slice(0, 50)
})

const canSave = computed(
  () =>
    !props.saving &&
    props.chosen.length > 0 &&
    (target.value === 'new' || existingId.value !== null),
)

async function saveAsync() {
  if (!canSave.value) return
  // What the person confirmed, fixed before anything is awaited.
  const confirmed = [...props.chosen]
  await props.track(() => writeAsync(confirmed))
}

async function writeAsync(confirmed: FoundCode[]) {
  try {
    let id: string
    if (target.value === 'new') {
      const created = await createPassAsync({
        title: title.value.trim() || undefined,
        passKind: passKind.value,
        codes: newPassCodes(confirmed),
        keyValues: [],
        tagNames: [],
      })
      id = created.id
    } else {
      id = existingId.value as string
      const header = store.headersById.get(id)
      const stored = await codesAsync(id)
      await updatePassAsync(id, header?.updatedAt ?? '', {
        codes: withPicked(
          stored.map((code) => ({
            id: code.id,
            format: code.format,
            value: code.value,
            label: code.label ?? undefined,
            position: code.position,
          })),
          confirmed,
        ),
      })
    }
    await store.quietReloadAsync()
    open.value = false
    void router.push(`/entry/${id}`)
  } catch (cause) {
    toast.error(errString(cause))
  }
}

function describe(header: (typeof passes.value)[number]): string | undefined {
  return whenText(header, deviceZone, locale.value) ?? undefined
}
</script>

<template>
  <ShadcnRadioGroup v-model="target" class="flex flex-col gap-3">
    <label class="flex items-center gap-2 text-sm">
      <ShadcnRadioGroupItem
        id="wallet-capture-target-new"
        value="new"
        data-testid="wallet-capture-target-new"
      />
      {{ t('wallet.capture.toNew') }}
    </label>
    <label class="flex items-center gap-2 text-sm">
      <ShadcnRadioGroupItem
        id="wallet-capture-target-existing"
        value="existing"
        data-testid="wallet-capture-target-existing"
      />
      {{ t('wallet.capture.toExisting') }}
    </label>
  </ShadcnRadioGroup>

  <SettingsGroup v-if="target === 'new'">
    <li class="px-4 py-3">
      <UiInput
        id="wallet-capture-title"
        v-model="title"
        :label="t('passwords.fields.title')"
        :labels="fieldLabels.input.value"
        label-bg="var(--muted)"
        data-testid="wallet-capture-title"
      />
    </li>
    <li class="px-4 py-3">
      <UiSelect
        id="wallet-capture-kind"
        v-model="passKind"
        :options="KIND_OPTIONS"
        :label="t('wallet.capture.kindAsk')"
        label-bg="var(--muted)"
        data-testid="wallet-capture-kind"
      />
      <p class="px-1 pt-1 text-xs text-muted-foreground">
        {{ t('wallet.capture.placeHint') }}
      </p>
    </li>
  </SettingsGroup>
  <template v-else>
    <UiInput
      v-model="query"
      type="search"
      :label="t('passwords.references.searchEntry')"
      :labels="fieldLabels.input.value"
      data-testid="wallet-capture-search"
    />
    <p
      v-if="passes.length === 0"
      class="py-2 text-center text-sm text-muted-foreground"
    >
      {{ t('passwords.noMatches') }}
    </p>
    <SettingsGroup v-else>
      <SettingsRow
        v-for="header in passes"
        :key="header.id"
        :title="displayTitle(header.title) ?? t('passwords.untitled')"
        :description="
          existingId === header.id
            ? t('wallet.capture.chosen')
            : describe(header)
        "
        navigates
        :data-testid="`wallet-capture-existing-${header.id}`"
        @click="existingId = header.id"
      />
    </SettingsGroup>
  </template>

  <div class="flex flex-wrap justify-end gap-2">
    <UiButton
      type="button"
      variant="outline"
      :disabled="saving"
      @click="emit('back')"
    >
      {{ t('wallet.back') }}
    </UiButton>
    <UiButton
      type="button"
      :loading="saving"
      :disabled="!canSave"
      data-testid="wallet-capture-save"
      @click="saveAsync"
    >
      {{ t('passwords.save') }}
    </UiButton>
  </div>
</template>
