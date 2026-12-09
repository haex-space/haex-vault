// An adb stand-in for the Android unit tests: records every call and answers from a table.
import type { AdbRunner } from './adb.ts'

/** An adb that records every call and answers from `answers` (by the joined argument list). */
export function fakeAdb(answers: Record<string, string | Error> = {}) {
  const calls: string[] = []
  const run: AdbRunner = (args) => {
    const line = args.join(' ')
    calls.push(line)
    for (const [prefix, answer] of Object.entries(answers)) {
      if (line.startsWith(prefix)) {
        if (answer instanceof Error) throw answer
        return Buffer.from(answer)
      }
    }
    return Buffer.from('')
  }
  return { calls, run }
}
