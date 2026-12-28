<script setup lang="ts">
/**
 * The editor of a contact (spec 051, FR-002, FR-003, FR-007): a new one (`entry/new/edit`, in the
 * group of `?group=` when given) or an existing one. Name parts, organization and note, any number
 * of values of every known kind, the groups, and for a new one the phones it goes to (FR-018c,
 * "only in haex-vault" unless chosen). Saving sends only what changed (`toPatch`), so values of kinds
 * this version does not know stay as they are; the backend checks every value and says what it
 * refuses. The own contact also shows its vault address, read-only (spec 060 FR-005). Leaving with
 * unsaved input asks first (spec 051 FR-007b).
 */
import { toast } from 'vue-sonner'
import type { TargetInput } from '@bindings/TargetInput'
import {
  cloneDraft,
  draftOf,
  emptyDraft,
  HEAD_FIELDS,
  isEdited,
  newValue,
  toInput,
  toPatch,
  type Draft,
  type HeadField,
} from '~/lib/contacts/draft'
import { HAEX_ADDRESS_KINDS, KINDS } from '~/lib/contacts/kinds'
import { focusAfterMenu } from '~/lib/contacts/menuFocus'
import { NEW_CONTACT } from '~/lib/contacts/registry'
import { SELF_CONTACT_ID } from '~/lib/contacts/self'

const { t } = useI18n()
const fieldLabels = useFieldLabels()
const { errString } = useErrorString()
const router = useTabRouter()
const tab = useWmTab()
const store = useContactsStore()
const { getAsync, createAsync, updateAsync } = useContacts()
const { kindName } = useContactLabels()

const id = computed(() => router.route.params.id ?? NEW_CONTACT)
const isNew = computed(() => id.value === NEW_CONTACT)
const isSelf = computed(() => id.value === SELF_CONTACT_ID)

const before = ref<Draft | null>(null)
const draft = ref<Draft>(emptyDraft())
const targets = ref<TargetInput[]>([])
const saving = ref(false)
const missing = ref(false)

async function loadAsync() {
  if (isNew.value) {
    const group = router.route.query.group
    draft.value = emptyDraft(group ? [group] : [])
    draft.value.values = [newValue('phone'), newValue('email')]
    targets.value = []
    before.value = cloneDraft(draft.value)
    return
  }
  try {
    const contact = await getAsync(id.value)
    before.value = draftOf(contact)
    draft.value = draftOf(contact)
    missing.value = false
  } catch {
    before.value = null
    missing.value = true
  }
}
watch(id, loadAsync, { immediate: true })

const dirty = computed(
  () =>
    before.value !== null &&
    (isEdited(before.value, draft.value) || targets.value.length > 0),
)
const {
  askingToLeave,
  saveAndLeaveAsync,
  discardAndLeave,
  stay,
  dispose: disposeGuard,
} = useUnsavedLeave(tab, {
  reasonKey: 'contacts.unsaved.reason',
  dirty: () => dirty.value,
  saveAsync: () => saveAsync(),
  // Only its own place keeps the editor and the draft.
  keepsEditor: (to) => to.path === `/entry/${id.value}/edit`,
})
onBeforeUnmount(disposeGuard)

/** The kinds the menu offers: the own contact has no haex-vault addresses to type in, haex-vault knows its
 * own (spec 060 FR-005). */
const offeredKinds = computed(() =>
  KINDS.filter(
    (kind) =>
      !(
        isSelf.value &&
        (HAEX_ADDRESS_KINDS as readonly string[]).includes(kind.id)
      ),
  ),
)

/** Name fields shown at once; the rest behind "more". */
const NAME_FIELDS: readonly HeadField[] = ['givenName', 'familyName']
const MORE_FIELDS = computed<readonly HeadField[]>(() =>
  HEAD_FIELDS.filter(
    (field) =>
      !NAME_FIELDS.includes(field) &&
      // The own contact is always "Ich": it has no display name to enter (spec 060 FR-003).
      !(isSelf.value && field === 'displayName') &&
      field !== 'note' &&
      field !== 'organization' &&
      field !== 'jobTitle',
  ),
)
const showMore = ref(false)

