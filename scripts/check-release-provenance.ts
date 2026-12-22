// `pnpm check:release-workflows` (issue #1336, SEC-12): every published release file gets a build
// provenance attestation, made in the job that holds the final files, before the release becomes
// visible. Only that job may request an OIDC token and write attestations.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { workflowJobs } from './lib/workflowJobs.ts'

const workflow = readFileSync('.github/workflows/release.yml', 'utf8')
const jobs = [...workflowJobs(workflow)]
const attestPermissions = /id-token:\s*write|attestations:\s*write/

test('the publish job attests every file before it makes the release visible', () => {
  const publishers = jobs.filter(([, text]) =>
    text.includes('gh release upload'),
  )
  assert.equal(publishers.length, 1)
  const [, text] = publishers[0]!
  const attest = text.search(
    /uses: actions\/attest-build-provenance@[0-9a-f]{40}\b/,
  )
  assert.ok(attest >= 0, 'no attest-build-provenance step pinned by SHA')
  assert.match(text.slice(attest), /subject-path: files\/\*/)
  assert.ok(attest < text.indexOf('--draft=false'), 'attested after publishing')
  assert.match(text, /id-token:\s*write/)
  assert.match(text, /attestations:\s*write/)
})

test('no other job and not the workflow may attest', () => {
  assert.doesNotMatch(
    workflow.slice(0, workflow.search(/^jobs:/m)),
    attestPermissions,
  )
  for (const [name, text] of jobs) {
    if (!text.includes('gh release upload')) {
      assert.doesNotMatch(text, attestPermissions, name)
    }
  }
})
