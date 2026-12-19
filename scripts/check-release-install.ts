// `pnpm check:release-workflows` (issue #1336, SEC-12): the release builds install the npm
// packages without running their install scripts. The builds need none of them (esbuild, vue-demi
// and unrs-resolver work from their published files, the native packages come as prebuilt
// optional dependencies), and the root `postinstall` is done by the build itself (`nuxt generate`
// prepares Nuxt, the workflows fetch sherpa-onnx in a step of their own).
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

const releaseWorkflows = [
  '.github/workflows/android-release.yml',
  '.github/workflows/desktop-release.yml',
]

for (const path of releaseWorkflows) {
  test(`${path} installs the npm packages without their scripts`, () => {
    const installs = readFileSync(path, 'utf8')
      .split('\n')
      .filter((line) => /\brun:.*\bpnpm install\b/.test(line))
    assert.ok(installs.length > 0, 'no pnpm install')
    for (const line of installs) assert.match(line, /--ignore-scripts\b/)
  })
}
