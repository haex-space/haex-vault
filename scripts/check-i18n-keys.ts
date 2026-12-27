// Part of `pnpm check:templates`: every literal `t('a.b.c')` key in src/ exists in both locales, so
// no window shows a raw key.
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'

const src = fileURLToPath(new URL('../src', import.meta.url))
const KEY = /(?<![\w.])\$?te?\(\s*'([\w-]+(?:\.[\w-]+)+)'/g

function usedKeys(): Map<string, string> {
  const used = new Map<string, string>()
  for (const file of readdirSync(src, { recursive: true, encoding: 'utf8' })) {
    if (!/\.(ts|vue)$/.test(file)) continue
    for (const match of readFileSync(join(src, file), 'utf8').matchAll(KEY))
      used.set(match[1]!, file)
  }
  return used
}

for (const locale of ['en', 'de']) {
  test(`every literal key is in ${locale}.json`, () => {
    const messages: unknown = JSON.parse(
      readFileSync(join(src, `i18n/locales/${locale}.json`), 'utf8'),
    )
    const has = (key: string) =>
      key
        .split('.')
        .reduce<unknown>(
          (node, part) => (node as Record<string, unknown> | undefined)?.[part],
          messages,
        ) !== undefined
    const missing = [...usedKeys()]
      .filter(([key]) => !has(key))
      .map(([key, file]) => `${key} (${file})`)
    assert.deepEqual(missing, [])
  })
}
