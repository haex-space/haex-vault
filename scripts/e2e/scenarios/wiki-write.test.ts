import assert from 'node:assert/strict'

import { reveal } from '../lib/appearance.ts'
import { typeChecked } from '../lib/fields.ts'
import { createAndUnlock } from '../lib/flows.ts'
import { scenario } from '../lib/scenario.ts'
import { openWiki, textOf } from '../lib/wiki.ts'

// Spec 133, US2 and US3: the wiki without a model. A page is created with its wiki, its text links a page
// that does not exist, which is created from the link; a refused text and a left editor lose
// nothing; the first version is read in the history and restored; a tag lists the one of two pages
// that carries it, and the graph links both and opens one. That one is renamed, and the link with its
// earlier title still opens it; it goes to the trash and is restored from there.
scenario('wiki-write', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-wiki' })
  await openWiki(instance)
  await instance.waitForDisplayed('wiki-empty')

  const save = async () => {
    await reveal(instance, 'wiki-editor-save')
    await instance.click('wiki-editor-save')
  }
  const edit = async (text: string) => {
    await instance.click('wiki-edit')
    await instance.waitForDisplayed('wiki-editor-text')
    await instance.type('wiki-editor-text', text)
  }

  await instance.click('wiki-empty-add')
  await instance.type('wiki-new-title', 'Pendel')
  await instance.type('wiki-new-wiki-name', 'Physik')
  await instance.click('wiki-new-create')
  await instance.waitForDisplayed('wiki-editor-text')
  await instance.type('wiki-editor-text', 'Es hängt an einem [[Faden]].')
  await save()
  await instance.waitForDisplayed('wiki-text')
  assert.ok((await textOf(instance, 'wiki-text')).includes('hängt an einem'))
  ctx.step('a page with its first text')

  await instance.click('[data-wiki-missing="Faden"]')
  await instance.waitForDisplayed('wiki-new-title')
  await instance.click('wiki-new-create')
  await instance.waitForDisplayed('wiki-editor-text')
  await instance.click('wiki-editor-discard')
  await instance.waitForDisplayed('wiki-backlink')
  await instance.click('wiki-backlink')
  await instance.waitForDisplayed('[data-wiki-page]')
  ctx.step('the page is created from its link, and links back')

  await edit(' <b>Neu</b>')
  await save()
  await ctx.waitFor('the reason of the refusal', async () =>
    (await textOf(instance, 'wiki-editor')).includes('HTML'),
  )
  await instance.click('wiki-home')
  await instance.waitForDisplayed('wiki-page-row')
  await instance.exec(
    `[...document.querySelectorAll('[data-testid="wiki-page-link"]')]
       .find((row) => row.innerText.includes('Pendel')).click()`,
  )
  await instance.waitForDisplayed('wiki-unsaved')
  await instance.click('wiki-edit')
  await instance.waitForDisplayed('wiki-editor-text')
  const kept = await instance.exec<string>(
    `return document.querySelector('[data-testid="wiki-editor"] textarea').value`,
  )
  assert.ok(kept.includes('<b>Neu</b>'), kept)
  await instance.click('wiki-editor-discard')
  ctx.step('a refused text is still there after leaving')

  await edit(' Mehr Text.')
  await save()
  await ctx.waitFor('the second version', async () =>
    (await textOf(instance, 'wiki-text')).includes('Mehr Text.'),
  )
  await instance.click('wiki-history-open')
  await instance.waitForDisplayed('wiki-version-row')
  await instance.exec(
    `[...document.querySelectorAll('[data-testid="wiki-version-show"]')].at(-1).click()`,
  )
  await instance.waitForDisplayed('wiki-version-restore')
  await instance.click('wiki-version-restore')
  await ctx.waitFor('the first text on the page again', async () => {
    const text = await textOf(instance, 'wiki-text')
    return text.includes('hängt an einem') && !text.includes('Mehr Text.')
  })
  ctx.step('the first version is restored')

  await edit(' Es gehört zur #Mechanik.')
  await save()
  await instance.waitForDisplayed('wiki-page-tag')
  await instance.click('wiki-home')
  // Counted by row: WebKit puts more line breaks into the text of a row than Chromium.
  await ctx.waitFor('both pages on the start page', () =>
    instance.exec<boolean>(
      `return document.querySelectorAll('[data-testid="wiki-page-row"]').length === 2`,
    ),
  )
  await instance.click('wiki-labels-tag')
  await instance.click('wiki-label')
  await instance.waitForDisplayed('wiki-page-hit')
  assert.equal((await textOf(instance, 'wiki-label-shown')).trim(), '#mechanik')
  assert.equal((await textOf(instance, 'wiki-page-hit')).trim(), 'Pendel')
  ctx.step('the tag lists exactly the page that carries it')

  await instance.click('wiki-graph-open')
  await instance.waitForDisplayed('wiki-graph-frame')
  await ctx.waitFor('both pages and their link', () =>
    instance.exec<boolean>(
      `const count = (hook) => document.querySelectorAll('[data-testid="' + hook + '"]').length
       return count('wiki-graph-point') === 2 && count('wiki-graph-line') === 1`,
    ),
  )
  // At its place, once it stands still: WebKit's driver clicks no group of an SVG.
  let point = { x: 0, y: 0 }
  await ctx.waitFor('the point to stand still', async () => {
    const before = point
    point = await instance.exec<{ x: number; y: number }>(
      `const r = document
         .querySelector('[data-testid="wiki-graph-point"][aria-label="Faden"] circle')
         .getBoundingClientRect()
       return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) }`,
    )
    return point.x === before.x && point.y === before.y
  })
  await instance.clickAt(point.x, point.y)
  await instance.waitForDisplayed('wiki-page')
  // By its heading: the text of the other page names this one too.
  const titled = (title: string) =>
    ctx.waitFor(`the page "${title}"`, () =>
      instance.exec<boolean>(
        `return document.querySelector('[data-testid="wiki-page"] h1')?.innerText.trim() === '${title}'`,
      ),
    )
  await titled('Faden')
  ctx.step('the graph links both pages and opens one')

  await instance.click('wiki-page-menu')
  await instance.click('wiki-page-rename')
  await instance.waitForDisplayed('wiki-rename-title')
  await typeChecked(instance, 'wiki-rename-title', 'Faden aus Stahl')
  await instance.click('wiki-rename-confirm')
  await titled('Faden aus Stahl')
  await instance.click('wiki-backlink')
  await titled('Pendel')
  assert.ok((await textOf(instance, 'wiki-text')).includes('einem Faden.'))
  await instance.click('[data-wiki-page]')
  await titled('Faden aus Stahl')
  ctx.step('the link with the earlier title opens the renamed page')

  const pages = (count: number) =>
    ctx.waitFor(`${count} pages on the start page`, () =>
      instance.exec<boolean>(
        `return document.querySelectorAll('[data-testid="wiki-page-row"]').length === ${count}`,
      ),
    )
  await instance.click('wiki-page-menu')
  await instance.click('wiki-page-trash')
  await instance.click('wiki-trash-confirm')
  await instance.waitForDisplayed('wiki-trashed')
  await instance.click('wiki-home')
  await pages(1)
  await instance.click('wiki-trash-open')
  await instance.waitForDisplayed('wiki-trash-row')
  assert.ok(
    (await textOf(instance, 'wiki-trash-row')).includes('Faden aus Stahl'),
  )
  await instance.click('wiki-restore')
  await instance.waitForDisplayed('wiki-trash-empty')
  await instance.click('wiki-home')
  await pages(2)
  ctx.step('a page goes to the trash and comes back')
})
