// What the tag manager scenarios do in the open manager (spec 100): reading test ids, texts and fields,
// choosing a tag from the dropdown, and reading and setting the tags of an item through the backend.
import assert from 'node:assert/strict'
import { unwrap } from './flows.ts'
import type { FlowInstance } from './flows.ts'
import { overview } from './passwords.ts'

/** A tag row of the old list: `passwords-tag-<uuid>`; the picker and the filter do not match. */
export const TAG_ROW = '^passwords-tag-[0-9a-f]{8}-[0-9a-f]{4}-'

/** The test ids on screen that match `pattern`. */
export const testIds = (instance: FlowInstance, pattern: string) =>
  instance.exec<string[]>(
    `const re = new RegExp(arguments[0])
     return [...document.querySelectorAll('[data-testid]')]
       .map((el) => el.getAttribute('data-testid') || '')
       .filter((id) => re.test(id))`,
    [pattern],
  )

/** The trimmed text of the element with the test id, `null` when it is not on screen. */
export const textOf = (instance: FlowInstance, hook: string) =>
  instance.exec<string | null>(
    `const el = document.querySelector('[data-testid="' + arguments[0] + '"]')
     return el ? (el.textContent || '').trim() : null`,
    [hook],
  )

/** The value of the field with the test id (or of the input inside it). */
export const valueOf = (instance: FlowInstance, hook: string) =>
  instance.exec<string | null>(
    `const host = document.querySelector('[data-testid="' + arguments[0] + '"]')
     const input = host && (host.matches('input, textarea') ? host : host.querySelector('input'))
     return input ? input.value : null`,
    [hook],
  )

/** Puts `text` into the field with the test id (or the input inside it), as typing would. */
export const setField = (instance: FlowInstance, hook: string, text: string) =>
  instance.exec<boolean>(
    `const host = document.querySelector('[data-testid="' + arguments[0] + '"]')
     const input = host.matches('input, textarea') ? host : host.querySelector('input')
     Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, arguments[1])
     input.dispatchEvent(new Event('input', { bubbles: true }))
     return true`,
    [hook, text],
  )

/** Closes the open dialog the way a user does: with Escape. */
export const pressEscape = (instance: FlowInstance) =>
  instance.exec<boolean>(
    `(document.activeElement ?? document).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', keyCode: 27, bubbles: true }))
     return true`,
  )

export const tagNamed = async (instance: FlowInstance, name: string) => {
  const tag = (await overview(instance)).tags.find((t) => t.name === name)
  assert.ok(tag, `no tag named "${name}" in the vault`)
  return tag
}

/** Chooses the tag with this name in the open manager and waits for its editor. */
export async function pick(
  instance: FlowInstance,
  name: string,
): Promise<string> {
  const tag = await tagNamed(instance, name)
  await instance.click('passwords-tag-picker')
  await instance.type('passwords-tag-picker-search', name)
  await instance.click(`passwords-tag-picker-${tag.id}`)
  await instance.waitForDisplayed(`passwords-tag-${tag.id}`)
  return tag.id
}

/** The usage badges of the editor as numbers. */
export async function usage(instance: FlowInstance) {
  return {
    login: await textOf(instance, 'passwords-tag-usage-login'),
    pass: await textOf(instance, 'passwords-tag-usage-pass'),
  }
}

/** The tag names an item carries, sorted, as the backend holds them. */
export async function tagNamesOf(instance: FlowInstance, itemId: string) {
  const header = (await overview(instance)).headers.find((h) => h.id === itemId)
  assert.ok(header, `no item ${itemId} in the vault`)
  return header.tags.map((tag) => tag.name).sort()
}

/** Tags an item (login or pass) through the command the selection bar uses. */
export async function tagItem(
  instance: FlowInstance,
  itemId: string,
  name: string,
) {
  unwrap(
    'passwords_set_tags',
    await instance.invoke('passwords_set_tags', {
      args: { itemIds: [itemId], add: [name], remove: [] },
    }),
  )
}
