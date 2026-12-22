<script setup lang="ts">
/**
 * The question when the agent of the chat reaches for a storage it holds no permission for (spec
 * 044 FR-031a, research R14), or for an encrypted folder in it (spec 048 FR-030a, FR-031): read,
 * read and write, or deny. A folder's question names the model and whether it runs on this device
 * or in the cloud; its answer is kept only with "Erlaubnis merken", and for cloud models only with
 * "auch für Cloud-Modelle" too. Rust stores the answer; without an answer in 60 s it refuses this
 * one call. Questions that arrive together wait in line. Only its buttons answer it; Escape does
 * nothing (spec 065 FR-042).
 *
 * The same question asks for the contacts (spec 051 FR-030, research R15): "Einmal erlauben" holds
 * for this access, "Immer erlauben" and "Ablehnen" are kept.
 *
 * An external agent (spec 021 US5) is named by what it reports, marked as its own claim; haex-vault does
 * not know its model, so a folder's question says that the contents go to the agent and its
 * provider.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { FilesAgentChoice } from '@bindings/FilesAgentChoice'
import type { FilesAgentPermissionRequest } from '@bindings/FilesAgentPermissionRequest'
import type { AgentView } from '@bindings/AgentView'

/** `agent_id` of the agent of the haex-vault chat (Rust `files::permissions::BUILTIN_AGENT`). */
const BUILTIN_AGENT = 'builtin'

const { t } = useI18n()
const { errString } = useErrorString()
const queue = ref<FilesAgentPermissionRequest[]>([])
const current = computed(() => queue.value[0])
const remember = ref(false)
const alsoCloud = ref(false)
watch(
  () => current.value?.requestId,
  () => {
    remember.value = false
    alsoCloud.value = false
  },
)
let unlisten: UnlistenFn | undefined
const requestTimeouts = new Map<string, ReturnType<typeof setTimeout>>()
const PERMISSION_REQUEST_TIMEOUT_MS = 60_000

const emit = defineEmits<{
  ready: []
}>()

function removeRequest(requestId: string): void {
  const timeout = requestTimeouts.get(requestId)
  if (timeout) clearTimeout(timeout)
  requestTimeouts.delete(requestId)
  queue.value = queue.value.filter((request) => request.requestId !== requestId)
}

onMounted(async () => {
  try {
    unlisten = await listen<FilesAgentPermissionRequest>(
      'files-agent-permission-request',
      (event) => {
        const request = event.payload
        queue.value.push(request)
        requestTimeouts.set(
          request.requestId,
          setTimeout(
            () => removeRequest(request.requestId),
            PERMISSION_REQUEST_TIMEOUT_MS,
          ),
        )
      },
    )
  } catch (error) {
    console.error(
      '[files] listening for agent permission requests failed',
      error,
    )
  } finally {
    emit('ready')
  }
})

onBeforeUnmount(() => {
  unlisten?.()
  for (const timeout of requestTimeouts.values()) clearTimeout(timeout)
  requestTimeouts.clear()
})

const contacts = computed(() => current.value?.kind === 'contacts')
const external = computed(
  () => current.value !== undefined && current.value.agentId !== BUILTIN_AGENT,
)

/** The names external agents report, by id; read once per agent. */
const externalNames = reactive<Record<string, string>>({})
watch(
  () => current.value?.agentId,
  async (agentId) => {
    if (!agentId || agentId === BUILTIN_AGENT || agentId in externalNames)
      return
    try {
      const agent = await invoke<AgentView>('mcp_agent_get', {
        args: { agentId },
      })
      externalNames[agentId] = agent.clientName
    } catch {
      // Unknown or revoked: the question names no agent.
    }
  },
  { immediate: true },
)

const agent = computed(() => {
  const agentId = current.value?.agentId
  if (!external.value || !agentId)
    return t('files.agentPermission.builtinAgent')
  const name = externalNames[agentId]
  return name
    ? t('files.agentPermission.externalAgent', { name })
    : t('files.agentPermission.unknownAgent')
})

/** `keep` answers a contacts question for good ("Immer erlauben"). */
async function answerAsync(
  choice: FilesAgentChoice,
  keep = false,
): Promise<void> {
  const request = queue.value.shift()
  if (!request) return
  const timeout = requestTimeouts.get(request.requestId)
  if (timeout) clearTimeout(timeout)
  requestTimeouts.delete(request.requestId)
  const folder = request.folder !== undefined
  await invoke('files_agent_permission_answer', {
    args: {
      requestId: request.requestId,
      choice,
      remember: request.kind === 'contacts' ? keep : folder && remember.value,
      alsoCloud: folder && remember.value && alsoCloud.value,
    },
  }).catch((error: unknown) => {
    toast.error(t('errors.answerFailed'), {
      id: 'files-agent-permission-answer',
      description: errString(error),
    })
  })
}
</script>