const form = useTemplateRef<HTMLFormElement>('form')

/** A value was just added from the menu: its first field takes the focus when the menu closes. */
let focusAdded = false

function addValue(kind: string) {
  draft.value.values = [...draft.value.values, newValue(kind)]
  focusAdded = true
}

/** The menu would hand the focus back to its button as it closes, taking it from the field the user
 * starts typing in; the new value's first field gets it instead, unless a field of the form holds
 * it already (the user typed before the menu finished closing). */
function onMenuClosed(event: Event) {
  if (!focusAdded) return
  focusAdded = false
  event.preventDefault()
  const active = document.activeElement
  const editable =
    active instanceof HTMLElement && active.matches('input, textarea, select')
  if (
    focusAfterMenu({
      inForm: Boolean(active && form.value?.contains(active)),
      editable,
    }) === 'keep'
  )
    return
  const rows = form.value?.querySelectorAll<HTMLElement>(
    '[data-testid^="contacts-editor-value-"]',
  )
  rows?.[rows.length - 1]?.querySelector<HTMLElement>('input')?.focus()
}

function removeValue(index: number) {
  draft.value.values = draft.value.values.filter((_, i) => i !== index)
}

function toggleGroup(groupId: string, member: boolean) {
  const groups = new Set(draft.value.groups)
  if (member) groups.add(groupId)
  else groups.delete(groupId)
  draft.value.groups = [...groups]
}

let running: Promise<boolean> | null = null

/** One save at a time: closing while one runs waits for it instead of writing twice. */
function saveAsync(): Promise<boolean> {
  running ??= writeAsync().finally(() => {
    running = null
  })
  return running
}

async function writeAsync() {
  saving.value = true
  try {
    if (isNew.value) {
      const contact = await createAsync({
        ...toInput(draft.value),
        targets: targets.value,
      })
      await store.quietReloadAsync()
      // Saved: nothing is left to ask about on the way out.
      before.value = null
      await router.replace(`/entry/${contact.id}`)
    } else if (before.value) {
      const patch = toPatch(before.value, draft.value)
      if (patch) await updateAsync(id.value, patch)
      await store.quietReloadAsync()
      before.value = null
      await router.replace(`/entry/${id.value}`)
    }
    return true
  } catch (cause) {
    toast.error(errString(cause))
    return false
  } finally {
    saving.value = false
  }
}

function cancel() {
  void router.replace(isNew.value ? '/' : `/entry/${id.value}`)
}

/** Discarding puts the stored input back, so the move on is not held again. */
function discard() {
  discardAndLeave(() => {
    draft.value = before.value ? cloneDraft(before.value) : emptyDraft()
    targets.value = []
  }, cancel)
}
</script>

