import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock } from '../lib/flows.ts'
import type { FlowInstance } from '../lib/flows.ts'
import { deviceFiles } from '../lib/extension-files.ts'
import { clickHeaderControl, clickHeaderMenuItem } from '../lib/header.ts'
import { createEntry, createPass } from '../lib/passwords.ts'
import {
  boxOverflow,
  horizontalOverflow,
  overflowCulprits,
} from '../lib/passwords-overflow.ts'
import { selectTab } from '../lib/passwords-tabs.ts'
import { trainPass } from '../lib/pkpass.ts'
import { resizeAppWindow } from '../lib/settings.ts'
import { openWallet } from '../lib/wallet.ts'

const APP = 'system.wallet'

/** Puts a file on the import queue of Wallet, as the file dialog does. */
async function queueFile(instance: FlowInstance, path: string): Promise<void> {
  await instance.exec(
    `const store = document.querySelector('#__nuxt')?.__vue_app__?.config.globalProperties.$pinia?._s.get('walletImport')
     store.enqueue([arguments[0]])`,
    [path],
  )
}

// Spec 092, SC-010 and FR-043: at 360 px no view or dialog of Wallet scrolls sideways: the list, a
// pass with a long title and several codes and a link to a parent, each tab, the full-screen code,
// the editor, the import dialog and the capture dialog; and the controls stay reachable.
scenario('wallet-narrow-window', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-wallet-narrow' })
  const account = await createEntry(instance, { title: 'Train account' })
  const long =
    'A rather long title of a ticket that has to fit a narrow window without scrolling'
  const ticket = await createPass(instance, {
    title: long,
    url: 'https://tickets.example.invalid/a/very/long/address/of/the/provider',
    start: { at: '2030-11-14T20:00:00+00:00', zone: 'Europe/London' },
    expiresAt: '2030-11-15',
    parentId: account,
    codes: [
      {
        format: 'qr',
        value: 'SECRET-MARKER-NARROW-1',
        label: 'Outbound journey',
      },
      { format: 'code128', value: 'SECRET-MARKER-NARROW-2' },
      {
        format: 'pdf417',
        value: 'SECRET-MARKER-NARROW-3',
        label: 'Seat reservation',
      },
    ],
    keyValues: [{ key: 'Seat', value: '14C in coach 7, window side' }],
    tagNames: ['Ticket', 'a-tag-with-a-long-name-for-the-narrow-window'],
  })
  await createPass(instance, { title: 'Return trip', parentId: ticket })
  await openWallet(instance)
  await resizeAppWindow(instance, APP, 360)
  const overflow = () => horizontalOverflow(instance, '[data-wallet-app]')
  // A resize returns before the header has laid itself out again, so a measure made at once can
  // read the wide row; it has to hold still for a moment, and what remains is a real overflow.
  const fits = async (what: string) => {
    const end = Date.now() + 5000
    while ((await overflow()) > 1) {
      if (Date.now() > end) {
        const culprits = await overflowCulprits(instance, '[data-wallet-app]')
        assert.fail(
          `${what} scrolls sideways at 360 px: ${culprits.join(' | ')}`,
        )
      }
      await new Promise((resolve) => setTimeout(resolve, 200))
    }
  }

  await instance.waitForDisplayed(`wallet-pass-${ticket}`)
  await fits('the list')
  ctx.step('list fits')

  // The import and capture controls are in the header of the list only.
  const files = deviceFiles('e2e-wallet-narrow-')
  try {
    files.write('train.pkpass', trainPass('N-1', 'SECRET-MARKER-NARROW-IMPORT'))
    await queueFile(instance, files.path('train.pkpass'))
    await instance.waitForDisplayed('wallet-import-form')
    assert.ok(
      (await boxOverflow(instance, 'wallet-import-dialog')) <= 1,
      'the import dialog scrolls sideways at 360 px',
    )
    await instance.click('wallet-import-skip')
    await ctx.waitFor(
      'the import dialog to close',
      async () =>
        await instance.exec<boolean>(
          `return document.querySelector('[data-testid="wallet-import-dialog"]') === null`,
        ),
    )
  } finally {
    files.remove()
  }
  ctx.step('import dialog fits')

  await clickHeaderMenuItem(instance, 'wallet-add', 'wallet-add-capture')
  await instance.waitForDisplayed('wallet-capture-dialog')
  assert.ok(
    (await boxOverflow(instance, 'wallet-capture-dialog')) <= 1,
    'the capture dialog scrolls sideways at 360 px',
  )
  await instance.exec<boolean>(
    `(document.activeElement ?? document).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', keyCode: 27, bubbles: true }))
     return true`,
  )
  await ctx.waitFor(
    'the capture dialog to close',
    async () =>
      await instance.exec<boolean>(
        `return document.querySelector('[data-testid="wallet-capture-dialog"]') === null`,
      ),
  )
  ctx.step('capture dialog fits')

  // Spec 100, US3: the tag manager opens from Wallet's header, also when its button sits in the
  // overflow panel, and fits the width.
  await clickHeaderControl(instance, 'wallet-tags')
  await instance.waitForDisplayed('passwords-tag-picker')
  const tagDialogOverflow = await instance.exec<number>(
    `const box = document.querySelector('[data-testid="passwords-tag-picker"]')?.closest('[role="dialog"]')
     return box ? box.scrollWidth - box.clientWidth : -1`,
  )
  assert.ok(
    tagDialogOverflow >= 0 && tagDialogOverflow <= 1,
    `the tag manager scrolls sideways by ${tagDialogOverflow} px at 360 px (-1: no dialog around the picker)`,
  )
  await instance.exec<boolean>(
    `(document.activeElement ?? document).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', keyCode: 27, bubbles: true }))
     return true`,
  )
  await ctx.waitFor(
    'the tag manager to close',
    async () =>
      await instance.exec<boolean>(
        `return document.querySelector('[data-testid="passwords-tag-picker"]') === null`,
      ),
  )
  ctx.step('tag manager fits')

  await instance.click(`wallet-pass-${ticket}`)
  await instance.waitForDisplayed('wallet-code-0')
  await instance.waitForDisplayed('wallet-start')
  await fits('the pass (Details)')
  await selectTab(instance, 'extra')
  await fits('the pass (Extra)')
  await selectTab(instance, 'history')
  await fits('the pass (History)')
  await selectTab(instance, 'details')
  ctx.step('pass tabs fit')

  // The full-screen code is drawn in the window; it never scrolls sideways either.
  await instance.click('wallet-show-large-0')
  await instance.waitForDisplayed('wallet-large')
  assert.ok(
    (await boxOverflow(instance, 'wallet-large')) <= 1,
    'the large code scrolls sideways at 360 px',
  )
  await instance.click('wallet-large-close')
  ctx.step('large code fits')

  await instance.click('wallet-edit')
  await instance.waitForDisplayed('passwords-editor')
  await fits('the editor')
  await instance.click('passwords-editor-cancel')
  await instance.waitForDisplayed('wallet-edit')
  ctx.step('editor fits')
})
