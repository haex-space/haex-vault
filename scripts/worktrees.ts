// `pnpm worktrees prune [--remove]` lists the worktrees that can go (pull request merged or closed,
// every commit on a remote branch or in a pull request, nothing uncommitted, no process inside); with
// `--remove` it removes them and their local branches. It runs `git fetch --prune origin` first and
// needs `gh`; a worktree it cannot inspect is kept with the reason, the others are still listed.
// `pnpm worktrees cargo <cargo arguments>` runs cargo in the Nix devShell on the target all reviews
// share, without incremental builds. Why: scripts/lib/worktrees.ts. It waits its turn for the build
// lock (scripts/lib/buildLock.ts). `run` gives it up when the program starts; `test` keeps it to the
// end, because cargo starts its test binaries from the shared target one after another.
// `pnpm worktrees test [<cargo build arguments>] [-- <nextest run arguments>]` builds the tests under
// the lock, copies them (scripts/lib/testSnapshot.ts) and runs the copy with cargo-nextest without it.
import { execFileSync, spawn } from 'node:child_process'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readlinkSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { acquireBuildLock, refreshPathCrates } from './lib/buildLock.ts'
import {
  removeAbandoned,
  splitArguments,
  takeSnapshot,
  type BinariesList,
} from './lib/testSnapshot.ts'

import {
  cargoEnvironment,
  compiles,
  parseWorktreeList,
  unpublishedCommits,
  verdict,
  type ListedWorktree,
  type PullRequestRef,
  type Verdict,
  type WorktreeFacts,
} from './lib/worktrees.ts'

const run = (command: string, args: string[], cwd?: string): string => {
  try {
    return execFileSync(command, args, {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    })
  } catch (error) {
    // Name what failed: `gh` missing, offline or not logged in must not read like a git problem.
    const failure = error as NodeJS.ErrnoException & { stderr?: string }
    const detail =
      failure.code === 'ENOENT'
        ? `${command} is not installed`
        : (failure.stderr?.trim().split('\n')[0] ?? failure.message)
    throw new Error(`${command} ${args[0]}: ${detail}`, { cause: error })
  }
}

/** Whether a process has `path` or a folder below it as its working directory. */
function busy(path: string): boolean | null {
  let processes: string[]
  try {
    processes = readdirSync('/proc').filter((name) => /^\d+$/.test(name))
  } catch {
    return null
  }
  // /proc shows resolved paths; git may list the worktree through a symlink.
  let real = path
  try {
    real = realpathSync(path)
  } catch {
    // keep the listed path
  }
  return processes.some((pid) => {
    try {
      const cwd = readlinkSync(`/proc/${pid}/cwd`)
      return cwd === real || cwd.startsWith(`${real}/`)
    } catch {
      return false
    }
  })
}

function pullRequests(branch: string | null, head: string): PullRequestRef[] {
  if (branch) {
    const prs = JSON.parse(
      run('gh', [
        'pr',
        'list',
        '--head',
        branch,
        '--state',
        'all',
        '--limit',
        '100',
        '--json',
        'number,state,headRefOid',
      ]),
    ) as { number: number; state: string; headRefOid: string }[]
    return prs.map(({ number, state, headRefOid }) => ({
      number,
      state,
      headOid: headRefOid,
    }))
  }
  return JSON.parse(
    run('gh', [
      'api',
      `repos/{owner}/{repo}/commits/${head}/pulls`,
      '--jq',
      '[.[] | {number, headOid: .head.sha, state: (if .merged_at then "MERGED" else (.state | ascii_upcase) end)}]',
    ]),
  ) as PullRequestRef[]
}

