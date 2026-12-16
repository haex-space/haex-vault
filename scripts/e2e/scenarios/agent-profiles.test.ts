import assert from 'node:assert/strict'
import { join } from 'node:path'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import {
  STANDARD_PROFILE_ID,
  assignProvider,
  createProfile,
  setMember,
} from '../lib/agent-profiles.ts'
import { startMcpAgent, type McpAgent } from '../lib/mcp-agent.ts'
import {
  choose,
  openSettings,
  runAction,
  waitForLocation,
} from '../lib/settings.ts'

type Subject = {
  subject: string
  kind?: string
  missing?: boolean
  name: string
  /** The profile that applies now. */
  profileId: string
  profileName: string
  /** The profiles it is a member of ("Standard", which every subject is in, is not listed). */
  profiles: Array<{ id: string; name: string }>
}
type Detail = {
  rights: { browser?: { all?: string | null } }
  members: Subject[]
}

// Spec 083, quickstart M1 to M5: agent profiles. Two stand-in agents (spec 021) register and have
// the rights of "Standard", they see reading; putting one into the profile "Vorsichtig" on its page
// takes its tools away and refuses its calls, while the other, which is in "Standard", is unchanged
// (M1). Setting the browser of "Standard" applies at once with no question and gives every agent in
// it the browser tools, one that registers later too (M2). Putting an agent into another profile
// from that profile's page takes it out of the first (one profile per external agent), and deleting
// a profile sends its members to "Standard" (M3). A new agent is asked with the rights of "Standard"
// read only and a field to join a profile (M4). A provider is in a profile like an agent, and its
// models follow it (M5). M9 (an expired agent is asked with its profile preselected) has no
// scenario: the rig has no way to age a registration, `agent_profiles` and `mcp_server` unit tests
// cover it.
scenario('agent-profiles', { timeoutMs: 360_000 }, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-agent-profiles' })

  await openSettings(instance)
  await instance.click('settings-category-ai')
  await waitForLocation(instance, 'ai')
  await instance.click('settings-row-ai.access')
  await waitForLocation(instance, 'ai.access')
  await instance.click('mcp-switch')
  await instance.waitForDisplayed(
    '[data-testid="mcp-state"][data-state="running"]',
    30_000,
  )

  const agents: McpAgent[] = []
  /** Connects a stand-in agent and registers it in Auto, in `profileId` when the dialog is to choose. */
  async function connect(slug: string, profileId?: string): Promise<McpAgent> {
    const agent = startMcpAgent({
      app: ctx.app.path,
      slug,
      root: instance.root,
      marker: instance.marker,
      logFile: join(
        process.env.E2E_RUN_DIR ?? '.',
        'agent-profiles',
        `${slug}.log`,
      ),
    })
    agents.push(agent)
    ctx.onTeardown(() => agent.stop())
    await agent.initialize()
    await instance.waitForDisplayed('mcp-registration')
    await instance.waitForDisplayed('agent-profile-select')
    if (profileId) {
      await choose(instance, '[data-testid="agent-profile-select"]', profileId)
    }
    await instance.click('mcp-registration-register')
    await agent.notified('notifications/tools/list_changed')
    return agent
  }
  const toolsOf = async (agent: McpAgent) =>
    (
      await agent.request<{ tools: Array<{ name: string }> }>('tools/list')
    ).tools.map((tool) => tool.name)
  const open = async (at: string, location: string) => {
    const opened = await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at,
    })
    assert.ok(opened.ok, JSON.stringify(opened))
    await waitForLocation(instance, location)
  }
  const subjects = async () =>
    unwrap<Subject[]>(
      'agent_subjects_list',
      await instance.invoke('agent_subjects_list'),
    )
  // The stand-in agents all call themselves "e2e-agent"; what tells them apart is the slug they
  // were started with, which the agent list carries.
  const subjectOf = async (slug: string) => {
    const agent = unwrap<Array<{ id: string; slug: string }>>(
      'mcp_agents_list',
      await instance.invoke('mcp_agents_list'),
    ).find((candidate) => candidate.slug === slug)
    assert.ok(agent, `no agent with the slug ${slug}`)
    const found = (await subjects()).find(
      (subject) => subject.subject === `agent:${agent.id}`,
    )
    assert.ok(found, `no subject for the agent ${slug}`)
    return found
  }
  const detailOf = async (id: string) =>
    unwrap<Detail>(
      'agent_profile_get',
      await instance.invoke('agent_profile_get', { args: { id } }),
    )

  // M4: a new agent is asked with the rights of "Standard", read only, and a field for the profile.
  const first = await connect('e2e-profile-a')
  const second = await connect('e2e-profile-b')
  ctx.step('two agents registered in Standard')
  assert.ok((await toolsOf(first)).includes('wm_state_get'), 'Standard reads')
  assert.ok((await toolsOf(second)).includes('wm_state_get'))
  const standardOf = async (slug: string) =>
    (await subjectOf(slug)).profileId === STANDARD_PROFILE_ID
  assert.ok(await standardOf('e2e-profile-a'))
  assert.ok(await standardOf('e2e-profile-b'))

  // M1: the action the profile page runs puts it into "Vorsichtig"; its tools go at once (an external
  // agent has the rights of its one profile, spec 083 FR-006), the other agent, which is in Standard,
  // keeps them.
  const careful = await createProfile(instance, 'Vorsichtig', { operate: {} })
  await setMember(instance, (await subjectOf('e2e-profile-a')).subject, careful)
  await ctx.waitFor('the agent to be a member', async () =>
    (await subjectOf('e2e-profile-a')).profiles.some(
      (profile) => profile.id === careful,
    ),
  )
  await ctx.waitFor(
    'the agent to lose its tools',
    async () => (await toolsOf(first)).length === 0,
  )
  const refused = await first.callTool('wm_state_get')
  assert.equal(refused.isError, true)
  assert.equal(refused.structuredContent?.code, 'not_allowed')
  assert.ok(
    (await toolsOf(second)).includes('wm_state_get'),
    'the other is unchanged',
  )
  ctx.step('M1 an external agent has the rights of its profile')

  // M2: a change of "Standard" applies at once, with no question.
  await open('/ai/profiles', 'ai.profiles')
  await instance.click('[data-testid="agent-profile-row"][data-standard]')
  await waitForLocation(instance, 'ai.profiles.profile')
  await choose(instance, '[data-testid="mcp-browser-level"]', 'read')
  await ctx.waitFor('the agent in Standard to get the browser', async () =>
    (await toolsOf(second)).includes('browser_open'),
  )
  assert.equal(
    (await detailOf(STANDARD_PROFILE_ID)).rights.browser?.all,
    'read',
    'the change applied without a question',
  )
  const third = await connect('e2e-profile-c')
  assert.ok(
    (await toolsOf(third)).includes('browser_open'),
    'a new agent has it too',
  )
  ctx.step('M2 a change applies at once, a later agent has the rights')

  // M4: registering with a profile puts the agent into it.
  const fourth = await connect('e2e-profile-d', careful)
  assert.equal((await toolsOf(fourth)).length, 0)
  const fourthSubject = await subjectOf('e2e-profile-d')
  assert.equal(fourthSubject.profileId, careful)
  assert.ok(fourthSubject.profiles.some((profile) => profile.id === careful))
  ctx.step('M4 registered as a member of a chosen profile')

  // M3: adding an agent from the page of another profile takes it out of the first (one profile per
  // external agent).
  const other = await createProfile(instance, 'Dritte')
  const moving = await subjectOf('e2e-profile-a')
  assert.equal(moving.profileId, careful)
  await open(`/ai/profiles/${other}`, 'ai.profiles.profile')
  await choose(instance, '[data-testid="agent-profile-add"]', moving.subject)
  await ctx.waitFor('the agent to be added', async () =>
    (await detailOf(other)).members.some((m) => m.subject === moving.subject),
  )
  assert.ok(
    !(await detailOf(careful)).members.some(
      (m) => m.subject === moving.subject,
    ),
    'the profile it was in no longer lists it',
  )
  assert.equal((await subjectOf('e2e-profile-a')).profileId, other)
  assert.equal((await subjectOf('e2e-profile-a')).profiles.length, 1)

  const two = await createProfile(instance, 'Zwei')
  await setMember(instance, (await subjectOf('e2e-profile-b')).subject, two)
  await setMember(instance, (await subjectOf('e2e-profile-c')).subject, two)
  await open(`/ai/profiles/${two}`, 'ai.profiles.profile')
  await instance.click('agent-profile-delete')
  const text = await instance.exec<string>(
    `return document.querySelector('[data-testid="agent-profile-delete-text"]')?.textContent ?? ''`,
  )
  assert.match(
    text,
    /2/,
    'the page names the number of agents that are members',
  )
  await instance.click('agent-profile-delete-confirm')
  await waitForLocation(instance, 'ai.profiles')
  assert.equal((await subjectOf('e2e-profile-b')).profiles.length, 0)
  assert.equal((await subjectOf('e2e-profile-c')).profiles.length, 0)

  // The profile of an agent that was not touched stays: deleting other profiles does not move it.
  assert.equal((await subjectOf('e2e-profile-d')).profileId, careful)
  assert.equal(
    (await subjectOf('e2e-profile-b')).profileId,
    STANDARD_PROFILE_ID,
  )
  ctx.step(
    'M3 one profile per external agent, delete sends members to Standard',
  )

  // M5: a provider is in a profile like an agent, and its models have that profile; a model has no
  // membership of its own (spec 083 FR-034). The vault of the rig has no provider, so one that is a
  // member and has no record stands in: it is listed with its profile and marked as gone, the
  // profile's page lists it, and it goes back to "Standard". Putting a model in is refused.
  const providerProfile = await createProfile(instance, 'Anbieter')
  const providerId = '00000000-0000-4000-8000-0000000e2e01'
  await assignProvider(instance, providerId, providerProfile)
  const provider = (await subjects()).find(
    (subject) => subject.subject === `provider:${providerId}`,
  )
  assert.ok(provider, 'the assigned provider is listed')
  assert.equal(provider.profileId, providerProfile)
  assert.equal(provider.missing, true, 'a provider the vault lacks is marked')
  assert.ok(
    (await detailOf(providerProfile)).members.some(
      (member) => member.subject === provider.subject,
    ),
    'the page of the profile lists it',
  )
  await assert.rejects(
    setMember(instance, 'model:e2e-model', providerProfile),
    'a model has no membership of its own',
  )
  await setMember(instance, provider.subject, providerProfile, false)
  await ctx.waitFor('the provider to leave the profile', async () => {
    const left = (await subjects()).find(
      (subject) => subject.subject === provider.subject,
    )
    return left?.profileId === STANDARD_PROFILE_ID
  })
  ctx.step('M5 a provider in a profile, its models follow it')

  for (const agent of agents) await agent.stop()
})
