// Helpers for the scenarios of agent profiles (spec 083): the profiles are made and given to agents
// through the same catalog actions the pages run, so a scenario sets up what it needs without
// walking the pages each time. The pages themselves are walked in `agent-profiles.test.ts`.
import { runAction, waitForLocation, type ActionOutcome } from './settings.ts'
import { unwrap, type FlowInstance } from './flows.ts'

/** The id of "Standard" (Rust `STANDARD_PROFILE_ID`). */
export const STANDARD_PROFILE_ID = '61705f70-726f-6669-6c65-5f7374640083'

function ok(outcome: ActionOutcome, what: string): ActionOutcome {
  if (!outcome.ok) throw new Error(`${what} failed: ${JSON.stringify(outcome)}`)
  return outcome
}

/** Creates an agent profile and, when `rights` is given, sets them; returns its id. */
export async function createProfile(
  instance: FlowInstance,
  name: string,
  rights?: Record<string, unknown>,
): Promise<string> {
  const created = ok(
    await runAction(instance, 'settings.agents.profiles.create', { name }),
    'settings.agents.profiles.create',
  )
  const id = (created.result as { id: string }).id
  if (rights) {
    const expectedRights = await profileRights(instance, id)
    ok(
      await runAction(instance, 'settings.agents.profiles.rights.set', {
        id,
        expectedRights,
        rights,
      }),
      'settings.agents.profiles.rights.set',
    )
  }
  return id
}

/** Puts the subject (`agent:<id>` or `provider:<id>`) into the profile, or sends it back to "Standard" (`member` false). */
export async function setMember(
  instance: FlowInstance,
  subject: string,
  profileId: string,
  member = true,
): Promise<void> {
  ok(
    await runAction(instance, 'settings.agents.profiles.assign', {
      subject,
      profileId,
      member,
    }),
    'settings.agents.profiles.assign',
  )
}

/**
 * Gives the agent the rights of the profile: it becomes the one member of it, whichever profile it
 * was in (spec 083 FR-006, revised 2026-12-12). "Standard" is written to its row too.
 */
export async function assignAgent(
  instance: FlowInstance,
  agentId: string,
  profileId: string,
): Promise<void> {
  await setMember(instance, `agent:${agentId}`, profileId)
}

/**
 * [`assignAgent`] for a provider of models: its models have the profile of their provider, a model
 * has none of its own (spec 083 FR-034).
 */
export async function assignProvider(
  instance: FlowInstance,
  providerId: string,
  profileId: string,
): Promise<void> {
  await setMember(instance, `provider:${providerId}`, profileId)
}

/** The id of the agent in the list "KI → Externer Zugang", which this opens. */
export async function agentIdOf(
  instance: FlowInstance,
  slug: string,
): Promise<string> {
  ok(
    await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at: '/ai/access',
    }),
    'wm.app.open',
  )
  await waitForLocation(instance, 'ai.access')
  const row = `[data-testid="mcp-agent"][data-slug="${slug}"]`
  await instance.waitForDisplayed(row)
  const id = await instance.exec<string>(
    `return document.querySelector(arguments[0])?.getAttribute('data-agent-id') ?? ''`,
    [row],
  )
  if (!id) throw new Error(`no agent with the slug ${slug} in the list`)
  return id
}

/** A rights group the scenarios of files and contacts set (`Rights` of the bindings). */
export type StandardRights = Record<string, unknown> & {
  files?: {
    device?: boolean
    storages?: Record<string, string>
    folders?: Record<string, { level: string; cloud?: boolean }>
    fileShares?: boolean
    syncRules?: boolean
  }
  contacts?: { all?: string; groups?: Record<string, string> }
}

/** The rights of "Standard", where the chat's agent and every agent in no active profile is judged. */
export async function standardRights(
  instance: FlowInstance,
): Promise<StandardRights> {
  return profileRights(instance, STANDARD_PROFILE_ID)
}

/** Reads the current full snapshot used to protect a subsequent rights replacement. */
async function profileRights(
  instance: FlowInstance,
  id: string,
): Promise<StandardRights> {
  const detail = unwrap<{ rights: StandardRights }>(
    'agent_profile_get',
    await instance.invoke('agent_profile_get', {
      args: { id },
    }),
  )
  return detail.rights
}

/** Replaces groups of the rights of "Standard", as the user does in its profile; the others stay. */
export async function editStandardRights(
  instance: FlowInstance,
  patch: StandardRights,
): Promise<void> {
  const rights = await standardRights(instance)
  unwrap(
    'agent_profile_rights_set',
    await instance.invoke('agent_profile_rights_set', {
      args: {
        id: STANDARD_PROFILE_ID,
        expectedRights: rights,
        rights: { ...rights, ...patch },
      },
    }),
  )
}

/** Opens the page of "Standard" in KI → Agentenprofile, where the groups of its rights are edited. */
export async function openStandardProfile(
  instance: FlowInstance,
): Promise<void> {
  ok(
    await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at: `/ai/profiles/${STANDARD_PROFILE_ID}`,
    }),
    'wm.app.open',
  )
  await waitForLocation(instance, 'ai.profiles.profile')
}
