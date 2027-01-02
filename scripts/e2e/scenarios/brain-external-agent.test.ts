import assert from 'node:assert/strict'
import { join } from 'node:path'

import { editStandardRights, standardRights } from '../lib/agent-profiles.ts'
import { deviceFiles } from '../lib/extension-files.ts'
import {
  connectProvider,
  createAndUnlock,
  openChat,
  unwrap,
} from '../lib/flows.ts'
import { startMcpAgent } from '../lib/mcp-agent.ts'
import { scenario } from '../lib/scenario.ts'
import { openSettings, waitForLocation } from '../lib/settings.ts'

// The knowledge base for an agent over the MCP server (haex-brain T132): its profile decides which
// of the read and propose tools it is offered, it reads and re-checks a claim, what it proposes is
// kept but does not become a claim, and the user's decisions and new pages stay out of its reach.
// The page and its first claim are made in the chat before, with a scripted model.

const QUOTE = 'Das Pendel hat die Masse 0,50 kg.'
const AGENT_QUOTE = 'Das Pendel hat die Länge 1,20 m.'
const READING = [
  'brain_ask',
  'brain_disagreements',
  'brain_search',
  'brain_viewpoints',
  'brain_where_from',
]
const PROPOSING = ['brain_proposals', 'brain_propose', 'brain_verify']

