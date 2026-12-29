// The one build lock of this machine: whoever compiles into the shared cargo target holds it. Waiters
// line up with tickets and take it in the order they came; `flock` alone lets a late one overtake and
// one run waited over four hours. The lock itself stays a `flock` on the same file, so a script that
// still calls `flock` is kept out too, and a killed holder frees it. Running tests does not need it.
import { spawn, spawnSync } from 'node:child_process'
import {
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from 'node:fs'
import { join } from 'node:path'

export const BUILD_LOCK = '/tmp/haex-cargo.lock'

export interface BuildLock {
  release(): Promise<void>
}

interface Options {
  path?: string
  pollMs?: number
  print?: (line: string) => void
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0)
    return true
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === 'EPERM'
  }
}

/** The tickets of living processes, first come first; a dead one's ticket is removed. */
export function waiting(queue: string): string[] {
  return readdirSync(queue)
    .sort()
    .filter((ticket) => {
      if (alive(Number(ticket.split('-')[1]))) return true
      rmSync(join(queue, ticket), { force: true })
      return false
    })
}

let issued = 0

export async function acquireBuildLock(
  label: string,
  options: Options = {},
): Promise<BuildLock> {
  const path = options.path ?? BUILD_LOCK
  const print = options.print ?? ((line: string) => console.error(line))
  if (spawnSync('flock', ['--version']).error) {
    print('no flock here: building without the build lock')
    return { release: async () => {} }
  }
  const queue = `${path}.queue`
  mkdirSync(queue, { recursive: true })
  const stamp = String(Date.now()).padStart(15, '0')
  const ticket = `${stamp}-${process.pid}-${String(issued++).padStart(4, '0')}`
  writeFileSync(join(queue, ticket), label)
  try {
    let told = -1
    for (;;) {
      const ahead = waiting(queue).indexOf(ticket)
      if (ahead <= 0) break
      if (ahead !== told) {
        const first = waiting(queue)[0] as string
        print(
          `build lock: ${ahead} ahead, first: ${readFileSync(join(queue, first), 'utf8')}`,
        )
        told = ahead
      }
      await new Promise((done) => setTimeout(done, options.pollMs ?? 2000))
    }
    // The holder keeps the lock until its input closes, so it also ends with this process.
    const holder = spawn(
      'flock',
      [path, 'sh', '-c', 'echo locked; exec cat >/dev/null'],
      { stdio: ['pipe', 'pipe', 'inherit'] },
    )
    const ended = new Promise<void>((done) =>
      holder.once('close', () => done()),
    )
    await new Promise<void>((done, fail) => {
      holder.stdout.once('data', () => done())
      holder.once('error', fail)
      holder.once('close', (code) =>
        fail(new Error(`flock ${path} ended with ${code}`)),
      )
    })
    return {
      async release() {
        holder.stdin.end()
        await ended
      },
    }
  } finally {
    rmSync(join(queue, ticket), { force: true })
  }
}

/**
 * Cargo keeps a path crate of another worktree in the shared target as fresh, and the build then fails
 * on items this worktree does have. A new modification time makes it compile this worktree's files.
 */
export function refreshPathCrates(repoRoot: string): void {
  const now = new Date()
  for (const folder of ['plugins', 'crates']) {
    const root = join(repoRoot, 'src-tauri', folder)
    let files: string[]
    try {
      files = readdirSync(root, { recursive: true, encoding: 'utf8' })
    } catch {
      continue
    }
    for (const file of files) {
      if (file.endsWith('.rs') && !file.split('/').includes('target'))
        utimesSync(join(root, file), now, now)
    }
  }
}
