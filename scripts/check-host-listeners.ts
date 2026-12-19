// Keeps the host's own TCP listeners in one place (spec 123 FR-015, research R12): the `web`
// permission refuses a request to a port the host itself listens on, which only works while every
// listener is bound through `host_listeners::bind_tcp` / `bind_std`. A listener bound anywhere
// else is a door the check cannot see.
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

import { directBinds, mayBindDirectly } from './lib/hostListeners.ts'

const SOURCE_ROOT = fileURLToPath(new URL('../src-tauri/src', import.meta.url))

function rustFiles(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name)
    if (entry.isDirectory()) return rustFiles(path)
    return entry.name.endsWith('.rs') ? [path] : []
  })
}

test('every listener of the host is bound through host_listeners', () => {
  const offenders: string[] = []
  for (const file of rustFiles(SOURCE_ROOT)) {
    const path = relative(SOURCE_ROOT, file)
    if (mayBindDirectly(path)) continue
    for (const line of directBinds(readFileSync(file, 'utf8'))) {
      offenders.push(`${path}:${line}`)
    }
  }
  assert.deepEqual(
    offenders,
    [],
    `bind listeners through crate::host_listeners::bind_tcp / bind_std, so the web permission knows the port: ${offenders.join(', ')}`,
  )
})

test('the check finds a direct bind in every path form', () => {
  assert.deepEqual(
    directBinds('let l = TcpListener::bind("127.0.0.1:0").await?;'),
    [1],
  )
  assert.deepEqual(
    directBinds('a\nlet l = tokio::net::TcpListener::bind(addr).await?;'),
    [2],
  )
  assert.deepEqual(
    directBinds('let l = std::net::TcpListener::bind(addr)?;'),
    [1],
  )
  assert.deepEqual(directBinds('let l = TcpListener :: bind (addr)?;'), [1])
})

test('the check finds a bind that rustfmt split over lines', () => {
  assert.deepEqual(
    directBinds('a\nlet l = TcpListener::\n    bind(addr)?;'),
    [2],
  )
  assert.deepEqual(
    directBinds('a\nlet l = TcpListener\n    ::bind(addr)?;'),
    [2],
  )
})

test('the check lets the wrappers and comments through', () => {
  assert.deepEqual(directBinds('let l = bind_tcp(addr).await?;'), [])
  assert.deepEqual(directBinds('let l = host_listeners::bind_std(addr)?;'), [])
  assert.deepEqual(directBinds('// TcpListener::bind(addr) is wrapped'), [])
  assert.deepEqual(directBinds('/*\nTcpListener::bind(addr)\n*/'), [])
  assert.deepEqual(directBinds('/* a /* TcpListener::bind(a) */ b */'), [])
  assert.deepEqual(directBinds('/// `TcpListener::bind(addr)`\nfn f() {}'), [])
  assert.deepEqual(directBinds('let s = "TcpListener::bind(a)";'), [])
  assert.deepEqual(directBinds('let s = r#"TcpListener::bind(a)"#;'), [])
  assert.deepEqual(directBinds("let q = '\"'; TcpListener::bind(a)"), [1])
  assert.deepEqual(directBinds('/* x */\nTcpListener::bind(a)'), [2])
  assert.deepEqual(
    directBinds('let url = "http://x"; TcpListener::bind(a)'),
    [1],
    'a // inside a string is no comment',
  )
})

test('only the wrapper module and test helpers may bind directly', () => {
  assert.equal(mayBindDirectly('host_listeners.rs'), true)
  assert.equal(mayBindDirectly('chat/peer/files/test_server.rs'), true)
  assert.equal(mayBindDirectly('models/download_tests.rs'), true)
  assert.equal(mayBindDirectly('file_sync/test_support.rs'), true)
  assert.equal(mayBindDirectly('extensions/fake_desktop.rs'), true)
  assert.equal(mayBindDirectly('browser_bridge/server.rs'), false)
  assert.equal(mayBindDirectly('mcp_server/http.rs'), false)
})