/** What `verdict` needs to know; throws when git or GitHub cannot be asked. */
function inspect(worktree: ListedWorktree): WorktreeFacts {
  const { path, branch, head, locked, prunable } = worktree
  const base = { path, branch, locked }
  if (prunable || !existsSync(path)) {
    return {
      ...base,
      status: [],
      busy: false,
      pullRequests: [],
      unpublished: null,
      missing: true,
    }
  }
  const prs = pullRequests(branch, head)
  return {
    ...base,
    status: run('git', ['status', '--porcelain'], path)
      .split('\n')
      .filter(Boolean),
    busy: busy(path),
    pullRequests: prs,
    unpublished: unpublishedCommits(
      path,
      prs.flatMap((pr) => (pr.headOid ? [pr.headOid] : [])),
    ),
  }
}

function prune(remove: boolean): void {
  // Remote branches deleted after a merge must not still count as a place the commits live.
  try {
    run('git', ['fetch', '--prune', '--quiet', 'origin'])
  } catch (error) {
    console.error(`${(error as Error).message}`)
    console.error('Remote branches may be out of date: nothing is removed.')
    remove = false
  }
  let failed = false
  const listing = run('git', ['worktree', 'list', '--porcelain'])
  for (const worktree of parseWorktreeList(listing)) {
    const { path, branch } = worktree
    let answer: Verdict
    try {
      answer = verdict(inspect(worktree))
    } catch (error) {
      // One worktree git or GitHub cannot be asked about must not hide the others.
      answer = {
        remove: false,
        reason: `could not inspect: ${(error as Error).message}`,
      }
    }
    console.log(
      `${answer.remove ? 'REMOVE' : 'keep  '} ${path}  (${answer.reason})`,
    )
    if (answer.remove && remove) {
      try {
        run('git', ['worktree', 'remove', '--force', path])
        if (branch) run('git', ['branch', '-D', branch])
      } catch (error) {
        failed = true
        console.error(`  failed: ${(error as Error).message}`)
      }
    }
  }
  console.log(
    remove ? 'Done.' : 'Dry run. Add --remove to delete the REMOVE lines.',
  )
  if (failed) process.exitCode = 1
}

async function cargo(args: string[]): Promise<void> {
  const commonDir = run('git', [
    'rev-parse',
    '--path-format=absolute',
    '--git-common-dir',
  ]).trim()
  const env = cargoEnvironment(process.env, commonDir)
  const root = run('git', ['rev-parse', '--show-toplevel']).trim()
  const scratch = mkdtempSync(join(tmpdir(), 'haex-cargo-'))
  const lock = compiles(args)
    ? await acquireBuildLock(`${root}: cargo ${args.join(' ')}`)
    : null
  if (lock) refreshPathCrates(root)
  // The runner (scripts/cargo-run-linux.sh) creates this file when a program starts: cargo has
  // finished compiling then. Only `run` starts just one.
  if (args[0] === 'run' || args[0] === 'r')
    env.HAEX_BUILD_DONE = join(scratch, 'built')
  let released: Promise<void> | undefined
  const release = () => (released ??= lock?.release())
  const watch = setInterval(() => {
    if (existsSync(join(scratch, 'built'))) void release()
  }, 500)
  const child = spawn('nix', ['develop', '--command', 'cargo', ...args], {
    env,
    stdio: 'inherit',
  })
  // Ctrl-C reaches cargo from the terminal; this process waits for it and only then frees the lock.
  process.on('SIGINT', () => {})
  process.on('SIGTERM', () => child.kill('SIGTERM'))
  const status = await new Promise<number>((done) => {
    child.once('error', () => done(127))
    child.once('close', (code) => done(code ?? 1))
  })
  clearInterval(watch)
  await release()
  rmSync(scratch, { recursive: true, force: true })
  process.exitCode = status
}

