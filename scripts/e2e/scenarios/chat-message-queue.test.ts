import assert from 'node:assert/strict'
import { scenario, type ScenarioContext } from '../lib/scenario.ts'
import {
  connectProvider,
  createAndUnlock,
  openChat,
  unwrap,
  type FlowInstance,
} from '../lib/flows.ts'
import type { Provider } from '../lib/provider.ts'

// Spec 072 US9 (T158, SC-012 to SC-017): what the person types while the agent answers. A model that
// streams without end holds a turn open. Enter queues the messages as chips; a stop interrupts the
// turn only and the chips go out afterwards, one turn each, in the order they were typed. A scripted
// model that calls a tool holds a turn at the approval dialog: Ctrl+Enter and the chip's "Jetzt
// senden" hand a message to that turn, which stores it before its next model call (the request shows
// it right after the tool result); the X takes a chip back; a turn that fails returns the texts to the
// input field. The keys are sent as key events to the field, so no keyboard is needed. Written to say
// what it saw: every wait names the chips and the requests it looked at.

type Block = { type?: string; text?: string; content?: unknown }
type Message = { role: string; content: unknown }
type Body = { tools?: { name: string }[]; messages?: Message[] }

/** The requests of the chat turns: those that offer tools (a title request has none). */
function turnRequests(provider: Provider): Body[] {
  return provider
    .requests()
    .filter((request) => request.method === 'POST')
    .map((request) => request.body as Body)
    .filter((body) => (body?.tools?.length ?? 0) > 0)
}

function textOf(content: unknown): string {
  if (typeof content === 'string') return content
  if (!Array.isArray(content)) return ''
  return (content as Block[])
    .map((block) => (block.type === 'text' ? (block.text ?? '') : ''))
    .join('')
}

/** The text of the last user message a request carries. */
function lastUserText(body: Body | undefined): string {
  const users = (body?.messages ?? []).filter((m) => m.role === 'user')
  return textOf(users.at(-1)?.content)
}

/** The role and the block types of the last two messages: what stands right after a tool result. */
function tail(body: Body | undefined): string {
  return (body?.messages ?? [])
    .slice(-2)
    .map((m) => {
      const kinds = Array.isArray(m.content)
        ? (m.content as Block[]).map((b) => b.type).join('+')
        : 'text'
      return `${m.role}:${kinds}`
    })
    .join(' | ')
}

const chipCounts = (instance: FlowInstance) =>
  instance.exec<{ queued: number; inserting: number; texts: string[] }>(
    `const q = document.querySelectorAll('[data-testid="chat-queue-entry"]')
     const i = document.querySelectorAll('[data-testid="chat-queue-inserting"]')
     const texts = [...document.querySelectorAll('[data-testid="chat-queue"] li')]
       .map((li) => li.textContent.trim().replace(/\\s+/g, ' '))
     return { queued: q.length, inserting: i.length, texts }`,
  )

const setDraft = (instance: FlowInstance, text: string) =>
  instance.exec(
    `const input = document.querySelector('[data-testid="chat-input"]')
     input.value = arguments[0]
     input.dispatchEvent(new Event('input', { bubbles: true }))
     return true`,
    [text],
  )

const draft = (instance: FlowInstance) =>
  instance.exec<string>(
    `return document.querySelector('[data-testid="chat-input"]').value`,
  )

/** Types `text` and presses Enter (`ctrl`: Ctrl+Enter) in the agent's input field. */
async function submit(instance: FlowInstance, text: string, ctrl = false) {
  await setDraft(instance, text)
  await instance.exec(
    `const input = document.querySelector('[data-testid="chat-input"]')
     input.dispatchEvent(new KeyboardEvent('keydown', {
       key: 'Enter', ctrlKey: arguments[0], bubbles: true, cancelable: true,
     }))
     return true`,
    [ctrl],
  )
}

/** The stop button of a running turn (it has no test id; its label is the window's own). */
const clickStop = (instance: FlowInstance) =>
  instance.exec<boolean>(
    `const button = document.querySelector('button[aria-label="Abbruch"]')
     if (!button) return false
     button.click()
     return true`,
  )

