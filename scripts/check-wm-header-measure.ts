// Part of `pnpm check:wm-state` (spec 090 FR-014): a header mounted in a hidden window measures
// again when the window shows, instead of keeping the zero widths it would read while hidden.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { setImmediate } from 'node:timers/promises'
import * as vue from 'vue'

import * as headerLayout from '../src/lib/wm/headerLayout.ts'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

test('a header of a hidden window is laid out only once it has a width', async () => {
  const width = vue.ref(0)
  const root = { offsetWidth: 0 }
  const ghost = { querySelector: () => null }
  const refs: Record<string, unknown> = {
    root: vue.shallowRef(root),
    ghost: vue.shallowRef(ghost),
    buttons: vue.shallowRef({ offsetWidth: 100 }),
  }
  const header = loadScriptSetup<{
    laidOut: vue.Ref<boolean>
    fixed: vue.Ref<{ windowButtons: number }>
  }>('src/components/wm/Header.vue', ['laidOut', 'fixed'], {
    props: { title: 'App', description: null },
    document: { activeElement: null },
    imports: {
      '~/lib/wm/headerLayout': headerLayout,
      '~/lib/wm/overlay': { WM_SEARCH_OPEN: Symbol() },
    },
    autoImports: {
      shallowRef: vue.shallowRef,
      nextTick: vue.nextTick,
      onScopeDispose: () => {},
      defineExpose: () => {},
      inject: (_key: unknown, fallback: unknown) => fallback,
      useTemplateRef: (name: string) => refs[name],
      useElementSize: () => ({ width }),
      useHeaderSearches: () => ({ describe: () => {} }),
    },
  })

  await header.mount()
  await setImmediate()
  assert.equal(header.laidOut.value, false)
  assert.equal(header.fixed.value.windowButtons, 0)

  root.offsetWidth = 600
  width.value = 600
  await setImmediate()
  assert.equal(header.laidOut.value, true)
  assert.equal(header.fixed.value.windowButtons, 100)
})
