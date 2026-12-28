import { computed, reactive, type Ref } from 'vue'
import type { AgentActivityEvent } from '~/composables/useChat'

/**
 * Live sub-agent activity for the Claude Code delegate (spec 011-composer-toolbar-parity Story 2),
 * keyed by turn so parked turns do not overwrite the activity shown for the open conversation.
 */
export function useAgentActivity(streamingMessageId: Ref<string | null>) {
  const agentActivity = reactive(
    new Map<string, { activeCount: number; batchSize: number | null }>(),
  )
  const activeAgentCount = computed(
    () => agentActivity.get(streamingMessageId.value ?? '')?.activeCount ?? 0,
  )
  const lastAgentBatchSize = computed(
    () => agentActivity.get(streamingMessageId.value ?? '')?.batchSize ?? null,
  )

  function handleAgentActivity(e: AgentActivityEvent) {
    const previous = agentActivity.get(e.messageId)
    agentActivity.set(e.messageId, {
      activeCount: e.activeCount,
      batchSize: e.batchSize ?? previous?.batchSize ?? null,
    })
  }

  function resetAgentActivity(messageId: string | null) {
    if (messageId) agentActivity.delete(messageId)
  }

  return {
    activeAgentCount,
    lastAgentBatchSize,
    handleAgentActivity,
    resetAgentActivity,
  }
}
