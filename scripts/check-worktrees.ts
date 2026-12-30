// `pnpm check:worktrees`: the decisions of `pnpm worktrees` (scripts/lib/worktrees.ts).
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { test } from 'node:test'

import { SHERPA_ONNX_VERSION } from './lib/sherpaOnnxArchives.ts'
import {
  cargoEnvironment,
  compiles,
  parseWorktreeList,
  realChanges,
  sharedTargetDir,
  unpublishedCommits,
  verdict,
  type WorktreeFacts,
} from './lib/worktrees.ts'

const merged: WorktreeFacts = {
  path: '/r/.worktrees/a',
  branch: 'feat/a',
  status: [],
  busy: false,
  pullRequests: [{ number: 7, state: 'MERGED' }],
  unpublished: 0,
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

test('commits on no remote branch and in no pull request keep it, merged or closed', () => {
  const merged3 = verdict({ ...merged, unpublished: 3 })
  assert.deepEqual(merged3, {
    remove: false,
    reason: '3 commit(s) on no remote branch and in no pull request',
  })
  assert.equal(
    verdict({
      ...merged,
      pullRequests: [{ number: 8, state: 'CLOSED' }],
      unpublished: 1,
    }).remove,
    false,
  )
})

test('not knowing whether the commits are published keeps it', () => {
  assert.equal(verdict({ ...merged, unpublished: null }).remove, false)
})

test('a locked worktree or one whose directory is gone stays', () => {
  assert.deepEqual(verdict({ ...merged, locked: true }), {
    remove: false,
    reason: 'locked',
  })
  assert.equal(verdict({ ...merged, missing: true }).remove, false)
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
  assert.equal(env.CARGO_PROFILE_DEV_DEBUG, 'line-tables-only')
  assert.equal(env.AWS_LC_SYS_USE_SYSTEM, '0')
  assert.equal(env.PATH, '/bin')
})

test('a target the caller chose stays', () => {
  const env = cargoEnvironment({ CARGO_TARGET_DIR: '/mine' }, '/repo/.git')
  assert.equal(env.CARGO_TARGET_DIR, '/mine')
})

test('a debug level the caller chose stays', () => {
  const env = cargoEnvironment({ CARGO_PROFILE_DEV_DEBUG: '2' }, '/repo/.git')
  assert.equal(env.CARGO_PROFILE_DEV_DEBUG, '2')
})

test('the list of worktrees leaves the main checkout out', () => {
  const porcelain = [
    'worktree /repo\nHEAD aaa\nbranch refs/heads/main',
    'worktree /repo/.worktrees/a\nHEAD bbb\nbranch refs/heads/feat/a',
    'worktree /repo/.worktrees/b\nHEAD ccc\ndetached',
  ].join('\n\n')
  assert.deepEqual(parseWorktreeList(porcelain + '\n'), [
    {
      path: '/repo/.worktrees/a',
      branch: 'feat/a',
      head: 'bbb',
      locked: false,
      prunable: false,
    },
    {
      path: '/repo/.worktrees/b',
      branch: null,
      head: 'ccc',
      locked: false,
      prunable: false,
    },
  ])
})

test('the list reads locked and prunable worktrees', () => {
  const porcelain = [
    'worktree /repo\nHEAD aaa\nbranch refs/heads/main',
    'worktree /repo/.worktrees/a\nHEAD bbb\nbranch refs/heads/a\nlocked in use',
    'worktree /repo/.worktrees/b\nHEAD ccc\ndetached\nprunable gitdir file points to non-existent location',
  ].join('\n\n')
  const [a, b] = parseWorktreeList(porcelain)
  assert.deepEqual([a.locked, a.prunable], [true, false])
  assert.deepEqual([b.locked, b.prunable], [false, true])
})

/** A clone of a bare "origin" with `main`, to count commits that exist nowhere else. */
function withClone(
  run: (clone: string, git: (...args: string[]) => string) => void,
) {
  const root = mkdtempSync(join(tmpdir(), 'worktrees-check-'))
  const git =
    (cwd: string) =>
    (...args: string[]) =>
      execFileSync(
        'git',
        [
          '-c',
          'user.name=t',
          '-c',
          'user.email=t@example.test',
          '-c',
          'commit.gpgsign=false',
          ...args,
        ],
        { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] },
      )
  try {
    git(root)('init', '--bare', '--initial-branch=main', 'origin.git')
    git(root)('clone', '-q', 'origin.git', 'clone')
    const clone = join(root, 'clone')
    const g = git(clone)
    writeFileSync(join(clone, 'a.txt'), 'a\n')
    g('add', '.')
    g('commit', '-q', '-m', 'init')
    g('push', '-q', 'origin', 'HEAD:main')
    g('fetch', '-q')
    run(clone, g)
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
}

const commit = (
  clone: string,
  g: (...args: string[]) => string,
  file: string,
) => {
  writeFileSync(join(clone, file), `${file}\n`)
  g('add', '.')
  g('commit', '-q', '-m', file)
  return g('rev-parse', 'HEAD').trim()
}

test('a commit that is on the default branch is published', () => {
  withClone((clone) => {
    assert.equal(unpublishedCommits(clone, []), 0)
  })
})

test('commits pushed to a remote branch are published, later ones are not', () => {
  withClone((clone, g) => {
    commit(clone, g, 'one')
    g('push', '-q', 'origin', 'HEAD:feat/x')
    g('fetch', '-q')
    assert.equal(unpublishedCommits(clone, []), 0)
    commit(clone, g, 'two')
    commit(clone, g, 'three')
    assert.equal(unpublishedCommits(clone, []), 2)
  })
})

test('a squash-merged branch counts through its pull request head, commits after it do not', () => {
  withClone((clone, g) => {
    const prHead = commit(clone, g, 'work')
    // The branch is deleted on the remote after the squash merge: no ref holds `work` any more.
    assert.equal(unpublishedCommits(clone, []), 1)
    assert.equal(unpublishedCommits(clone, [prHead]), 0)
    commit(clone, g, 'after-merge')
    assert.equal(unpublishedCommits(clone, [prHead]), 1)
  })
})

test('a pull request head this clone lacks, or a malformed one, changes nothing', () => {
  withClone((clone, g) => {
    commit(clone, g, 'work')
    assert.equal(unpublishedCommits(clone, ['0'.repeat(40), '--all']), 1)
  })
})

test('git failing in the folder means not knowing', () => {
  assert.equal(
    unpublishedCommits(join(tmpdir(), 'worktrees-check-missing'), []),
    null,
  )
})

test(
  'programs cargo starts load the speech libraries no build overwrites',
  { skip: process.platform !== 'linux' },
  (context) => {
    const root = resolve(import.meta.dirname, '..')
    const config = readFileSync(resolve(root, '.cargo/config.toml'), 'utf8')
    const runner = /^runner = "([^"]+)"$/m.exec(config)?.[1]
    assert.ok(runner, 'a runner is set in .cargo/config.toml')

    const target = mkdtempSync(join(tmpdir(), 'haex-target-'))
    context.after(() => rmSync(target, { recursive: true }))
    const program = join(target, 'debug/deps/program')
    mkdirSync(dirname(program), { recursive: true })
    writeFileSync(program, '#!/bin/sh\necho "$LD_LIBRARY_PATH|$*"\n', {
      mode: 0o755,
    })
    const start = () =>
      execFileSync(resolve(root, runner), [program, '--exact', 'a b'], {
        encoding: 'utf8',
        env: { ...process.env, LD_LIBRARY_PATH: '/copies' },
      }).trim()

    assert.equal(start(), '/copies|--exact a b', 'a build without `voice`')

    const libraries = join(
      target,
      `sherpa-onnx-prebuilt/sherpa-onnx-v${SHERPA_ONNX_VERSION}-linux-x64-shared-lib/lib`,
    )
    mkdirSync(libraries, { recursive: true })
    assert.equal(start(), `${libraries}:/copies|--exact a b`)
  },
)

