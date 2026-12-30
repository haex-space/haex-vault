// Helpers of `node scripts/worktrees.ts` (tested by `pnpm check:worktrees`).
//
// Why this exists: a worktree that gets its own reflinked `src-tauri/target` looks free on btrfs, but
// every build in it forks gigabytes of `deps` and `incremental`, and the disk filled up twice in one
// day. Reviews and test runs share ONE target without incremental builds instead (and with line tables
// only: every integration test is a linked executable, and with full debug info each was 0.5-3.7 GB,
// seven copies of it per worktree/feature combination, 526 GB in `deps`), and worktrees whose
// pull request is merged or closed are listed (and on request removed) so their targets go with them.
import { execFileSync } from 'node:child_process'
import { dirname, join } from 'node:path'

/** The target directory reviews and test runs of every worktree share. */
export function sharedTargetDir(gitCommonDir: string): string {
  return join(dirname(gitCommonDir), '.worktrees', '.targets', 'shared')
}

/**
 * The environment `cargo` runs in for a review or a test run: one shared target, no incremental
 * cache, line tables instead of full debug info (backtraces keep their lines, the binaries shrink
 * several-fold), and the system AWS-LC kept out of the link (`aws-lc-sys` would pick it up and fail).
 * A `CARGO_TARGET_DIR` or `CARGO_PROFILE_DEV_DEBUG` the caller already set stays. The library path of
 * a devShell the caller is in is dropped: the `nix` that starts the next one is built against another
 * glibc and fails to load with it; `nix develop` sets its own again.
 */
export function cargoEnvironment(
  base: NodeJS.ProcessEnv,
  gitCommonDir: string,
): NodeJS.ProcessEnv {
  const { LD_LIBRARY_PATH: _outerShell, ...rest } = base
  return {
    ...rest,
    CARGO_TARGET_DIR: base.CARGO_TARGET_DIR || sharedTargetDir(gitCommonDir),
    CARGO_INCREMENTAL: '0',
    CARGO_PROFILE_DEV_DEBUG: base.CARGO_PROFILE_DEV_DEBUG || 'line-tables-only',
    AWS_LC_SYS_USE_SYSTEM: '0',
  }
}

export interface PullRequestRef {
  number: number
  state: string
  /** The last commit of the pull request; GitHub keeps it (`refs/pull/N/head`) after a merge or a close. */
  headOid?: string
}

export interface WorktreeFacts {
  path: string
  branch: string | null
  /** `git status --porcelain` lines. */
  status: string[]
  /** A process works inside the directory; `null` when that cannot be told on this system. */
  busy: boolean | null
  /** Pull requests of the branch, or of the commit when the worktree is detached. */
  pullRequests: PullRequestRef[]
  /**
   * Commits of HEAD that no remote branch and no pull request has; `null` when git cannot tell.
   * A merged or closed pull request says nothing about commits added after it, and a squash merge
   * leaves the branch's own commits out of the default branch, so the pull request heads count too.
   */
  unpublished: number | null
  /** `git worktree lock`: someone asked for this worktree to stay. */
  locked?: boolean
  /** The directory is gone; only git's bookkeeping is left. */
  missing?: boolean
}

/** Files a build or a test run regenerates; they never make a worktree worth keeping. */
const GENERATED = [/^src\/types\/bindings\//, /^\.tmp\//]

/** The paths in `git status --porcelain` output that are not regenerated output. */
export function realChanges(status: string[]): string[] {
  return status
    .map((line) => line.slice(3).replace(/^"|"$/g, ''))
    .filter((path) => !GENERATED.some((pattern) => pattern.test(path)))
}

export interface Verdict {
  remove: boolean
  reason: string
}

/** Whether a worktree can go: only when nothing of it can still be needed. */
export function verdict(facts: WorktreeFacts): Verdict {
  if (facts.missing) {
    return { remove: false, reason: 'directory is gone (git worktree prune)' }
  }
  if (facts.locked) return { remove: false, reason: 'locked' }
  if (facts.busy === null) {
    return {
      remove: false,
      reason: 'cannot tell whether a process uses it (needs /proc, Linux only)',
    }
  }
  if (facts.busy) return { remove: false, reason: 'a process works in it' }
  const changes = realChanges(facts.status)
  if (changes.length > 0) {
    return { remove: false, reason: `${changes.length} uncommitted change(s)` }
  }
  if (facts.pullRequests.length === 0) {
    return { remove: false, reason: 'no pull request found' }
  }
  const open = facts.pullRequests.find((pr) => pr.state === 'OPEN')
  if (open) return { remove: false, reason: `PR #${open.number} is open` }
  if (facts.unpublished === null) {
    return {
      remove: false,
      reason: 'cannot tell whether its commits are published',
    }
  }
  if (facts.unpublished > 0) {
    return {
      remove: false,
      reason: `${facts.unpublished} commit(s) on no remote branch and in no pull request`,
    }
  }
  const numbers = facts.pullRequests.map((pr) => `#${pr.number}`).join(' ')
  return { remove: true, reason: `merged or closed: ${numbers}` }
}

export interface ListedWorktree {
  path: string
  branch: string | null
  head: string
  locked: boolean
  prunable: boolean
}

/** The worktrees of `git worktree list --porcelain`, the main checkout (first block) left out. */
export function parseWorktreeList(porcelain: string): ListedWorktree[] {
  return porcelain
    .trim()
    .split(/\n\n+/)
    .slice(1)
    .map((block) => {
      const field = (name: string) =>
        new RegExp(`^${name} (.*)$`, 'm').exec(block)?.[1] ?? null
      return {
        path: field('worktree') ?? '',
        branch: field('branch')?.replace(/^refs\/heads\//, '') ?? null,
        head: field('HEAD') ?? '',
        locked: /^locked\b/m.test(block),
        prunable: /^prunable\b/m.test(block),
      }
    })
    .filter((worktree) => worktree.path !== '')
}

/**
 * How many commits of HEAD in `cwd` are on no remote branch and not in one of the pull request heads
 * `oids`; `null` when git cannot tell (the caller then keeps the worktree). Heads this clone does not
 * have are left out: they cannot contain a commit of ours.
 */
export function unpublishedCommits(cwd: string, oids: string[]): number | null {
  const git = (args: string[]): string =>
    execFileSync('git', args, {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    })
  try {
    const known = oids.filter((oid) => {
      if (!/^[0-9a-f]{40,64}$/.test(oid)) return false
      try {
        git(['cat-file', '-e', `${oid}^{commit}`])
        return true
      } catch {
        return false
      }
    })
    const count = Number.parseInt(
      git(['rev-list', '--count', 'HEAD', '--not', '--remotes', ...known]),
      10,
    )
    return Number.isNaN(count) ? null : count
  } catch {
    return null
  }
}

/** Cargo commands that compile nothing, so they need no build lock. */
const UNLOCKED = new Set(['fmt', 'metadata', 'tree', 'help'])
const INFORMATION = new Set(['--help', '-h', '--version', '-V'])

/** Whether `cargo <args>` compiles. What follows `--` belongs to the started program. */
export function compiles(args: string[]): boolean {
  const end = args.indexOf('--')
  let own = end === -1 ? args : args.slice(0, end)
  // `cargo run` hands its trailing arguments to the program even without `--`.
  if (own[0] === 'run' || own[0] === 'r') own = own.slice(0, 2)
  return !UNLOCKED.has(own[0] ?? '') && !own.some((a) => INFORMATION.has(a))
}
