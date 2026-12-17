// `pnpm worktrees prune [--remove]` lists the worktrees that can go (pull request merged or closed,
// nothing uncommitted, no process inside); with `--remove` it removes them and their local branches.
// `pnpm worktrees cargo <cargo arguments>` runs cargo in the Nix devShell on the target all reviews
// share, without incremental builds. Why: scripts/lib/worktrees.ts.
import { execFileSync, spawnSync } from 'node:child_process'
import { readdirSync, readlinkSync } from 'node:fs'

import {
  cargoEnvironment,
  parseWorktreeList,
  verdict,
  type PullRequestRef,
} from './lib/worktrees.ts'

const run = (command: string, args: string[], cwd?: string): string =>
  execFileSync(command, args, {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'ignore'],
  })

/** Whether a process has `path` or a folder below it as its working directory. */
function busy(path: string): boolean | null {
  let processes: string[]
  try {
    processes = readdirSync('/proc').filter((name) => /^\d+$/.test(name))
  } catch {
    return null
  }
  return processes.some((pid) => {
    try {
      const cwd = readlinkSync(`/proc/${pid}/cwd`)
      return cwd === path || cwd.startsWith(`${path}/`)
    } catch {
      return false
    }
  })
}

function pullRequests(branch: string | null, head: string): PullRequestRef[] {
  const json = branch
    ? run('gh', [
        'pr',
        'list',
        '--head',
        branch,
        '--state',
        'all',
        '--json',
        'number,state',
      ])
    : run('gh', [
        'api',
        `repos/{owner}/{repo}/commits/${head}/pulls`,
        '--jq',
        '[.[] | {number, state: (if .merged_at then "MERGED" else (.state | ascii_upcase) end)}]',
      ])
  return JSON.parse(json) as PullRequestRef[]
}

function prune(remove: boolean): void {
  const listing = run('git', ['worktree', 'list', '--porcelain'])
  for (const { path, branch, head } of parseWorktreeList(listing)) {
    const answer = verdict({
      path,
      branch,
      status: run('git', ['status', '--porcelain'], path)
        .split('\n')
        .filter(Boolean),
      busy: busy(path),
      pullRequests: pullRequests(branch, head),
    })
    console.log(
      `${answer.remove ? 'REMOVE' : 'keep  '} ${path}  (${answer.reason})`,
    )
    if (answer.remove && remove) {
      run('git', ['worktree', 'remove', '--force', path])
      if (branch) run('git', ['branch', '-D', branch])
    }
  }
  console.log(
    remove ? 'Done.' : 'Dry run. Add --remove to delete the REMOVE lines.',
  )
}

function cargo(args: string[]): never {
  const commonDir = run('git', [
    'rev-parse',
    '--path-format=absolute',
    '--git-common-dir',
  ]).trim()
  const env = cargoEnvironment(process.env, commonDir)
  const result = spawnSync('nix', ['develop', '--command', 'cargo', ...args], {
    env,
    stdio: 'inherit',
  })
  process.exit(result.status ?? 1)
}

const [command, ...rest] = process.argv.slice(2)
if (command === 'prune') prune(rest.includes('--remove'))
else if (command === 'cargo') cargo(rest)
else {
  console.error(
    'usage: worktrees.ts prune [--remove] | cargo <cargo arguments>',
  )
  process.exit(2)
}
