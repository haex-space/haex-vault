import assert from 'node:assert/strict'

import { unwrap, type FlowInstance } from './flows.ts'
import { typeInHeaderSearch } from './header.ts'
import type { ScenarioContext } from './scenario.ts'
import { resizeAppWindow } from './settings.ts'

type Contents = { name: string; pages: { id: string; title: string }[] }[]

/** Opens the wiki from the launcher and fits its window into the virtual screen. */
export async function openWiki(instance: FlowInstance): Promise<void> {
  await instance.click('open-launcher')
  await instance.click('[data-app-id="system.wiki"]')
  await instance.waitForDisplayed('wiki-search')
  await resizeAppWindow(instance, 'system.wiki', 900, 600)
  await instance.waitForDisplayed('wiki-sidebar')
}

export const textOf = (instance: FlowInstance, hook: string) =>
  instance.exec<string>(
    `return [...document.querySelectorAll('[data-testid="${hook}"]')]
       .map((element) => element.innerText).join('\\n')`,
  )

/**
 * Spec 133, US1: a page made in the chat is read in the app. Its text, written while the page is
 * open, shows without a reload; its mark leads to the claim with its quote; a link without a page
 * is told apart; the search finds the page.
 */
export async function readInWiki(
  ctx: ScenarioContext,
  instance: FlowInstance,
  expected: { page: string; claim: string; quote: string },
): Promise<void> {
  await openWiki(instance)
  await instance.click('wiki-page-link')
  await instance.waitForDisplayed('wiki-no-text')
  assert.ok((await textOf(instance, 'wiki-claims')).includes(expected.quote))
  ctx.step('the page shows its claims with their quotes')

  const wikis = unwrap<Contents>(
    'brain_wiki_contents',
    await instance.invoke('brain_wiki_contents'),
  )
  const page = wikis
    .flatMap((wiki) => wiki.pages)
    .find(({ title }) => title === expected.page)
  assert.ok(page, `${expected.page} is not in the wiki`)
  unwrap(
    'brain_wiki_save',
    await instance.invoke('brain_wiki_save', {
      id: page.id,
      text: `Das Pendel ist schwer. {{claim:${expected.claim}}} Siehe [[Faden]].`,
      reason: 'Erster Text',
      parent: null,
    }),
  )
  await instance.waitForDisplayed('[data-wiki-claim]')
  assert.ok((await textOf(instance, 'wiki-text')).includes('[1]'))
  assert.equal(
    await instance.exec<string>(
      `return document.querySelector('[data-wiki-missing]')?.dataset.wikiMissing ?? ''`,
    ),
    'Faden',
  )
  await instance.click('[data-wiki-claim]')
  await ctx.waitFor('the claim behind the mark to have the focus', () =>
    instance.exec<boolean>(
      `return document.activeElement?.dataset.claimCard === '${expected.claim}'`,
    ),
  )
  ctx.step('the text follows the change and its mark leads to the claim')

  await instance.click('wiki-home')
  await typeInHeaderSearch(instance, 'wiki-search', expected.page)
  await instance.waitForDisplayed('wiki-page-hit')
  assert.ok((await textOf(instance, 'wiki-page-hit')).includes(expected.page))
  ctx.step('the search finds the page')
}
