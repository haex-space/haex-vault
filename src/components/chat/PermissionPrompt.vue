<script setup lang="ts">
import type { PendingPrompt } from '~/lib/chat/prompts'
import { describeToolCall, type ResolveTarget } from '~/lib/actions/agentTools'
import { ALL_ACTIONS } from '~/lib/actions/catalog'
import { inputRows, originLabel } from '~/lib/chat/toolOrigin'
import { isMemoryWrite } from '~/lib/agentMemory/pages'
import { isBrainDecision } from '~/lib/brain/decisionPreview'
import { useWindowManagerStore } from '~/stores/windowManager'

const { t, locale } = useI18n()

const props = defineProps<{
  /** Oldest-first queue — only the first is shown; more than one can be
   * pending at once (spec.md Edge Case: independent tool calls each get
   * their own request). */
  pendingPrompts: PendingPrompt[]
  /** The open thread: its delegate's calls to haex-vault are asked here too (spec 021 US6). */
  threadId?: string | null
}>()

/** The approval shown now: the oldest prompt, when it asks for one. */
const approval = computed(() => {
  const first = props.pendingPrompts[0]
  return first?.kind === 'approval' ? first : undefined
})
const memoryWrite = computed(
  () =>
    approval.value?.toolSource === 'action' &&
    isMemoryWrite(approval.value.toolName),
)

/** A decision about the knowledge base: its preview reads what the ids of the call name. */
const brainDecision = computed(() => {
  const shown = approval.value
  return shown?.toolSource === 'action' && isBrainDecision(shown.toolName)
    ? shown.toolName
    : undefined
})
/** Whether that preview shows all of it. */
const previewReady = ref(false)
const preview = useTemplateRef('preview')

const wm = useWindowManagerStore()

type TabInfo = ReturnType<typeof wm.tabDisplayInfo>

function titleFrom(
  info: Pick<TabInfo, 'titleOverride' | 'titleKey' | 'titleParams'>,
): string {
  return (
    info.titleOverride ??
    (info.titleKey ? t(info.titleKey, info.titleParams) : '')
  )
}

/** Names what an action acts on as the tab bar and the overviews name it. */
const resolveTarget: ResolveTarget = (kind, id) => {
  if (kind === 'workspace') {
    const position = wm.workspaces.findIndex((w) => w.id === id)
    return position < 0
      ? undefined
      : t('wm.workspaces.numbered', { number: position + 1 })
  }
  if (kind === 'window') {
    const window = wm.windows.find((w) => w.id === id)
    const info = window ? wm.windowDisplayInfo(window) : null
    return info ? titleFrom(info) : undefined
  }
  const tab = wm.windows.flatMap((w) => w.tabs).find((item) => item.id === id)
  return tab ? titleFrom(wm.tabDisplayInfo(tab)) : undefined
}

const description = computed(() => {
  const shown = approval.value
  if (!shown || shown.toolSource !== 'action') return undefined
  return describeToolCall(
    shown.toolName,
    shown.toolInput,
    ALL_ACTIONS,
    resolveTarget,
  )
})

/** An extension's tool (spec 018): "<extension>: <tool title>" and its input as fields. */
const extensionTool = computed(() => {
  const shown = approval.value
  if (!shown?.toolOrigin) return undefined
  return {
    title: originLabel(shown.toolOrigin, locale.value),
    inputs: inputRows(shown.toolInput),
  }
})

const emit = defineEmits<{
  allow: [requestId: string]
  deny: [requestId: string]
  cancel: []
}>()

/** A decision is only allowed while what the question shows of it still holds. */
async function allow(requestId: string) {
  if (brainDecision.value && !(await preview.value?.stillShown())) return
  emit('allow', requestId)
}
</script>

<template>
  <ChatDelegateCallPrompt :thread-id="threadId ?? null" :held="!!approval" />

  <UiDrawerModal
    v-if="approval"
    :open="true"
    :title="
      t('chat.permission.requestTitle', {
        name: description
          ? t(description.titleKey)
          : (extensionTool?.title ?? approval.toolName),
      })
    "
    :dismissible="false"
  >
    <template #content>
      <div class="space-y-3">
        <div
          class="text-xs"
          :class="
            approval.riskClass === 'risky'
              ? 'text-destructive'
              : 'text-muted-foreground'
          "
        >
          {{ t(`chat.permission.${approval.riskClass}`) }}
        </div>
        <AgentsMemoryWritePreview
          v-if="memoryWrite"
          :tool-name="approval.toolName"
          :tool-input="approval.toolInput as Record<string, unknown>"
          :stored="approval.memoryPage ?? null"
          :model-name="approval.modelName ?? ''"
        />
        <ChatKnowledgeDecisionPreview
          v-else-if="brainDecision"
          :key="approval.requestId"
          ref="preview"
          :tool-name="brainDecision"
          :tool-input="approval.toolInput as Record<string, unknown>"
          @ready="previewReady = $event"
        />
        <dl v-else-if="description" class="space-y-1 text-sm">
          <div v-if="description.target" class="flex gap-2">
            <dt class="text-muted-foreground">
              {{ t(`chat.permission.target.${description.target.kind}`) }}:
            </dt>
            <dd>{{ description.target.label }}</dd>
          </div>
          <div
            v-for="[field, value] in description.inputs"
            :key="field"
            class="flex gap-2"
          >
            <dt class="text-muted-foreground">{{ field }}:</dt>
            <dd class="break-words">{{ value }}</dd>
          </div>
        </dl>
        <dl v-else-if="extensionTool" class="space-y-1 text-sm">
          <div
            v-for="[field, value] in extensionTool.inputs"
            :key="field"
            class="flex gap-2"
          >
            <dt class="text-muted-foreground">{{ field }}:</dt>
            <dd class="break-words">{{ value }}</dd>
          </div>
        </dl>
        <pre
          v-else
          class="text-xs bg-muted/30 rounded p-2 overflow-x-auto whitespace-pre-wrap"
          >{{ JSON.stringify(approval.toolInput, null, 2) }}</pre>
      </div>
    </template>
    <template #footer>
      <div class="flex justify-end gap-2">
        <UiButton size="sm" variant="outline" @click="emit('cancel')">
          {{ t('chat.permission.stopGenerating') }}
        </UiButton>
        <UiButton
          size="sm"
          variant="outline"
          @click="emit('deny', approval.requestId)"
        >
          {{ t('chat.permission.deny') }}
        </UiButton>
        <UiButton
          size="sm"
          :disabled="
            (memoryWrite && approval.memoryPage === undefined) ||
            (!!brainDecision && !previewReady)
          "
          @click="allow(approval.requestId)"
        >
          {{ t('chat.permission.allow') }}
        </UiButton>
      </div>
    </template>
  </UiDrawerModal>
</template>
