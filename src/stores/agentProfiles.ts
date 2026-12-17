import { ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { defineStore } from 'pinia'
import { onVaultTablesChanged } from '~/composables/useVaultData'
import { useMcpAgentsStore } from '~/stores/mcpAgents'
import { useWindowManagerStore } from '~/stores/windowManager'
import type { AgentProfileView } from '~/types/bindings/AgentProfileView'
import type { AgentSubjectView } from '~/types/bindings/AgentSubjectView'

/**
 * The agent profiles of the vault and the agents in them (spec 083, contracts/commands-and-actions.md):
 * the profiles with their member counts and every subject with the profile that applies to it and its
 * memberships, agents of every device. Reloads when Rust emits `mcp-agents-changed` (a write on this device) and when the
 * three tables or the agents change by sync, so the pages and the registration dialog show what
 * the vault holds. Putting a subject into a profile goes through a guardrail action; no agent can
 * call it. It also holds the one-time notice of the update to one profile each (FR-036).
 */
export const useAgentProfilesStore = defineStore('agentProfiles', () => {
  const profiles = ref<AgentProfileView[]>([])
  const subjects = ref<AgentSubjectView[]>([])
  const loaded = ref(false)
  /** How many agents and models have other rights since the update, until it is dismissed. */
  const notice = ref<number | null>(null)
  let noticeDismissalGeneration = 0
  const mcp = useMcpAgentsStore()
  const wm = useWindowManagerStore()

  /** Loads both lists; throws what the commands throw, for the page to show as a toast. */
  async function reloadAsync(): Promise<void> {
    const dismissalAtStart = noticeDismissalGeneration
    const [nextProfiles, nextSubjects, nextNotice] = await Promise.all([
      invoke<AgentProfileView[]>('agent_profiles_list'),
      invoke<AgentSubjectView[]>('agent_subjects_list'),
      invoke<number | null>('agent_profile_notice_get'),
    ])
    profiles.value = nextProfiles
    subjects.value = nextSubjects
    if (dismissalAtStart === noticeDismissalGeneration) {
      notice.value = nextNotice
    }
    loaded.value = true
  }

  /** The reload a change starts by itself: nobody to show an error to, so it is logged. */
  async function reloadQuietlyAsync(): Promise<void> {
    try {
      await reloadAsync()
    } catch (error) {
      console.error('[agent-profiles] reloading after a change failed', error)
    }
  }

  async function runUserAction(
    id: string,
    input: Record<string, unknown>,
  ): Promise<void> {
    const outcome = await wm.runAction(id, input, { kind: 'user' })
    if (outcome.ok) return
    throw outcome.error !== undefined
      ? outcome.error
      : new Error(outcome.message)
  }

  /**
   * Puts `subject` (`agent:<id>` or `provider:<id>`) into `profileId` (`member` true) or sends it
   * back to "Standard" (false, when it is in `profileId`). A subject is in one profile: putting it
   * into another takes it out of its former one. Throws what the action throws.
   */
  function setMemberAsync(
    subject: string,
    profileId: string,
    member: boolean,
  ): Promise<void> {
    return runUserAction('settings.agents.profiles.assign', {
      subject,
      profileId,
      member,
    })
  }

  /** Dismisses the notice of the update on this device. */
  async function dismissNoticeAsync(): Promise<void> {
    await invoke('agent_profile_notice_dismiss')
    noticeDismissalGeneration += 1
    notice.value = null
  }

  watch(() => mcp.changes, reloadQuietlyAsync)
  onVaultTablesChanged(
    ['haex_agent_profile*', 'haex_mcp_agents'],
    reloadQuietlyAsync,
  )

  return {
    profiles,
    subjects,
    loaded,
    notice,
    reloadAsync,
    reloadQuietlyAsync,
    setMemberAsync,
    dismissNoticeAsync,
  }
})