test('cargo starts its devShell without the library path of an outer one', () => {
  const env = cargoEnvironment({ LD_LIBRARY_PATH: '/nix/x/lib' }, '/r/.git')
  assert.equal(env.LD_LIBRARY_PATH, undefined)
})

test('only a cargo call that compiles takes the build lock', () => {
  for (const args of ['build', 'test -- --help', 'run x -h'])
    assert.equal(compiles(args.split(' ')), true, args)
  for (const args of ['fmt', '--help', '-V', 'test --help', 'run -h'])
    assert.equal(compiles(args.split(' ')), false, args)
})

test(
  'a test binary gets a copy of the application of its own profile',
  { skip: process.platform !== 'linux' },
  (context) => {
    const root = mkdtempSync(join(tmpdir(), 'haex-target-'))
    context.after(() => rmSync(root, { recursive: true }))
    const debug = join(root, 'debug')
    mkdirSync(join(debug, 'deps'), { recursive: true })
    mkdirSync(join(root, 'sherpa-onnx-prebuilt'))
    mkdirSync(join(root, 'copies'))
    writeFileSync(join(debug, 'haex'), 'app', { mode: 0o755 })
    const program = join(debug, 'deps/program')
    writeFileSync(program, '#!/bin/sh\necho "$HAEX_TEST_APP"\n', {
      mode: 0o755,
    })
    const runner = resolve(import.meta.dirname, 'cargo-run-linux.sh')
    const out = execFileSync(runner, [program], {
      encoding: 'utf8',
      env: {
        ...process.env,
        HAEX_BUILD_DONE: join(root, 'built'),
        HAEX_TEST_APP_DIR: join(root, 'copies'),
      },
    })
    assert.equal(out.trim(), join(root, 'copies/haex'))
  },
)
