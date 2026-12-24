// `pnpm check:release-workflows` (spec 124, FR-011 to FR-014): a release reaches users only after the
// install tests passed. `publish` makes a prerelease, which no install method serves, and only
// `promote`, after the candidate tests, makes it the latest release.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { workflowJobs } from './lib/workflowJobs.ts'

const jobs = workflowJobs(readFileSync('.github/workflows/release.yml', 'utf8'))

function job(name: string): string {
  const text = jobs.get(name)
  assert.ok(text, `release.yml has no job ${name}`)
  // Comments explain commands, they do not run them.
  return text.replace(/^\s*#.*$/gm, '')
}

function needs(name: string): string[] {
  const list = job(name).match(/^ {4}needs: \[?([^\]\n]+)\]?$/m)
  assert.ok(list, `${name} needs no other job`)
  return list[1]!.split(',').map((entry) => entry.trim())
}

test('the gate runs in order: publish, candidate tests, promote, published tests', () => {
  for (const build of ['ci', 'probes', 'desktop', 'android']) {
    assert.ok(needs('publish').includes(build), `publish skips ${build}`)
  }
  assert.ok(needs('candidate-tests').includes('publish'))
  assert.ok(needs('promote').includes('candidate-tests'))
  assert.ok(needs('published-tests').includes('promote'))
  assert.match(
    job('candidate-tests'),
    /install-tests\.yml[\s\S]*part: candidate\n/,
  )
  assert.match(
    job('published-tests'),
    /install-tests\.yml[\s\S]*part: published\n/,
  )
})

test('no job of the gate runs after a failure or hides one', () => {
  for (const name of [
    'publish',
    'candidate-tests',
    'promote',
    'published-tests',
  ]) {
    assert.doesNotMatch(job(name), /^\s+if:|continue-on-error/m, name)
  }
})

test('only promote makes a release the latest one', () => {
  for (const command of ['create', 'edit']) {
    const calls = job('publish').match(
      new RegExp(`gh release ${command} [^\\n]*`, 'g'),
    )
    assert.ok(calls, `publish has no gh release ${command}`)
    for (const call of calls) assert.match(call, /--prerelease( |$)/, call)
  }
  for (const name of jobs.keys()) {
    const promotes = /--prerelease=false|--latest/.test(job(name))
    assert.equal(promotes, name === 'promote', name)
  }
})

test('promote refuses a tag older than the latest release', () => {
  const text = job('promote')
  const check = text.indexOf('if [ "$newest" != "$TAG" ]')
  assert.ok(check >= 0, 'no check for a newer release')
  assert.ok(check < text.indexOf('gh release edit'))
  // One group for all tags, or two of them pass the check at the same time.
  assert.match(text, /^ {6}group: promote-release$/m)
  assert.match(text, /^ {6}cancel-in-progress: false$/m)
})

test('the update test starts from a release users have, never a prerelease', () => {
  const tests = readFileSync('.github/workflows/install-tests.yml', 'utf8')
  const lists = tests.match(/gh release list [^\n]*/g)
  assert.ok(lists, 'install-tests.yml lists no releases')
  for (const list of lists) assert.match(list, /--exclude-pre-releases/, list)
})

test('publish refuses a tag that is already published before it touches the files', () => {
  const text = job('publish')
  const check = text.indexOf('(.draft | not)')
  assert.ok(check >= 0, 'no check for a published release')
  assert.ok(check < text.indexOf('gh release upload'))
})

test('the tap token is checked before any build and held by no build', () => {
  const holders = [...jobs.keys()].filter((name) =>
    job(name).includes('secrets.HOMEBREW_TAP_DISPATCH_TOKEN'),
  )
  assert.deepEqual(holders, ['guard', 'promote'])
  for (const build of [
    'ci',
    'probes',
    'desktop',
    'android',
    'llamacpp',
    'models',
  ]) {
    assert.ok(
      needs(build).includes('guard'),
      `${build} does not wait for guard`,
    )
  }
})

test('the release carries the install commands it was tested with', () => {
  assert.match(job('publish'), /cp packaging\/install-methods\.json files\//)
})
