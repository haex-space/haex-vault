<script setup lang="ts">
/**
 * "Meine Dateifreigaben" (spec 056 US4, FR-020; spec 071: a list in the panel, like the sync
 * rules): every share of the vault with its source, the device that serves it, its contacts with
 * their level and its state. A filter narrows many shares down. A share opens in the share dialog
 * to change its name and contacts; a contact's access is taken away here at once (FR-024), and a
 * change made on this device shows as waiting until the serving device has seen it (FR-026).
 */
import { toast } from 'vue-sonner'
import type { FileShare } from '@bindings/FileShare'
import type { FileShareGrant } from '@bindings/FileShareGrant'
import type { FilesContactShares } from '@bindings/FilesContactShares'
import { asFilesError } from '~/composables/useFiles'
import { useActionOrThrow } from '~/composables/useActionOrThrow'
import { onVaultTablesChanged } from '~/composables/useVaultData'

const props = defineProps<{
  /** The contacts with a stored card (`Sources.contacts`), for the share dialog. */
  contacts: readonly FilesContactShares[]
}>()

const { t } = useI18n()
const listShares = useActionOrThrow('files.shares.list')
const revokeGrant = useActionOrThrow('files.shares.revoke')

const shares = ref<FileShare[] | null>(null)
const busy = ref(false)
const editing = ref<FileShare | null>(null)
const editOpen = ref(false)
const filter = ref('')
const contactFilter = ref<string[]>([])
let reloadGeneration = 0

function failed(cause: unknown) {
  const code = asFilesError(cause)?.code
  toast.error(code ? t(`files.error.${code}`) : t('files.shares.failed'))
}

async function reloadAsync() {
  const generation = ++reloadGeneration
  try {
    const result = (await listShares()) as FileShare[]
    if (generation !== reloadGeneration) return
    shares.value = result
  } catch (cause) {
    if (generation !== reloadGeneration) return
    failed(cause)
  }
}

onMounted(() => void reloadAsync())
onBeforeUnmount(() => reloadGeneration++)
onVaultTablesChanged(['haex_file_share*'], reloadAsync)

function deviceName(share: FileShare): string {
  if (share.servingDevice.isCurrent)
    return t('files.shares.overview.thisDevice')
  return share.servingDevice.name ?? t('files.peer.unnamed')
}

function stateText(share: FileShare): string {
  return t(`files.shares.overview.state.${share.state}`, {
    device: deviceName(share),
  })
}

function contactName(
  vaultPubkey: string,
  fallback: string | null = null,
): string {
  return (
    props.contacts.find((contact) => contact.vaultPubkey === vaultPubkey)
      ?.contactName ??
    fallback ??
    vaultPubkey.slice(0, 8)
  )
}

function contactText(grant: FileShareGrant): string {
  return contactName(grant.vaultPubkey, grant.contactName)
}

const contactOptions = computed(() =>
  [
    ...new Set(
      (shares.value ?? []).flatMap((share) =>
        share.grants.map((grant) => grant.vaultPubkey),
      ),
    ),
  ],
)

/** The shares whose name, path or a contact's name holds the filter text. */
const rows = computed(() => {
  const needle = filter.value.trim().toLowerCase()
  return (shares.value ?? []).filter((share) => {
    const textMatches =
      !needle ||
      [share.name, share.path, ...share.grants.map(contactText)].some((text) =>
        text.toLowerCase().includes(needle),
      )
    const contactMatches =
      contactFilter.value.length === 0 ||
      share.grants.some((grant) =>
        contactFilter.value.includes(grant.vaultPubkey),
      )
    return textMatches && contactMatches
  })
})

function edit(share: FileShare) {
  editing.value = share
  editOpen.value = true
}

