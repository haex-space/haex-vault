// `pnpm check:provider-models` (spec 121 FR-020 to FR-023): the list of a provider's models in its
// view: the filter, the counts, the order (a star or the switch moves nothing), what "Enable all" and "Disable all" act on, and why an identifier cannot be added.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { SETTINGS_PROVIDER_ACTIONS } from '../src/lib/actions/settingsProviderActions.ts'
import { validate } from '../src/lib/actions/schema.ts'
import {
  addProblem,
  filterModels,
  idsToSwitch,
  modelCounts,
  remoteId,
  type ListedModel,
} from '../src/lib/providers/modelList.ts'

const P = '11111111-2222-3333-4444-555555555555'

function model(remote: string, extra: Partial<ListedModel> = {}): ListedModel {
  return {
    id: `${P}:${remote}`,
    name: remote,
    hidden: false,
    userAdded: false,
    ...extra,
  }
}

test('the remote id is what follows the provider id, colons in it kept', () => {
  assert.equal(remoteId(`${P}:llama3:8b`), 'llama3:8b')
  assert.equal(remoteId('plain'), 'plain')
})

test('the filter needs every word, ignores case, and looks at name and identifier', () => {
  const list = [
    model('Qwen3-Coder', { name: 'Qwen Coder' }),
    model('llama3:8b'),
    model('gpt-5'),
  ]
  assert.deepEqual(
    filterModels(list, 'qwen coder').map((m) => m.id),
    [list[0]!.id],
  )
  assert.deepEqual(
    filterModels(list, 'LLAMA 8B').map((m) => m.id),
    [list[1]!.id],
  )
  assert.deepEqual(
    filterModels(list, 'llama3:8').map((m) => m.id),
    [list[1]!.id],
  )
  assert.equal(filterModels(list, '   ').length, 3)
  // The provider's id is no part of what the person types.
  assert.equal(filterModels(list, 'llama gpt').length, 0)
  assert.equal(filterModels(list, P).length, 0)
})

test('the counts cover the whole list: models, starred models and hidden models', () => {
  const list = [model('a'), model('b', { hidden: true }), model('c')]
  const favorites = new Set([list[0]!.id, list[1]!.id, 'gone'])
  assert.deepEqual(modelCounts(list, favorites), {
    total: 3,
    favorites: 2,
    hidden: 1,
  })
})

test('the filter keeps the order, whatever is hidden', () => {
  const list = [
    model('a1', { hidden: true }),
    model('b'),
    model('a2'),
    model('a3', { hidden: true }),
  ]
  assert.deepEqual(filterModels(list, ''), list)
  assert.deepEqual(
    filterModels(list, 'a').map((m) => m.name),
    ['a1', 'a2', 'a3'],
  )
})

test('"Enable all" acts on what is hidden and "Disable all" on what is shown, of what is listed', () => {
  const list = [model('a'), model('b', { hidden: true }), model('c')]
  assert.deepEqual(idsToSwitch(list, true), [list[0]!.id, list[2]!.id])
  assert.deepEqual(idsToSwitch(list, false), [list[1]!.id])
  assert.deepEqual(idsToSwitch([], true), [])
})

test('an identifier is refused when empty or when the provider lists it already', () => {
  const list = [model('gpt-5'), model('llama3:8b')]
  assert.equal(addProblem('  ', list), 'empty')
  assert.equal(addProblem(' gpt-5 ', list), 'listed')
  assert.equal(addProblem('llama3:8b', list), 'listed')
  assert.equal(addProblem('gpt-6', list), null)
  assert.equal(addProblem('8b', list), null)
})

test('adding a model answers with the new id and the action declares it', () => {
  const action = SETTINGS_PROVIDER_ACTIONS.find(
    (a) => a.id === 'settings.provider.addModel',
  )
  assert.ok(action, 'the action exists')
  const answer = { modelId: `${P}:gpt-x` }
  const verdict = validate(action.result, answer)
  assert.ok(
    verdict.ok,
    `the answer ${JSON.stringify(answer)} validates: ${JSON.stringify(verdict)}`,
  )
})
