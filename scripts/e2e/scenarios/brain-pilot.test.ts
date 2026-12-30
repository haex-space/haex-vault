import assert from 'node:assert/strict'
import { join } from 'node:path'

import { editStandardRights, standardRights } from '../lib/agent-profiles.ts'
import { deviceFiles } from '../lib/extension-files.ts'
import {
  connectProvider,
  createAndUnlock,
  openChat,
  unwrap,
  type FlowInstance,
} from '../lib/flows.ts'
import type { Provider, ScriptStep } from '../lib/provider.ts'
import { scenario, type ScenarioContext } from '../lib/scenario.ts'
import { waitForLocation } from '../lib/settings.ts'
import { readInWiki } from '../lib/wiki.ts'

// The knowledge base of haex-brain through the chat (its evals/vault-pilot): a claim with its quote
// and a gap, a contradicting second source, and the user's decision, each in a chat of its own; then
// the page is read in the wiki app (spec 133, US1) and the owner removes one source for good in the
// settings (T068a). The model is scripted, so this covers the tools, the approvals and the stored
// results, not whether a model picks the right calls.

const QUOTE_A = 'Das Pendel hat die Masse 0,50 kg.'
const QUOTE_B = 'Das Pendel hat die Masse 0,70 kg.'
const REASON = 'B ist die Referenzmessung für diesen Test'

type Quote = { text: string; source: { locator: string } }
type Claim = { id: string; quotes: Quote[] }

type Message = { content: unknown }
type Body = { tools?: unknown[]; messages?: Message[] }

/** What the tools answered in this turn, oldest first. */
function toolResults(body: Body): string[] {
  return (body.messages ?? []).flatMap((message) =>
    (Array.isArray(message.content) ? message.content : [])
      .filter((block) => block.type === 'tool_result')
      .map((block: { content?: unknown }) =>
        typeof block.content === 'string'
          ? block.content
          : (block.content as { text?: string }[])
              .map((part) => part.text ?? '')
              .join(''),
      ),
  )
}

const turnRequests = (provider: Provider) =>
  provider
    .requests()
    .map((request) => request.body as Body | undefined)
    .filter((body): body is Body => (body?.tools?.length ?? 0) > 0)

/** The JSON of a tool result, with whatever the chat wraps around it left out. */
function json<T>(result: string): T {
  const from = result.indexOf('{')
  const to = result.lastIndexOf('}')
  assert.ok(from >= 0 && to > from, `no JSON in ${result}`)
  return JSON.parse(result.slice(from, to + 1)) as T
}

const propose = (source: string, quote: string, mass: number): ScriptStep => ({
  tool: 'brain_propose',
  input: {
    expert: 'Physik',
    page: 'Pendel',
    type: 'measured_value',
    frame_independent: true,
    structured: {
      subject: { kind: 'surface', value: 'Pendel' },
      property: { kind: 'term', value: 'mass' },
      value: { kind: 'measure', value: { value: mass, unit: 'kg' } },
    },
    quotes: [{ source, text: quote, language: 'de' }],
  },
})

/** Runs one chat turn in a new chat and allows every question; resolves with the tool results. */
async function turn(
  ctx: ScenarioContext,
  instance: FlowInstance,
  provider: Provider,
  message: string,
  steps: ScriptStep[],
): Promise<{ results: string[]; questions: string[] }> {
  await instance.click('chat-new')
  const before = turnRequests(provider).length
  provider.behave({
    kind: 'script',
    steps: [...steps, { text: 'fertig' }],
  })
  await instance.type('chat-input', message)
  await instance.click('chat-send')

  const questions: string[] = []
  await ctx.waitFor(
    `the turn "${message}" to end`,
    async () => {
      // The chat's approval: read what it shows, then "Erlauben" once it can be pressed.
      const question = await instance.exec<string>(
        `const allow = [...document.querySelectorAll('button')]
           .find((b) => b.textContent.trim() === 'Erlauben' && !b.disabled)
         if (!allow) return ''
         const text = (allow.closest('[role="dialog"]') ?? document.body).innerText
         allow.click()
         return text`,
      )
      if (question !== '') {
        if (questions.at(-1) !== question) questions.push(question)
        return false
      }
      return turnRequests(provider).length - before > steps.length
    },
    { timeoutMs: 90_000 },
  )
  const results = toolResults(turnRequests(provider).at(-1)!)
  for (const result of results) ctx.step('tool result', result.slice(0, 600))
  return { results, questions }
}

