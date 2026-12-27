// The shells an application process started, read from the host's process table.
import { execFileSync } from 'node:child_process'

/** The process ids of the shells the process `pid` started itself. */
export function shellsOf(pid: number): number[] {
  return execFileSync('ps', ['-A', '-o', 'pid=,ppid=,comm='], {
    encoding: 'utf8',
    // The system's `ps` does not run with the libraries of the Nix dev shell.
    env: { ...process.env, LD_LIBRARY_PATH: undefined },
  })
    .split('\n')
    .map((line) => line.trim().split(/\s+/))
    .filter(
      ([, parent, name]) =>
        Number(parent) === pid && /(^|\/)\w*sh$/.test(name!),
    )
    .map(([child]) => Number(child))
}

export { pidAlive } from '../processes.ts'
