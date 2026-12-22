// The fake dependencies of `runCli` the CLI tests share (cli.test.ts, cli-scenario.test.ts).
import { EventEmitter } from 'node:events'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { CliDeps } from '../cli.ts'
import type { ScenarioResult } from './scenario.ts'

export const FOUND = {
  'tauri-driver': '/t/tauri-driver',
  WebKitWebDriver: '/t/WebKitWebDriver',
  'xvfb-run': '/t/xvfb-run',
}

export function writeResults(runDir: string, names: string[]) {
  mkdirSync(join(runDir, 'results'), { recursive: true })
  for (const name of names) {
    const result: ScenarioResult = {
      name,
      status: 'passed',
      durationMs: 100,
      steps: [],
    }
    writeFileSync(
      join(runDir, 'results', `${name}.json`),
      JSON.stringify(result),
    )
  }
}

export function setup(overrides: Partial<CliDeps> = {}) {
  const root = mkdtempSync(join(tmpdir(), 'e2e-cli-'))
  const calls: string[] = []
  const lines: string[] = []
  const signals = new EventEmitter()
  const inputs: Parameters<CliDeps['runScenarios']>[0][] = []
  const deps: CliDeps = {
    repoRoot: '/repo',
    artifactsRoot: root,
    preflight: async () => {
      calls.push('preflight')
      return {
        ok: true,
        found: FOUND,
        tools: [{ name: 'tauri-driver', path: '/t/tauri-driver', ok: true }],
        versions: {},
        messages: [],
      }
    },
    scenarioNames: () => ['a', 'b', 'c'],
    scenarioNameProblems: () => [],
    newMarker: () => '1:2:abcd',
    newRunId: () => 'run-1',
    sweepOrphans: async () => {
      calls.push('sweep')
      return []
    },
    build: async () => void calls.push('build'),
    runScenarios: async (input) => {
      calls.push('scenarios')
      inputs.push(input)
      writeResults(input.runDir, input.names)
    },
    stopRun: async () => void calls.push('stopRun'),
    signals,
    print: (line) => void lines.push(line),
    ...overrides,
  }
  const cleanup = () => rmSync(root, { recursive: true, force: true })
  return { deps, calls, lines, signals, inputs, root, cleanup }
}