<template>
  <ShadcnAlertDialog
    :open="current !== undefined"
    @update:open="(open: boolean) => !open && answerAsync('deny')"
  >
    <ShadcnAlertDialogContent
      v-if="current"
      data-testid="files-agent-permission"
      @escape-key-down.prevent
    >
      <ShadcnAlertDialogHeader>
        <ShadcnAlertDialogTitle>
          {{
            contacts
              ? t('files.agentPermission.contacts.title')
              : current.folder
                ? t('files.agentPermission.folder.title')
                : t('files.agentPermission.title')
          }}
        </ShadcnAlertDialogTitle>
        <ShadcnAlertDialogDescription v-if="contacts">
          {{ t(`files.agentPermission.contacts.${current.wants}`, { agent }) }}
          {{ t('files.agentPermission.contacts.hint') }}
        </ShadcnAlertDialogDescription>
        <ShadcnAlertDialogDescription v-else-if="current.folder">
          {{
            t(
              `files.agentPermission.folder.${current.wants}${current.storageId.startsWith('device:') ? 'Device' : ''}`,
              {
                agent,
                name: current.folder.name,
                storage: current.storageName,
              },
            )
          }}
          {{
            external
              ? t('files.agentPermission.folder.external')
              : t(
                  current.folder.cloud
                    ? 'files.agentPermission.folder.cloud'
                    : 'files.agentPermission.folder.local',
                  { model: current.folder.model },
                )
          }}
        </ShadcnAlertDialogDescription>
        <ShadcnAlertDialogDescription v-else>
          {{
            t(`files.agentPermission.${current.wants}`, {
              agent,
              name: current.storageName,
            })
          }}
          {{ t('files.agentPermission.hint') }}
        </ShadcnAlertDialogDescription>
      </ShadcnAlertDialogHeader>
      <div v-if="current.folder" class="flex flex-col gap-2">
        <label class="flex items-center gap-2 text-sm">
          <ShadcnCheckbox
            v-model="remember"
            data-testid="files-agent-permission-remember"
          />
          {{ t('files.agentPermission.folder.remember') }}
        </label>
        <label
          v-if="remember && current.folder.cloud"
          class="flex items-center gap-2 text-sm"
        >
          <ShadcnCheckbox
            v-model="alsoCloud"
            data-testid="files-agent-permission-also-cloud"
          />
          {{ t('files.agentPermission.folder.alsoCloud') }}
        </label>
        <p class="text-xs text-muted-foreground">
          {{
            remember
              ? alsoCloud || !current.folder.cloud
                ? t('files.agentPermission.folder.kept')
                : t('files.agentPermission.folder.keptLocal')
              : t('files.agentPermission.folder.thisTask')
          }}
        </p>
      </div>
      <ShadcnAlertDialogFooter v-if="contacts" class="flex-wrap gap-2">
        <ShadcnAlertDialogCancel data-testid="files-agent-permission-deny">
          {{ t('files.agentPermission.deny') }}
        </ShadcnAlertDialogCancel>
        <UiButton
          variant="outline"
          data-testid="files-agent-permission-once"
          @click="answerAsync(current.wants)"
        >
          {{ t('files.agentPermission.contacts.once') }}
        </UiButton>
        <UiButton
          data-testid="files-agent-permission-always"
          @click="answerAsync(current.wants, true)"
        >
          {{ t('files.agentPermission.contacts.always') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
      <ShadcnAlertDialogFooter v-else class="flex-wrap gap-2">
        <ShadcnAlertDialogCancel data-testid="files-agent-permission-deny">
          {{ t('files.agentPermission.deny') }}
        </ShadcnAlertDialogCancel>
        <UiButton
          variant="outline"
          data-testid="files-agent-permission-read"
          @click="answerAsync('read')"
        >
          {{ t('files.agentPermission.allowRead') }}
        </UiButton>
        <UiButton
          data-testid="files-agent-permission-read-write"
          @click="answerAsync('readWrite')"
        >
          {{ t('files.agentPermission.allowReadWrite') }}
        </UiButton>
      </ShadcnAlertDialogFooter>
    </ShadcnAlertDialogContent>
  </ShadcnAlertDialog>
</template>