/** Answers the approval of the running turn with "Erlauben". */
const clickAllow = (instance: FlowInstance) =>
  instance.exec<boolean>(
    `const button = [...document.querySelectorAll('button')]
       .find((b) => b.textContent.trim() === 'Erlauben')
     if (!button) return false
     button.click()
     return true`,
  )

async function waitForTurnRequests(
  ctx: ScenarioContext,
  provider: Provider,
  count: number,
) {
  await ctx.waitFor(
    `the model to be asked ${count} times`,
    () => turnRequests(provider).length >= count,
  )
  return turnRequests(provider)
}

/**
 * Presses the first element with this test id by a DOM click. The approval dialog that holds the turn
 * lies over the chips, so a WebDriver click on "Jetzt senden" is refused as "element not interactable";
 * a DOM click needs no free hit point, as with `clickAllow`.
 */
const pressHook = (instance: FlowInstance, hook: string) =>
  instance.exec<boolean>(
    `const button = document.querySelector('[data-testid="' + arguments[0] + '"]')
     if (!button) return false
     button.click()
     return true`,
    [hook],
  )

/** Whether the approval dialog's "Erlauben" is on screen (without pressing it). */
const clickAllowProbe = (instance: FlowInstance) =>
  instance.exec<boolean>(
    `return [...document.querySelectorAll('button')]
       .some((b) => b.textContent.trim() === 'Erlauben')`,
  )

