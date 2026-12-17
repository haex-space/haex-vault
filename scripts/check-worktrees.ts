// `pnpm check:worktrees`: the decisions of `pnpm worktrees` (scripts/lib/worktrees.ts).
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  cargoEnvironment,
  parseWorktreeList,
  realChanges,
  sharedTargetDir,
  verdict,
  type WorktreeFacts,
} from './lib/worktrees.ts'

const merged: WorktreeFacts = {
  path: '/r/.worktrees/a',
  branch: 'feat/a',
  status: [],
  busy: false,
  pullRequests: [{ number: 7, state: 'MERGED' }],
}

test('a clean idle worktree of a merged pull request can go', () => {
  assert.deepEqual(verdict(merged), {
    remove: true,
    reason: 'merged or closed: #7',
  })
})

test('a closed pull request counts like a merged one', () => {
  assert.equal(
    verdict({ ...merged, pullRequests: [{ number: 8, state: 'CLOSED' }] })
      .remove,
    true,
  )
})

test('an open pull request keeps the worktree, even beside a merged one', () => {
  const answer = verdict({
    ...merged,
    pullRequests: [
      { number: 7, state: 'MERGED' },
      { number: 9, state: 'OPEN' },
    ],
  })
  assert.deepEqual(answer, { remove: false, reason: 'PR #9 is open' })
})

test('no pull request keeps the worktree: its work may be unpublished', () => {
  assert.equal(verdict({ ...merged, pullRequests: [] }).remove, false)
})

test('a process in the worktree, or not knowing, keeps it', () => {
  assert.equal(verdict({ ...merged, busy: true }).remove, false)
  assert.equal(verdict({ ...merged, busy: null }).remove, false)
})

test('uncommitted work keeps it, regenerated output does not', () => {
  assert.equal(
    verdict({ ...merged, status: [' M src/lib/a.ts'] }).remove,
    false,
  )
  assert.equal(verdict({ ...merged, status: ['?? notes.md'] }).remove, false)
  assert.equal(
    verdict({
      ...merged,
      status: [' M src/types/bindings/AgentHeader.ts', '?? .tmp/'],
    }).remove,
    true,
  )
})

test('realChanges reads the path of a status line', () => {
  assert.deepEqual(
    realChanges([' M a.ts', '?? .tmp/x', ' M src/types/bindings/B.ts']),
    ['a.ts'],
  )
})

test('reviews share one target without incremental builds', () => {
  assert.equal(
    sharedTargetDir('/repo/.git'),
    '/repo/.worktrees/.targets/shared',
  )
  const env = cargoEnvironment({ PATH: '/bin' }, '/repo/.git')
  assert.equal(env.CARGO_TARGET_DIR, '/repo/.worktrees/.targets/shared')
  assert.equal(env.CARGO_INCREMENTAL, '0')
  assert.equal(env.AWS_LC_SYS_USE_SYSTEM, '0')
  assert.equal(env.PATH, '/bin')
})

test('a target the caller chose stays', () => {
  const env = cargoEnvironment({ CARGO_TARGET_DIR: '/mine' }, '/repo/.git')
  assert.equal(env.CARGO_TARGET_DIR, '/mine')
})

test('the list of worktrees leaves the main checkout out', () => {
  const porcelain = [
    'worktree /repo\nHEAD aaa\nbranch refs/heads/main',
    'worktree /repo/.worktrees/a\nHEAD bbb\nbranch refs/heads/feat/a',
    'worktree /repo/.worktrees/b\nHEAD ccc\ndetached',
  ].join('\n\n')
  assert.deepEqual(parseWorktreeList(porcelain + '\n'), [
    { path: '/repo/.worktrees/a', branch: 'feat/a', head: 'bbb' },
    { path: '/repo/.worktrees/b', branch: null, head: 'ccc' },
  ])
})
