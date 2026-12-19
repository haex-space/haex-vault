// Run with `pnpm check:files`. Issue #1336 (UI-10), `DESIGN.md`: the zoom of an image in the
// viewer is reachable by keyboard too, not only by a mouse click.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

test('the zoom of an image is a control a keyboard reaches and toggles', () => {
  const content = readFileSync('src/components/files/ViewerContent.vue', 'utf8')
  const image = content.slice(content.indexOf('<img'))
  assert.match(image, /tabindex="0"/)
  assert.match(image, /role="button"/)
  assert.match(image, /:aria-pressed="zoomed"/)
  assert.match(image, /@keydown\.enter\.prevent="toggleZoom"/)
  assert.match(image, /@keydown\.space\.prevent="toggleZoom"/)
})