scenario('chat-message-queue', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-message-queue' })
  const provider = await ctx.provider({ kind: 'stream-forever' })
  await connectProvider(instance, provider)
  unwrap(
    'set_pref',
    await instance.invoke('set_pref', {
      args: {
        scope: { kind: 'vault' },
        key: 'chat.permission_mode',
        value: 'manual',
      },
    }),
  )
  await openChat(instance)
  await instance.waitForDisplayed('chat-input')

  // 1. Enter while the turn runs queues; nothing is sent meanwhile (SC-012).
  await submit(instance, 'first message')
  await provider.waitForOpen()
  ctx.step('a turn is running')
  await submit(instance, 'queued one')
  await submit(instance, 'queued two')
  await ctx.waitFor(
    'two chips above the input field',
    async () => (await chipCounts(instance)).queued === 2,
  )
  assert.equal(
    turnRequests(provider).length,
    1,
    `queued messages must not start turns while one runs; chips: ${JSON.stringify(await chipCounts(instance))}`,
  )
  assert.equal(await draft(instance), '', 'the field is empty after queueing')
  ctx.step('Enter queued two messages as chips', 'queued one, queued two')

  // 2. A stop interrupts the turn only; the chips go out afterwards, one turn each, in order.
  provider.behave({ kind: 'stream-then-finish', chunks: 3, intervalMs: 100 })
  assert.equal(
    await clickStop(instance),
    true,
    'the stop button is shown while the turn runs',
  )
  const afterStop = await waitForTurnRequests(ctx, provider, 3)
  assert.deepEqual(
    afterStop.map(lastUserText),
    ['first message', 'queued one', 'queued two'],
    `turns after a stop, in typed order; chips: ${JSON.stringify(await chipCounts(instance))}`,
  )
  await ctx.waitFor(
    'the chips to be gone',
    async () => (await chipCounts(instance)).queued === 0,
  )
  ctx.step('a stop interrupted the turn; both chips went out in order')

  // 3. Ctrl+Enter hands a message to the running turn at its next model call (SC-013). The scripted
  // model calls a tool; manual approval holds the turn at the dialog while the message is sent.
  provider.behave({
    kind: 'script',
    steps: [
      { tool: 'find_actions', input: { query: 'settings' } },
      { text: 'done' },
    ],
  })
  const before = turnRequests(provider).length
  await submit(instance, 'a turn with a tool')
  await ctx.waitFor('the approval dialog', () => clickAllowProbe(instance))
  await submit(instance, 'injected with Ctrl+Enter', true)
  await ctx.waitFor(
    'the chip to say "Wird eingefügt"',
    async () => (await chipCounts(instance)).inserting === 1,
  )
  assert.equal(await clickAllow(instance), true, 'the approval is answered')
  const withInjection = await waitForTurnRequests(ctx, provider, before + 2)
  const second = withInjection[before + 1]
  assert.equal(
    lastUserText(second),
    'injected with Ctrl+Enter',
    `the second model call of the turn carries the message; its tail: ${tail(second)}`,
  )
  assert.match(
    tail(second),
    /^user:tool_result \| user:/,
    'right after the tool result, as a plain user message',
  )
  await ctx.waitFor(
    'the chip to go once the turn stored the message',
    async () => {
      const chips = await chipCounts(instance)
      return chips.queued + chips.inserting === 0
    },
  )
  ctx.step('Ctrl+Enter injected the message after the tool round', tail(second))

  // 4. "Jetzt senden" promotes a chip queued with Enter, keeping its place in the history.
  provider.behave({
    kind: 'script',
    steps: [
      { tool: 'find_actions', input: { query: 'files' } },
      { text: 'done' },
    ],
  })
  const beforePromotion = turnRequests(provider).length
  await submit(instance, 'another turn with a tool')
  await ctx.waitFor('the approval dialog', () => clickAllowProbe(instance))
  await submit(instance, 'queued, then promoted')
  await instance.waitForDisplayed('chat-queue-send-now')
  assert.equal(
    await pressHook(instance, 'chat-queue-send-now'),
    true,
    `the chip offers "Jetzt senden"; chips: ${JSON.stringify(await chipCounts(instance))}`,
  )
  await ctx.waitFor(
    'the promoted chip to say "Wird eingefügt"',
    async () => (await chipCounts(instance)).inserting === 1,
  )
  assert.equal(await clickAllow(instance), true)
  const promoted = (
    await waitForTurnRequests(ctx, provider, beforePromotion + 2)
  )[beforePromotion + 1]
  assert.equal(
    lastUserText(promoted),
    'queued, then promoted',
    `the promoted message is in the model's next call; its tail: ${tail(promoted)}`,
  )
  ctx.step('"Jetzt senden" promoted a queued chip')

  // 5. The X takes a chip back: it is never sent (FR-104).
  provider.behave({ kind: 'stream-forever' })
  const beforeWithdraw = turnRequests(provider).length
  await submit(instance, 'a turn to hold')
  await provider.waitForOpen()
  await submit(instance, 'queued and then withdrawn')
  await instance.waitForDisplayed('chat-queue-withdraw')
  await instance.click('chat-queue-withdraw')
  await ctx.waitFor(
    'the chip to be gone',
    async () => (await chipCounts(instance)).queued === 0,
  )
  provider.behave({ kind: 'stream-then-finish', chunks: 2, intervalMs: 100 })
  assert.equal(await clickStop(instance), true)
  await ctx.waitFor(
    'the stopped turn to leave the window idle',
    async () => !(await clickStop(instance)),
  )
  assert.equal(
    turnRequests(provider).length,
    beforeWithdraw + 1,
    'the withdrawn message started no turn',
  )
  ctx.step('the X took a chip back; nothing was sent')

  // 6. A turn that fails returns the texts to the field and sends nothing (SC-017).
  provider.behave({
    kind: 'script',
    steps: [{ tool: 'find_actions', input: { query: 'x' } }],
  })
  await submit(instance, 'a turn that will fail')
  await ctx.waitFor('the approval dialog', () => clickAllowProbe(instance))
  await submit(instance, 'text one')
  await submit(instance, 'text two')
  await ctx.waitFor(
    'two chips',
    async () => (await chipCounts(instance)).queued === 2,
  )
  provider.behave({ kind: 'error', status: 400 })
  assert.equal(await clickAllow(instance), true)
  await ctx.waitFor(
    'the texts to return to the field',
    async () => (await draft(instance)) === 'text one\n\ntext two',
  )
  assert.equal(
    turnRequests(provider).filter((body) => lastUserText(body) === 'text one')
      .length,
    0,
    'nothing was sent after the failure',
  )
  ctx.step('after the failed turn both texts are back in the field')
})