scenario('brain-pilot', { timeoutMs: 420_000 }, async (ctx) => {
  const files = deviceFiles('haex-brain-pilot-')
  try {
    const instance = await ctx.startInstance()
    const name = 'e2e-brain-pilot'
    await createAndUnlock(instance, { name })
    files.write('messung-a.txt', `${QUOTE_A}\n`)
    files.write('messung-b.txt', `${QUOTE_B}\n`)
    const sourceA = join(files.folder, 'messung-a.txt')
    const sourceB = join(files.folder, 'messung-b.txt')

    // The page hands the actions to Rust before it takes a deep link.
    await instance.navigate(
      `tauri://localhost/workspace/${encodeURIComponent(name)}?open=system.files`,
    )
    await instance.waitForDisplayed('files-sidebar')

    const rights = await standardRights(instance)
    await editStandardRights(instance, {
      operate: {
        ...(rights.operate as Record<string, string> | undefined),
        'knowledge.read': 'write',
        'knowledge.propose': 'write',
        'knowledge.user': 'write',
      },
    })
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
          settings: {
            ...view.settings,
            permittedSources: [sourceA, sourceB],
          },
        },
      }),
    )
    const provider = await ctx.provider()
    await connectProvider(instance, provider)
    await openChat(instance)

    const find: ScriptStep = {
      tool: 'find_actions',
      input: { query: 'Wissensbasis' },
    }
    const first = await turn(ctx, instance, provider, 'Messung A übernehmen', [
      find,
      { tool: 'brain_add_page', input: { expert: 'Physik', title: 'Pendel' } },
      propose(sourceA, QUOTE_A, 0.5),
      { tool: 'brain_ask', input: { question: 'Masse' } },
      { tool: 'brain_ask', input: { question: 'Welche Farbe hat Schnee?' } },
    ])
    assert.ok(first.questions.length >= 1, 'creating the page is asked')
    const [, , integrated, mass, snow] = first.results
    assert.equal(json<{ stage: string }>(integrated!).stage, 'integrated')
    const found = json<{ claims: Claim[] }>(mass!)
    assert.equal(found.claims[0]?.quotes[0]?.text, QUOTE_A)
    assert.equal(found.claims[0]?.quotes[0]?.source.locator, sourceA)
    const gap = json<{ claims: Claim[]; gaps: string[] }>(snow!)
    assert.equal(gap.claims.length, 0)
    assert.equal(gap.gaps.length, 1)
    ctx.step('the claim is found with its quote, the gap is named')

    let claimB = ''
    let disagreement = ''
    const second = await turn(ctx, instance, provider, 'Messung B prüfen', [
      find,
      { tool: 'brain_ask', input: { question: 'Masse' } },
      propose(sourceB, QUOTE_B, 0.7),
      { tool: 'find_actions', input: { query: 'list disagreements' } },
      { tool: 'brain_disagreements', input: {} },
    ])
    const [, again, , , open] = second.results
    assert.equal(
      json<{ claims: Claim[] }>(again!).claims[0]?.quotes[0]?.text,
      QUOTE_A,
    )
    const disagreements = json<{
      disagreements: { id: string; claims: Claim[] }[]
    }>(open!).disagreements
    assert.equal(disagreements.length, 1)
    disagreement = disagreements[0]!.id
    const sides = disagreements[0]!.claims
    assert.deepEqual(sides.map((claim) => claim.quotes[0]?.text).sort(), [
      QUOTE_A,
      QUOTE_B,
    ])
    claimB = sides.find((claim) => claim.quotes[0]?.text === QUOTE_B)!.id
    ctx.step('one open disagreement with both quotes')

    // The new chat has seen no id yet: the app turns away a decision until a tool has named it.
    const third = await turn(ctx, instance, provider, 'Ich entscheide', [
      { tool: 'find_actions', input: { query: 'list disagreements' } },
      { tool: 'brain_disagreements', input: {} },
      { tool: 'find_actions', input: { query: 'settle a disagreement' } },
      {
        tool: 'brain_decide',
        input: {
          disagreementId: disagreement,
          decision: 'trust',
          claimId: claimB,
          reason: REASON,
        },
      },
      { tool: 'find_actions', input: { query: 'list disagreements' } },
      { tool: 'brain_disagreements', input: { settled: true } },
    ])
    assert.equal(third.questions.length, 1, 'the decision is asked')
    assert.ok(third.questions[0]!.includes('0,70'), third.questions[0])
    const settled = third.results.at(-1)!
    for (const part of [REASON, QUOTE_A, QUOTE_B])
      assert.ok(settled.includes(part), `${part} is missing in ${settled}`)
    ctx.step('the decision, its reason and both quotes stay')

    await readInWiki(ctx, instance, {
      page: 'Pendel',
      claim: claimB,
      quote: QUOTE_B,
    })

    await instance.navigate(
      `tauri://localhost/workspace/${encodeURIComponent(name)}?open=system.settings&at=%2Fai%2Fknowledge%2Fstored`,
    )
    await waitForLocation(instance, 'ai.knowledge.stored', 10000)
    const stored = () =>
      instance.exec<string[]>(
        `return [...document.querySelectorAll('[data-testid="knowledge-stored-source"]')]
           .map((source) => source.innerText)`,
      )
    await ctx.waitFor(
      'both sources to be listed',
      async () => (await stored()).length === 2,
    )

    await instance.exec(
      `[...document.querySelectorAll('[data-testid="knowledge-stored-source"]')]
         .find((source) => source.innerText.includes(arguments[0]))
         .querySelector('[data-testid="knowledge-stored-remove"]').click()`,
      [sourceA],
    )
    await instance.waitForDisplayed('knowledge-remove-dialog')
    const confirmDisabled = () =>
      instance.exec<boolean>(
        `return document.querySelector('[data-testid="knowledge-remove-confirm"]').disabled`,
      )
    assert.equal(await confirmDisabled(), true, 'a reason is required')
    await instance.type('knowledge-remove-reason', 'Gehört nicht in den Test')
    await ctx.waitFor(
      'the confirmation to be possible',
      async () => !(await confirmDisabled()),
    )
    await instance.click('knowledge-remove-confirm')
    await ctx.waitFor('the version to be gone', async () => {
      const left = await stored()
      return left.length === 1 && left[0]!.includes(sourceB)
    })
    await ctx.waitFor('the dialog to close', () =>
      instance.exec<boolean>(
        `return !document.querySelector('[data-testid="knowledge-remove-dialog"]')`,
      ),
    )
    const toasts = await instance.exec<string>(
      `return [...document.querySelectorAll('[data-sonner-toast]')]
         .map((toast) => toast.innerText).join(' | ')`,
    )
    ctx.step('toasts after the removal', toasts)
    assert.ok(!toasts.includes('gibt es nicht mehr'), toasts)
    ctx.step('the owner removed one source for good')
  } finally {
    files.remove()
  }
})
