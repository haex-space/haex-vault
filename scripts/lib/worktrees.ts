// Helpers of `node scripts/worktrees.ts` (tested by `pnpm check:worktrees`).
//
// Why this exists: a worktree that gets its own reflinked `src-tauri/target` looks free on btrfs, but
// every build in it forks gigabytes of `deps` and `incremental`, and the disk filled up twice in one
// day. Reviews and test runs share ONE target without incremental builds instead, and worktrees whose
// pull request is merged or closed are listed (and on request removed) so their targets go with them.
import { dirname, join } from 'node:path'

/** The target directory reviews and test runs of every worktree share. */
export function sharedTargetDir(gitCommonDir: string): string {
  return join(dirname(gitCommonDir), '.worktrees', '.targets', 'shared')
}

/**
 * The environment `cargo` runs in for a review or a test run: one shared target, no incremental
 * cache, and the system AWS-LC kept out of the link (`aws-lc-sys` would pick it up and fail).
 * A `CARGO_TARGET_DIR` the caller already set stays.
 */
export function cargoEnvironment(
  base: NodeJS.ProcessEnv,
  gitCommonDir: string,
): NodeJS.ProcessEnv {
  return {
    ...base,
    CARGO_TARGET_DIR: base.CARGO_TARGET_DIR || sharedTargetDir(gitCommonDir),
    CARGO_INCREMENTAL: '0',
    AWS_LC_SYS_USE_SYSTEM: '0',
  }
}

export interface PullRequestRef {
  number: number
  state: string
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
  if (facts.busy === null) {
    return { remove: false, reason: 'cannot tell whether a process uses it' }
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
  const numbers = facts.pullRequests.map((pr) => `#${pr.number}`).join(' ')
  return { remove: true, reason: `merged or closed: ${numbers}` }
}

/** The worktrees of `git worktree list --porcelain`, the main checkout (first block) left out. */
export function parseWorktreeList(
  porcelain: string,
): { path: string; branch: string | null; head: string }[] {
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
      }
    })
    .filter((worktree) => worktree.path !== '')
}
