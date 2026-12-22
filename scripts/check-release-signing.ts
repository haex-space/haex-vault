// `pnpm check:release-workflows` (issue #1336, SEC-12): the Android signing key never shares a
// runner with the release build. The build runs every crate build script, Gradle plugin and npm
// package, so the job that builds holds no secret, and the job that holds the key checks out and
// runs no code of the project.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { workflowJobs } from './lib/workflowJobs.ts'

const jobs = [
  ...workflowJobs(
    readFileSync('.github/workflows/android-release.yml', 'utf8'),
  ),
]

test('the job that builds the APKs holds no secret', () => {
  const builds = jobs.filter(([, text]) => text.includes('tauri android build'))
  assert.equal(builds.length, 1)
  for (const [name, text] of builds) {
    assert.doesNotMatch(text, /\$\{\{\s*secrets\./, name)
  }
})

test('the job that holds the signing key runs no code of the project', () => {
  const signers = jobs.filter(
    ([, text]) =>
      text.includes('secrets.ANDROID_KEY_BASE64') &&
      text.includes('base64 --decode'),
  )
  assert.equal(signers.length, 1)
  for (const [name, text] of signers) {
    assert.doesNotMatch(
      text,
      /actions\/checkout|\bpnpm\b|gradle|\bcargo\b|\bnode\b/,
      name,
    )
  }
})