<template>
  <form
    ref="form"
    class="flex min-h-0 flex-col gap-4 p-3"
    data-testid="contacts-editor"
    @submit.prevent="saveAsync"
  >
    <div class="flex items-center gap-2">
      <h1 class="min-w-0 flex-1 truncate px-1 text-2xl font-semibold">
        {{
          isNew ? t('contacts.editor.newTitle') : t('contacts.editor.editTitle')
        }}
      </h1>
      <UiButton
        type="button"
        variant="outline"
        data-testid="contacts-editor-cancel"
        @click="cancel"
      >
        {{ t('contacts.cancel') }}
      </UiButton>
      <UiButton
        type="submit"
        :loading="saving"
        data-testid="contacts-editor-save"
      >
        {{ t('contacts.save') }}
      </UiButton>
    </div>

    <p v-if="missing" class="p-4 text-muted-foreground">
      {{ t('contacts.missing') }}
    </p>

    <!-- Nothing can be typed while a save runs: it would not be part of it. -->
    <div v-else class="flex flex-col gap-4" :inert="saving || undefined">
      <SettingsGroup :label="t('contacts.editor.name')">
        <li class="grid gap-2 px-4 py-3 sm:grid-cols-2">
          <UiInput
            v-for="field in NAME_FIELDS"
            :id="`contacts-${field}`"
            :key="field"
            v-model="draft.head[field]"
            :label="t(`contacts.fields.${field}`)"
            :labels="fieldLabels.input.value"
            label-bg="var(--muted)"
            :data-testid="`contacts-field-${field}`"
          />
          <template v-if="showMore">
            <UiInput
              v-for="field in MORE_FIELDS"
              :id="`contacts-${field}`"
              :key="field"
              v-model="draft.head[field]"
              :label="t(`contacts.fields.${field}`)"
              :labels="fieldLabels.input.value"
              label-bg="var(--muted)"
              :data-testid="`contacts-field-${field}`"
            />
          </template>
          <UiButton
            v-else
            type="button"
            variant="link"
            class="h-auto justify-start whitespace-normal p-0 text-left font-normal sm:col-span-2"
            data-testid="contacts-editor-more"
            @click="showMore = true"
          >
            {{ t('contacts.editor.moreName') }}
          </UiButton>
        </li>
      </SettingsGroup>

      <SettingsGroup :label="t('contacts.editor.work')">
        <li class="grid gap-2 px-4 py-3 sm:grid-cols-2">
          <UiInput
            v-for="field in ['organization', 'jobTitle'] as const"
            :id="`contacts-${field}`"
            :key="field"
            v-model="draft.head[field]"
            :label="t(`contacts.fields.${field}`)"
            :labels="fieldLabels.input.value"
            label-bg="var(--muted)"
            :data-testid="`contacts-field-${field}`"
          />
        </li>
      </SettingsGroup>

      <SettingsGroup :label="t('contacts.editor.values')">
        <ContactsValueEditor
          v-for="(value, index) in draft.values"
          :key="value.id ?? `new-${index}`"
          v-model="draft.values[index]!"
          @remove="removeValue(index)"
        />
        <li class="px-4 py-3">
          <ShadcnDropdownMenu>
            <ShadcnDropdownMenuTrigger as-child>
              <UiButton
                type="button"
                variant="outline"
                data-testid="contacts-editor-add-value"
              >
                <Icon name="lucide:plus" class="size-4" />
                {{ t('contacts.editor.addValue') }}
              </UiButton>
            </ShadcnDropdownMenuTrigger>
            <ShadcnDropdownMenuContent
              align="start"
              @close-auto-focus="onMenuClosed"
            >
              <ShadcnDropdownMenuItem
                v-for="kind in offeredKinds"
                :key="kind.id"
                class="gap-2"
                :data-testid="`contacts-editor-add-${kind.id}`"
                @select="addValue(kind.id)"
              >
                <Icon :name="kind.icon" class="size-4" />
                {{ kindName(kind.id) }}
              </ShadcnDropdownMenuItem>
            </ShadcnDropdownMenuContent>
          </ShadcnDropdownMenu>
        </li>
      </SettingsGroup>

      <ContactsOwnVaultAddress v-if="isSelf" />

      <SettingsGroup :label="t('contacts.fields.note')">
        <li class="px-4 py-3">
          <UiTextarea
            id="contacts-note"
            v-model="draft.head.note"
            :label="t('contacts.fields.note')"
            label-bg="var(--muted)"
            rows="4"
            data-testid="contacts-field-note"
          />
        </li>
      </SettingsGroup>

      <ContactsTargetPicker v-if="isNew" v-model="targets" />

      <SettingsGroup
        v-if="store.groups.length"
        :label="t('contacts.editor.groups')"
      >
        <li v-for="group in store.groups" :key="group.id" class="px-4 py-3">
          <label class="flex items-center gap-3">
            <ShadcnCheckbox
              :model-value="draft.groups.includes(group.id)"
              :data-testid="`contacts-editor-group-${group.id}`"
              @update:model-value="toggleGroup(group.id, $event === true)"
            />
            <span>{{ group.name }}</span>
          </label>
        </li>
      </SettingsGroup>
    </div>

    <PasswordsUnsavedDialog
      :open="askingToLeave"
      @save="saveAndLeaveAsync(saveAsync)"
      @discard="discard"
      @stay="stay"
    />
  </form>
</template>
