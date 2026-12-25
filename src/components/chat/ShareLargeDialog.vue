<script setup lang="ts">
/**
 * The question before files above the chat limit, or any file without a Blossom-Server, go to a
 * contact as file shares (spec 125 FR-001 to FR-004): it names the files, the contact, the level "Lesen", and that the transfer is direct, so
 * both vaults must be online. On Android a picked document has no path to share; the file is picked
 * again here (research R4). A failure is a toast; the dialog stays, so a retry sends nothing twice.
 */
import { toast } from 'vue-sonner'
import type { Sources } from '@bindings/Sources'
import type { PeerFile } from '~/components/chat/PeerFileChips.vue'
import type { PeerConversationEntry } from '~/composables/useConversations'
import type { PickedFolder } from '~/components/files/FolderPicker.vue'
import { shareStep } from '~/lib/chat/shareLarge'
import { formatFileSize } from '~/lib/passwords/format'

const props = defineProps<{
  conversation: PeerConversationEntry
  /** Without a Blossom-Server the reason is not the size. */
  hasServer: boolean
}>()
/** The files to share; empty closes the dialog. */
const files = defineModel<PeerFile[]>('files', { required: true })

const { t } = useI18n()
const { errString } = useErrorString()
const { tabId } = useWmTab()
const shareFiles = useActionOrThrow('chat.peer.shareFiles', tabId)
const { sourcesAsync, statAsync } = useFiles()

const { granted, requestAsync } = useFilesAllAccess(() => void loadAsync())
const step = computed(() =>
  shareStep(
    files.value,
    props.conversation.peerContactId !== null,
    granted.value,
  ),
)

/** Only this device: a share serves files of the device it is made on. */
const sources = ref<Sources | null>(null)
async function loadAsync() {
  try {
    sources.value = { ...(await sourcesAsync()), devices: [], storages: [] }
  } catch (error) {
    toast.error(errString(error))
  }
}
watch(
  () => step.value.kind === 'pick' && !step.value.needsAccess,
  (picking) => {
    if (picking && !sources.value) void loadAsync()
  },
  { immediate: true },
)

const picked = ref<PickedFolder | null>(null)
watch(picked, async (place) => {
  const current = step.value
  if (place?.kind !== 'file' || current.kind !== 'pick') return
  const replaced = files.value[current.index]
  /** Another file was picked, or the one to replace removed, while this one was read. */
  const outdated = () => picked.value !== place
  try {
    // The commands for the system's dialog refuse a path outside the app's folders and "Download".
    const { name, size } = await statAsync({ kind: 'device' }, place.path)
    if (outdated()) return
    files.value = files.value.map((file) =>
      file === replaced ? { path: place.path, name, size: size ?? 0 } : file,
    )
  } catch (error) {
    if (!outdated()) toast.error(errString(error))
  } finally {
    if (!outdated()) picked.value = null
  }
})

const sending = ref(false)
/** One key per choice of files: a retry after a lost answer sends the message once. */
let idempotencyKey = crypto.randomUUID()

/** Takes a file off the list; without any the dialog closes. */
function remove(file: PeerFile) {
  if (step.value.kind === 'pick' && files.value[step.value.index] === file)
    picked.value = null
  files.value = files.value.filter((other) => other !== file)
  idempotencyKey = crypto.randomUUID()
}

async function send() {
  if (sending.value || step.value.kind !== 'confirm') return
  sending.value = true
  try {
    await shareFiles({
      threadId: props.conversation.id,
      paths: files.value.map((file) => file.path),
      idempotencyKey,
    })
    files.value = []
  } catch (error) {
    toast.error(errString(error))
  } finally {
    sending.value = false
  }
}

function close() {
  if (!sending.value) files.value = []
}
</script>

<template>
  <UiDrawerModal
    :open="files.length > 0"
    :title="t('chat.share.dialogTitle')"
    @update:open="(open: boolean) => open || close()"
  >
    <template #content>
      <div
        class="flex flex-col gap-3 px-6 py-2 text-sm"
        data-testid="chat-share-large"
      >
        <ul class="flex flex-col gap-1">
          <li
            v-for="file in files"
            :key="file.path"
            class="flex items-center gap-2"
            data-testid="chat-share-large-file"
          >
            <Icon
              name="lucide:file"
              class="size-4 shrink-0 text-muted-foreground"
            />
            <span class="min-w-0 flex-1 truncate font-medium">{{
              file.name
            }}</span>
            <span class="shrink-0 text-muted-foreground">{{
              file.atLeast
                ? t('chat.share.moreThan', { size: formatFileSize(file.size) })
                : formatFileSize(file.size)
            }}</span>
            <UiButtonClose
              :label="t('chat.peer.removeFile', { name: file.name })"
              size="icon-sm"
              :disabled="sending"
              data-testid="chat-share-large-remove"
              @click="remove(file)"
            />
          </li>
        </ul>
        <p
          v-if="step.kind === 'noContact'"
          data-testid="chat-share-large-no-contact"
        >
          {{ t('chat.share.noCard') }}
        </p>
        <p
          v-else-if="step.kind === 'tooMany'"
          class="text-destructive"
          data-testid="chat-share-large-too-many"
        >
          {{ t('chat.share.tooMany') }}
        </p>
        <template v-else>
          <p>
            {{
              t(
                hasServer
                  ? 'chat.share.dialogTooLarge'
                  : 'chat.share.dialogNoServer',
              )
            }}
            {{ t('chat.share.dialogText', { name: conversation.displayName }) }}
          </p>
          <p
            class="flex items-start gap-2 rounded-md bg-muted px-3 py-2"
            data-testid="chat-share-large-online"
          >
            <Icon name="lucide:info" class="mt-0.5 size-4 shrink-0" />
            {{ t('chat.share.dialogOnline') }}
          </p>
        </template>
        <template v-if="step.kind === 'pick'">
          <p data-testid="chat-share-large-pick">
            {{ t('chat.share.pickAgain', { file: files[step.index]?.name }) }}
          </p>
          <FilesAllFilesAccess
            v-if="step.needsAccess && granted === false"
            @request="requestAsync"
          />
          <FilesFolderPicker
            v-else-if="!step.needsAccess"
            v-model="picked"
            :sources="sources"
            name="share"
            allow-files
          />
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2">
        <UiButton
          type="button"
          variant="outline"
          :disabled="sending"
          data-testid="chat-share-large-cancel"
          @click="close"
        >
          {{ t('chat.cancel') }}
        </UiButton>
        <UiButton
          v-if="step.kind !== 'noContact'"
          type="button"
          :disabled="sending || step.kind !== 'confirm'"
          data-testid="chat-share-large-send"
          @click="send"
        >
          {{ t('chat.share.dialogSend') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
