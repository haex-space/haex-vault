import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative, sep } from 'node:path'
import { test } from 'node:test'

// Spec 112 FR-007: every folder the app keeps beside the vault is resolved through
// `local_data::folders`, so no folder exists that the list of device-local data does not know.
// This check rejects a new direct call of a Tauri data-directory resolver anywhere else.

const SOURCE = 'src-tauri/src'
const RESOLVERS = /\b(app_cache_dir|app_local_data_dir|app_data_dir)\s*\(/

// The places that may call a resolver, and why.
const ALLOWED: Record<string, string> = {
  'local_data/folders.rs': 'resolves the cache folder for every LocalFolder',
  'instances/paths.rs':
    'the one resolver of <AppLocalData>, the root of the vaults and of the installation id',
  'platform_probe.rs': 'the probe writes and removes its own files, no storage',
  'files/picked.rs': 'lists the roots a picked path may lie in, no storage',
  'files/local/places.rs':
    'lists the roots the file browser denies, no storage',
  'message_history/commands.rs':
    'reads the Android home path only to scrub device-private paths from exported reports',
}

function* rustFiles(dir: string): Generator<string> {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name)
    if (entry.isDirectory()) yield* rustFiles(path)
    else if (entry.name.endsWith('.rs') && !entry.name.endsWith('_tests.rs'))
      yield path
  }
}

export function callsOfResolvers(source: string): number[] {
  const lines: number[] = []
  source.split('\n').forEach((line, index) => {
    const code = line.trim()
    if (code.startsWith('//')) return
    if (RESOLVERS.test(code)) lines.push(index + 1)
  })
  return lines
}

test('a resolver call outside the allowlist is found', () => {
  assert.deepEqual(
    callsOfResolvers(
      'let a = app.path().app_cache_dir();\n// app_data_dir()\n',
    ),
    [1],
  )
  assert.deepEqual(callsOfResolvers('let b = folder.in_cache(app);'), [])
})

test('only folders.rs and the documented places resolve a data directory', () => {
  const found: string[] = []
  for (const file of rustFiles(SOURCE)) {
    const name = relative(SOURCE, file).split(sep).join('/')
    if (name in ALLOWED) continue
    for (const line of callsOfResolvers(readFileSync(file, 'utf8'))) {
      found.push(`${name}:${line}`)
    }
  }
  assert.deepEqual(
    found,
    [],
    'Resolve the folder through local_data::folders::LocalFolder (spec 112), or add a reason to ALLOWED',
  )
})

test('every allowed place still exists and still calls a resolver', () => {
  for (const name of Object.keys(ALLOWED)) {
    const source = readFileSync(join(SOURCE, name), 'utf8')
    assert.ok(
      callsOfResolvers(source).length > 0,
      `${name} no longer calls a resolver: remove it from ALLOWED`,
    )
  }
})
