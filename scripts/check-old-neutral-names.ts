// Run with `node --test scripts/check-old-neutral-names.ts` (part of `pnpm check:design`). Spec 116, FR-011,
// contracts/old-names-check.md: after the move to the layer's names (spec 115) the classes `bg-accent`,
// `text-accent-foreground` and `sidebar-accent` mean nothing and paint nothing. The layer's design check
// reports them only in its migration mode, which also reports the brand `secondary`, so the host runs this
// small check instead: it names the three old names in `src/` with file and line and never the brand roles.
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'
import { findOldNeutralNames } from './old-neutral-names.ts'

const texts = (source: string) => findOldNeutralNames(source).map((f) => f.text)

test('the three old names are found with their variants', () => {
  assert.deepEqual(texts('<div class="bg-accent">'), ['bg-accent'])
  assert.deepEqual(texts('class="hover:bg-accent"'), ['bg-accent'])
  assert.deepEqual(texts('class="dark:text-accent-foreground"'), [
    'text-accent-foreground',
  ])
  assert.deepEqual(texts('class="bg-sidebar-accent/50"'), ['bg-sidebar-accent'])
  assert.deepEqual(texts('class="data-[state=open]:bg-accent"'), ['bg-accent'])
  assert.deepEqual(texts('class="ring-sidebar-accent-foreground"'), [
    'ring-sidebar-accent-foreground',
  ])
  assert.deepEqual(texts('color: var(--accent);'), ['var(--accent)'])
  assert.deepEqual(texts('color: var(--sidebar-accent, red);'), [
    'var(--sidebar-accent,',
  ])
  assert.deepEqual(texts('@apply bg-accent text-accent-foreground'), [
    'bg-accent',
    'text-accent-foreground',
  ])
})

test('the brand roles and the neutral names are never found', () => {
  for (const ok of [
    'class="from-primary to-secondary"',
    'class="bg-secondary text-secondary-foreground"',
    'class="bg-tertiary"',
    'class="bg-muted hover:bg-hover"',
    'class="bg-sidebar-hover"',
    'const accentColor = 1',
    'data-accent="1"',
    'a sentence about the accent colour',
    'class="bg-accented"',
    'var(--primary)',
    'var(--hover)',
  ]) {
    assert.deepEqual(texts(ok), [], ok)
  }
})

test('a finding names its line', () => {
  assert.deepEqual(findOldNeutralNames('a\nb\n<i class="bg-accent">'), [
    { line: 3, text: 'bg-accent' },
  ])
})

test('src/ holds no old neutral name', () => {
  const files = (readdirSync('src', { recursive: true }) as string[])
    .filter((path) => /\.(vue|ts|css)$/.test(path))
    .map((path) => join('src', path))
  assert.ok(files.length > 500, `scanned ${files.length} files`)
  const report = files.flatMap((file) =>
    findOldNeutralNames(readFileSync(file, 'utf8')).map(
      (f) =>
        `${file}:${f.line}  ${f.text}  (a neutral surface is muted or hover, sidebar-hover in the sidebar)`,
    ),
  )
  assert.deepEqual(report, [])
})
