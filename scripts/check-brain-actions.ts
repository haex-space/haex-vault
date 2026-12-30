// Part of `pnpm check:agent-actions` (haex-brain T068): the knowledge-base actions of the catalog
// against their Rust executor, `src-tauri/src/brain/tools.rs`. Each action has the scope of the Rust
// list it is in, so the user actions that Rust asks for every call are the ones of
// `knowledge.user`; the tool names are those of haex-brain's chat-tools contract; and no action
// removes content permanently (haex-brain T068a keeps that an owner action outside the catalog).
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { toToolName } from '../src/lib/actions/agentTools.ts'
import { BRAIN_ACTIONS } from '../src/lib/actions/brainActions.ts'
import { ALL_ACTIONS } from '../src/lib/actions/catalog.ts'

const tools = readFileSync(
  new URL('../src-tauri/src/brain/tools.rs', import.meta.url),
  'utf8',
)

function rustIds(name: string): string[] {
  const list = new RegExp(`${name}: &\\[&str\\] = &\\[([^\\]]*)\\]`).exec(
    tools,
  )?.[1]
  assert.ok(list, `${name} not found`)
  return [...list.matchAll(/"([^"]+)"/g)].map((match) => match[1] ?? '')
}

test('each knowledge-base action has the scope of its Rust list', () => {
  const scopes: Record<string, string[]> = {
    'knowledge.read': rustIds('READ_ACTION_IDS'),
    'knowledge.propose': rustIds('PROPOSE_ACTION_IDS'),
    'knowledge.user': rustIds('USER_ACTION_IDS'),
  }
  for (const action of BRAIN_ACTIONS)
    assert.ok(scopes[action.scope]?.includes(action.id), action.id)
  const listed = Object.values(scopes).flat().sort()
  assert.deepEqual(listed, BRAIN_ACTIONS.map((a) => a.id).sort())
  assert.deepEqual(
    ALL_ACTIONS.filter((a) => a.scope.startsWith('knowledge.'))
      .map((a) => a.id)
      .sort(),
    listed,
    'the knowledge scopes hold only these actions',
  )
})

test('the tool names are those of the chat-tools contract', () => {
  assert.deepEqual(BRAIN_ACTIONS.map((a) => toToolName(a.id)).sort(), [
    'brain_add_page',
    'brain_ask',
    'brain_decide',
    'brain_disagreements',
    'brain_keep_full_copy',
    'brain_proposals',
    'brain_propose',
    'brain_rate_source',
    'brain_search',
    'brain_verify',
    'brain_viewpoints',
    'brain_where_from',
  ])
})

test('the user actions are asked for by the chat, not by a dialog of their own', () => {
  for (const action of BRAIN_ACTIONS) {
    assert.equal(action.runner, 'native', action.id)
    assert.ok(!action.confirmsItself, action.id)
    if (action.scope === 'knowledge.user')
      assert.match(action.description, /approves every call/, action.id)
  }
})

test('no knowledge-base action removes content permanently', () => {
  for (const action of BRAIN_ACTIONS) {
    assert.notEqual(action.effect, 'destructive', action.id)
    assert.doesNotMatch(action.id, /remov|delet|history|purge/, action.id)
    assert.doesNotMatch(
      action.description,
      /\bremov|\bdelet|permanent/i,
      action.id,
    )
  }
})

// A model cannot guess the nested shape of a structured claim, so the schema shows one in full.
test('brain_propose shows a structured claim by example', () => {
  const propose = BRAIN_ACTIONS.find((action) => action.id === 'brain.propose')
  const text = propose?.input.properties?.structured?.description ?? ''
  const example = JSON.parse(text.slice(text.indexOf('Example: ') + 9, -1))
  assert.equal(example.value.kind, 'measure')
  assert.deepEqual(example.value.value, { value: 0.5, unit: 'kg' })
})