/** A command of the devShell; `output` collects what it prints, else it goes to the terminal. */
function inShell(
  args: string[],
  env: NodeJS.ProcessEnv,
  output?: 'output',
): Promise<{ status: number; stdout: string }> {
  const child = spawn('nix', ['develop', '--command', ...args], {
    env,
    stdio: ['inherit', output ? 'pipe' : 'inherit', 'inherit'],
  })
  let stdout = ''
  child.stdout?.setEncoding('utf8').on('data', (text) => (stdout += text))
  const stop = () => child.kill('SIGTERM')
  process.once('SIGTERM', stop)
  return new Promise((done) => {
    const end = (status: number) => {
      process.off('SIGTERM', stop)
      done({ status, stdout })
    }
    child.once('error', () => end(127))
    child.once('close', (code) => end(code ?? 1))
  })
}

async function testWithoutLock(args: string[]): Promise<void> {
  const commonDir = run('git', [
    'rev-parse',
    '--path-format=absolute',
    '--git-common-dir',
  ]).trim()
  const env = cargoEnvironment(process.env, commonDir)
  const root = run('git', ['rev-parse', '--show-toplevel']).trim()
  const { build, run: runArgs } = splitArguments(args)
  const manifest = join(root, 'src-tauri', 'Cargo.toml')
  // Next to the shared target, so that the copies are reflinks.
  const runs = join(env.CARGO_TARGET_DIR as string, '..', 'runs')
  const folder = join(runs, String(process.pid))
  removeAbandoned(runs)
  // A killed run with the same process id may have left one.
  rmSync(folder, { recursive: true, force: true })
  mkdirSync(folder, { recursive: true })
  // Ctrl-C reaches the running command from the terminal too; this process ends a wait for the
  // lock, starts nothing more and cleans up.
  const interrupted = new AbortController()
  const interrupt = () => interrupted.abort()
  process.on('SIGINT', interrupt)
  process.on('SIGTERM', interrupt)
  try {
    const metadata = join(folder, 'cargo-metadata.json')
    const binaries = join(folder, 'binaries.json')
    const lock = await acquireBuildLock(`${root}: tests ${build.join(' ')}`, {
      signal: interrupted.signal,
    })
    try {
      interrupted.signal.throwIfAborted()
      refreshPathCrates(root)
      const list = await inShell(
        [
          'cargo',
          'nextest',
          'list',
          `--manifest-path=${manifest}`,
          '--list-type=binaries-only',
          '--message-format=json',
          ...build,
        ],
        env,
        'output',
      )
      if (list.status !== 0) {
        process.exitCode = list.status
        return
      }
      writeFileSync(binaries, list.stdout)
      const described = await inShell(
        [
          'cargo',
          'metadata',
          '--format-version=1',
          `--manifest-path=${manifest}`,
        ],
        env,
        'output',
      )
      if (described.status !== 0) {
        process.exitCode = described.status
        return
      }
      writeFileSync(metadata, described.stdout)
      interrupted.signal.throwIfAborted()
      takeSnapshot(
        JSON.parse(list.stdout) as BinariesList,
        join(folder, 'target'),
      )
    } finally {
      await lock.release()
    }
    // A Ctrl-C during the copy is heard only now.
    await new Promise((done) => setImmediate(done))
    interrupted.signal.throwIfAborted()
    const tests = await inShell(
      [
        'cargo',
        'nextest',
        'run',
        `--cargo-metadata=${metadata}`,
        `--binaries-metadata=${binaries}`,
        `--target-dir-remap=${join(folder, 'target')}`,
        `--workspace-remap=${join(root, 'src-tauri')}`,
        ...runArgs,
      ],
      env,
    )
    process.exitCode = tests.status
  } catch (error) {
    if (!interrupted.signal.aborted) throw error
    process.exitCode = 130
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

const [command, ...rest] = process.argv.slice(2)
if (command === 'prune') prune(rest.includes('--remove'))
else if (command === 'cargo') await cargo(rest)
else if (command === 'test') await testWithoutLock(rest)
else {
  console.error(
    'usage: worktrees.ts prune [--remove] (fetches origin first) | cargo <cargo arguments> | test [<build arguments>] [-- <nextest run arguments>]',
  )
  process.exit(2)
}