scenario('brain-external-agent', { timeoutMs: 360_000 }, async (ctx) => {
  const files = deviceFiles('haex-brain-external-')
  try {
    const instance = await ctx.startInstance()
    const name = 'e2e-brain-external'
    await createAndUnlock(instance, { name })
    files.write('messung.txt', `${QUOTE}\n${AGENT_QUOTE}\n`)
    const source = join(files.folder, 'messung.txt')

    // The page hands the actions to Rust before it takes a deep link.
    await instance.navigate(
      `tauri://localhost/workspace/${encodeURIComponent(name)}?open=system.files`,
    )
    await instance.waitForDisplayed('files-sidebar')

    const rights = await standardRights(instance)
    const operate = rights.operate as Record<string, string> | undefined
    const knowledge = (levels: Record<string, string>) =>
      editStandardRights(instance, {
        operate: {
          ...Object.fromEntries(
            Object.entries(operate ?? {}).filter(
              ([scope]) => !scope.startsWith('knowledge.'),
            ),
          ),
          // The user's assistant needs it to make the page; it never reaches the agent.
          'knowledge.user': 'write',
          ...levels,
        },
      })
    await knowledge({ 'knowledge.read': 'write', 'knowledge.propose': 'write' })
    unwrap(
      'set_pref',
      await instance.invoke('set_pref', {
        args: {
          scope: { kind: 'vault' },
          key: 'chat.permission_mode',
          value: 'auto',
        },
      }),
    )
    const view = unwrap<{ settings: Record<string, unknown> }>(
      'brain_settings',
      await instance.invoke('brain_settings'),
    )
    unwrap(
      'brain_settings_set',
      await instance.invoke('brain_settings_set', {
        args: {
          base: view.settings,
          settings: { ...view.settings, permittedSources: [source] },
        },
      }),
    )

    const claim = (
      property: string,
      value: number,
      unit: string,
      text: string,
    ) => ({
      expert: 'Physik',
      page: 'Pendel',
      type: 'measured_value',
      frame_independent: true,
      structured: {
        subject: { kind: 'surface', value: 'Pendel' },
        property: { kind: 'surface', value: property },
        value: { kind: 'measure', value: { value, unit } },
      },
      quotes: [{ source, text, language: 'de' }],
    })

    // An agent cannot make a page or a claim, so the user's assistant does.
    const provider = await ctx.provider()
    await connectProvider(instance, provider)
    await openChat(instance)
    await instance.click('chat-new')
    const steps = [
      { tool: 'find_actions', input: { query: 'Wissensbasis' } },
      { tool: 'brain_add_page', input: { expert: 'Physik', title: 'Pendel' } },
      { tool: 'brain_propose', input: claim('Masse', 0.5, 'kg', QUOTE) },
    ]
    type Request = { tools?: unknown[]; messages?: { content: unknown }[] }
    const turns = () =>
      provider
        .requests()
        .map((request) => request.body as Request | undefined)
        .filter((body) => (body?.tools?.length ?? 0) > 0)
    provider.behave({ kind: 'script', steps: [...steps, { text: 'fertig' }] })
    await instance.type('chat-input', 'Lege die Seite an')
    await instance.click('chat-send')
    await ctx.waitFor(
      'the turn of the chat to end',
      async () => {
        await instance.exec(
          `[...document.querySelectorAll('button')]
             .find((b) => b.textContent.trim() === 'Erlauben' && !b.disabled)
             ?.click()`,
        )
        return turns().length > steps.length
      },
      { timeoutMs: 90_000 },
    )
    const results = (turns().at(-1)?.messages ?? [])
      .flatMap((message) =>
        Array.isArray(message.content) ? message.content : [],
      )
      .filter((block) => block.type === 'tool_result')
    assert.ok(
      JSON.stringify(results.at(-1)).includes('integrated'),
      JSON.stringify(results),
    )
    ctx.step('the chat made the page and its claim')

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
    const agent = startMcpAgent({
      app: ctx.app.path,
      slug: 'e2e-brain',
      root: instance.root,
      marker: instance.marker,
      logFile: join(process.env.E2E_RUN_DIR ?? '.', 'brain-external-agent.log'),
    })
    ctx.onTeardown(() => agent.stop())
    await agent.initialize()
    await instance.waitForDisplayed('mcp-registration')
    await instance.click('mcp-registration-register')
    await agent.notified('notifications/tools/list_changed')

    const offered = async () =>
      (
        await agent.request<{ tools: Array<{ name: string }> }>('tools/list')
      ).tools
        .map((tool) => tool.name)
        .filter((tool) => tool.startsWith('brain_'))
        .sort()
    const expectOffer = async (what: string, expected: string[]) => {
      await ctx.waitFor(
        what,
        async () => (await offered()).join() === [...expected].sort().join(),
      )
      ctx.step(what, expected.join(', '))
    }
    await expectOffer('reading and proposing are offered', [
      ...READING,
      ...PROPOSING,
    ])

    const answer = async <T>(tool: string, args: Record<string, unknown>) => {
      const result = await agent.callTool(tool, args)
      ctx.step(tool, JSON.stringify(result).slice(0, 600))
      assert.notEqual(result.isError, true, JSON.stringify(result))
      return result.structuredContent as T
    }
    type Claims = {
      claims: Array<{ quotes: Array<{ id: string; text: string }> }>
    }
    const found = await answer<Claims>('brain_ask', { question: 'Masse' })
    assert.equal(found.claims[0]?.quotes[0]?.text, QUOTE)
    await answer('brain_verify', { quoteId: found.claims[0]!.quotes[0]!.id })

    const proposed = await answer<{ proposal: string; stage: string }>(
      'brain_propose',
      claim('Länge', 1.2, 'm', AGENT_QUOTE),
    )
    assert.equal(proposed.stage, 'checked')
    const own = await answer('brain_proposals', {})
    assert.ok(JSON.stringify(own).includes(proposed.proposal))
    const after = await answer<Claims>('brain_ask', { question: 'Pendel' })
    // The excerpt of the first claim shows the whole paragraph, so only the quotes count.
    assert.deepEqual(
      after.claims.flatMap((c) => c.quotes.map((quote) => quote.text)),
      [QUOTE],
      "an agent's proposal is no claim",
    )

    for (const tool of ['brain_add_page', 'brain_decide']) {
      const refused = await agent.callTool(tool, {
        expert: 'Physik',
        title: 'Fremd',
      })
      ctx.step(tool, JSON.stringify(refused).slice(0, 300))
      assert.equal(
        refused.structuredContent?.code,
        'not_allowed',
        `${tool} is the user's`,
      )
    }

    await knowledge({ 'knowledge.read': 'write' })
    await expectOffer('without the propose right only reading is offered', [
      ...READING,
    ])
    const refused = await agent.callTool('brain_propose', {})
    assert.equal(refused.structuredContent?.code, 'not_allowed')

    await knowledge({})
    await expectOffer('without the knowledge rights nothing is offered', [])
    await agent.stop()
  } finally {
    files.remove()
  }
})
