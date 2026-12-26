// Sets a vendor's minimum version or blocks a range of versions in the shipped catalog; nothing is
// downloaded. `cargo test` checks the written file.
//
//   node scripts/cli-tools/set-policy.ts --vendor claude --minimum 2.1.355
//   node scripts/cli-tools/set-policy.ts --vendor claude --block 2.1.400..2.1.402 --reason "..."
import { spawnSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { parseArgs } from 'node:util'

import type { Catalog } from './lib/entry.ts'
import { setPolicy } from './lib/policy.ts'

const CATALOG = new URL(
  '../../src-tauri/src/cli_tools/catalog.json',
  import.meta.url,
)

const { values } = parseArgs({
  options: {
    vendor: { type: 'string' },
    minimum: { type: 'string' },
    block: { type: 'string' },
    reason: { type: 'string' },
  },
})
const [from, to = from] = (values.block ?? '').split('..')
if (!values.vendor || (!values.minimum && !from) || (from && !values.reason)) {
  console.error(
    'usage: set-policy.ts --vendor <id> [--minimum <x.y.z>] [--block <from>[..<to>] --reason <text>]',
  )
  process.exit(2)
}
const catalog = JSON.parse(readFileSync(CATALOG, 'utf8')) as Catalog
const next = setPolicy(catalog, values.vendor, {
  minimum: values.minimum,
  block: from ? { from, to: to!, reason: values.reason! } : undefined,
})
writeFileSync(CATALOG, `${JSON.stringify(next, null, 2)}\n`)
spawnSync('pnpm', ['exec', 'prettier', '--write', CATALOG.pathname], {
  stdio: 'inherit',
})
console.log(`${values.vendor}: update policy written`)