async function revokeAsync(share: FileShare, grant: FileShareGrant) {
  if (busy.value) return
  busy.value = true
  try {
    await revokeGrant({ shareId: share.id, vaultPubkey: grant.vaultPubkey })
    await reloadAsync()
  } catch (cause) {
    failed(cause)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div
    class="@container flex min-h-0 flex-col"
    data-testid="files-shares-overview"
  >
    <div class="flex shrink-0 flex-wrap items-center gap-2 px-2 py-1">
      <UiInput
        v-model="filter"
        class="min-w-0 flex-1"
        type="search"
        :placeholder="t('files.shares.overview.filter')"
        :aria-label="t('files.shares.overview.filter')"
        data-testid="files-shares-filter"
        @keydown.esc="filter = ''"
      >
        <template #prepend>
          <ShadcnInputGroupAddon align="inline-start">
            <Icon name="lucide:search" class="size-4" />
          </ShadcnInputGroupAddon>
        </template>
      </UiInput>
      <SettingsMultiSelect
        v-model="contactFilter"
        class="min-w-40 flex-1"
        :options="contactOptions"
        :all-label="t('files.shares.overview.allContacts')"
        :label="(vault: string) => contactName(vault)"
        :aria-label="t('files.shares.overview.allContacts')"
        data-testid="files-shares-contact-filter"
      />
    </div>
    <div
      v-if="shares && shares.length === 0"
      class="flex flex-1 items-center justify-center p-6 text-sm text-muted-foreground"
      data-testid="files-shares-empty"
    >
      {{ t('files.shares.overview.empty') }}
    </div>
    <div
      v-else-if="shares && rows.length === 0"
      class="flex flex-1 items-center justify-center p-6 text-sm text-muted-foreground"
    >
      {{ t('files.shares.overview.noMatch') }}
    </div>
    <ul v-else-if="shares" class="min-h-0 flex-1 overflow-y-auto" role="list">
      <li
        v-for="share in rows"
        :key="share.id"
        class="flex flex-col gap-2 border-b px-3 py-2"
        :data-testid="`files-shares-overview-${share.name}`"
      >
        <div class="flex items-start gap-3">
          <Icon
            :name="
              share.itemKind === 'folder' ? 'lucide:folder' : 'lucide:file'
            "
            class="mt-0.5 size-4 shrink-0 text-muted-foreground"
          />
          <div class="flex min-w-0 flex-1 flex-col text-sm">
            <span class="truncate font-medium">{{ share.name }}</span>
            <span class="truncate text-xs text-muted-foreground">
              {{ share.path }} · {{ deviceName(share) }}
            </span>
          </div>
          <span
            class="hidden w-56 shrink-0 text-xs @2xl:block"
            :class="
              share.state === 'active'
                ? 'text-muted-foreground'
                : 'text-warning'
            "
            :data-testid="`files-shares-overview-state-${share.name}`"
            >{{ stateText(share) }}</span
          >
          <UiButton
            type="button"
            variant="outline"
            size="sm"
            :data-testid="`files-shares-overview-edit-${share.name}`"
            @click="edit(share)"
            >{{ t('files.shares.overview.edit') }}</UiButton
          >
        </div>
        <span
          class="pl-7 text-xs @2xl:hidden"
          :class="
            share.state === 'active' ? 'text-muted-foreground' : 'text-warning'
          "
          >{{ stateText(share) }}</span
        >
        <p
          v-if="share.grants.length === 0"
          class="pl-7 text-xs text-muted-foreground"
        >
          {{ t('files.shares.overview.noContacts') }}
        </p>
        <ul v-else class="flex flex-col gap-1 pl-7">
          <li
            v-for="grant in share.grants"
            :key="grant.vaultPubkey"
            class="flex items-center gap-2 text-sm"
          >
            <span class="min-w-0 flex-1 truncate">{{
              contactText(grant)
            }}</span>
            <span class="text-xs text-muted-foreground">{{
              t(`files.shares.level.${grant.level}`)
            }}</span>
            <UiButtonClose
              :label="t('files.shares.remove')"
              size="icon-sm"
              :disabled="busy"
              :data-testid="`files-shares-overview-revoke-${contactText(grant)}`"
              @click="revokeAsync(share, grant)"
            />
          </li>
        </ul>
      </li>
    </ul>
    <FilesShareDialog
      v-model:open="editOpen"
      :entry="null"
      :share="editing"
      :contacts="contacts"
    />
  </div>
</template>
