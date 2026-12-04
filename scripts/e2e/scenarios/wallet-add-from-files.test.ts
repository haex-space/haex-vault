import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock } from '../lib/flows.ts'
import type { FlowInstance } from '../lib/flows.ts'
import { deviceFiles } from '../lib/extension-files.ts'
import { fileFixture } from '../lib/file-fixtures.ts'
import { contextMenu, doubleClick } from '../lib/passwords.ts'
import { solidPng } from '../lib/png.ts'
import { storeCard, trainPass } from '../lib/pkpass.ts'
import { getObject, putObject, startRustfs } from '../lib/rustfs.ts'
import { connectStorage } from '../lib/storage-setup.ts'
import { runAction } from '../lib/settings.ts'

const TRAIN_SECRET = 'SECRET-MARKER-E2E-ADD-TRAIN'
const SHOP_SECRET = 'SECRET-MARKER-E2E-ADD-SHOP'
const STORAGE_SECRET = 'SECRET-MARKER-E2E-ADD-STORAGE'
const BUCKET = 'haex-wallet-add-e2e'

/** Whether the element with the hook is in the page (a menu entry only exists while it is offered). */
const present = (instance: FlowInstance, hook: string) =>
  instance.exec<boolean>(
    `return Boolean(document.querySelector('[data-testid="' + arguments[0] + '"]'))`,
    [hook],
  )

/** The text of an input whose hook is on the input or on the field around it. */
const inputValue = (instance: FlowInstance, hook: string) =>
  instance.exec<string>(
    `const el = document.querySelector('[data-testid="' + arguments[0] + '"]')
     const input = el?.matches('input') ? el : el?.querySelector('input')
     return input?.value ?? ''`,
    [hook],
  )

/** Selects the entries as a ctrl click does (a plain synthetic click would open the entry). */
const selectEntries = (instance: FlowInstance, names: string[]) =>
  instance.exec(
    `for (const name of arguments[0]) {
       document.querySelector('[data-testid="files-entry-' + name + '"]')
         .dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true, detail: 1 }))
     }
     return true`,
    [names],
  )

/**
 * Closes the context menu and clears the selection with a click on the empty list of the window
 * that holds the entry. Several Files windows can be open and each has a `files-entries` hook, so
 * a driver click on the hook may land on a window that another one covers.
 */
const closeMenu = async (instance: FlowInstance, entry: string) => {
  await instance.exec(
    `document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
     document.querySelector('[data-testid="files-entry-' + arguments[0] + '"]')
       .closest('[data-testid="files-entries"]')
       .dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }))
     return true`,
    [entry],
  )
}

const returnToFiles = async (instance: FlowInstance) => {
  await instance.click('dock-item-system.files')
  await instance.waitForDisplayed('files-entries')
}

// Spec 092, US9 (FR-045, FR-046): in the file browser a pass file opens in Wallet's import dialog
// on a double click and through "Add to Wallet"; a text file is not offered; a pass file and a
// picture selected together go to the import dialog and the capture dialog; the files on the disk
// stay where they are; a PDF also reaches the capture dialog and storage copies are discarded.
scenario(
  'wallet-add-from-files',
  { timeoutMs: 300_000, needs: { container: true } },
  async (ctx) => {
    const files = deviceFiles('e2e-wallet-add-')
    try {
      const rustfs = await startRustfs([BUCKET])
      ctx.onTeardown(() => rustfs.stop())
      const storagePass = trainPass('S-2', STORAGE_SECRET)
      await putObject(rustfs, BUCKET, 'storage.pkpass', storagePass)

      const instance = await ctx.startInstance()
      await createAndUnlock(instance, { name: 'e2e-wallet-add' })
      files.write('train.pkpass', trainPass('S-1', TRAIN_SECRET))
      files.write('shop.pkpass', storeCard('C-1', SHOP_SECRET))
      files.write('scan.png', solidPng(64, 48, [20, 20, 20]))
      files.write('scan.pdf', fileFixture('scan.pdf'))
      files.write('notes.txt', 'not for the wallet')
      await runAction(instance, 'wm.app.open', {
        appId: 'system.files',
        at: `/device?p=${encodeURIComponent(files.folder)}`,
      })
      await instance.waitForDisplayed('files-entry-train.pkpass')
      ctx.step('folder shown')

      // A double click on a pass file has no viewer to open: it goes to the import dialog.
      await doubleClick(instance, 'files-entry-shop.pkpass')
      await instance.waitForDisplayed('wallet-import-form')
      assert.ok(
        (await inputValue(instance, 'wallet-import-title')).length > 0,
        'the dialog shows the pass of the file',
      )
      await instance.click('wallet-import-skip')
      await ctx.waitFor(
        'the import dialog to close after the double-click flow',
        async () => !(await present(instance, 'wallet-import-form')),
      )
      await returnToFiles(instance)
      ctx.step('double click: import dialog')

      // A text file is not offered; a pass file is.
      await contextMenu(instance, 'files-entry-notes.txt')
      await instance.waitForDisplayed('files-context-menu')
      assert.equal(await present(instance, 'files-menu-addToWallet'), false)
      await closeMenu(instance, 'notes.txt')
      await contextMenu(instance, 'files-entry-train.pkpass')
      await instance.waitForDisplayed('files-context-menu')
      await instance.click('files-menu-addToWallet')
      await instance.waitForDisplayed('wallet-import-form')
      assert.ok(
        (await inputValue(instance, 'wallet-import-title')).includes(
          'Example Rail',
        ),
      )
      await instance.click('wallet-import-skip')
      await ctx.waitFor(
        'the import dialog to close after the context-menu flow',
        async () => !(await present(instance, 'wallet-import-form')),
      )
      await returnToFiles(instance)
      ctx.step('menu: import dialog, text not offered')

      await contextMenu(instance, 'files-entry-scan.pdf')
      await instance.waitForDisplayed('files-context-menu')
      await instance.click('files-menu-addToWallet')
      await instance.waitForDisplayed('wallet-capture-dialog')
      await instance.exec(
        `(document.activeElement ?? document).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', keyCode: 27, bubbles: true }))
         return true`,
      )
      await ctx.waitFor(
        'the PDF capture dialog to close',
        async () => !(await present(instance, 'wallet-capture-dialog')),
      )
      ctx.step('PDF: capture dialog')

      // A storage pass is staged in the app cache while it is imported, then discarded.
      const storageId = await connectStorage(
        instance,
        rustfs,
        BUCKET,
        'Tickets',
      )
      await runAction(instance, 'wm.app.open', {
        appId: 'system.files',
        at: `/storage/${storageId}?p=${encodeURIComponent('/')}`,
      })
      await instance.waitForDisplayed('files-entry-storage.pkpass')
      await contextMenu(instance, 'files-entry-storage.pkpass')
      await instance.waitForDisplayed('files-context-menu')
      await instance.click('files-menu-addToWallet')
      await instance.waitForDisplayed('wallet-import-form')
      assert.ok(
        (await inputValue(instance, 'wallet-import-title')).includes(
          'Example Rail',
        ),
      )
      // The import dialog releases its staged copy as soon as the preview has read it, which may
      // happen before the form is displayed. The loaded title above proves the pass was staged.
      await instance.click('wallet-import-skip')
      await ctx.waitFor(
        'the storage import dialog to close',
        async () => !(await present(instance, 'wallet-import-form')),
      )
      await ctx.waitFor(
        'the staged storage pass to be removed after the dialog closes',
        () => instance.sharedFileCopies().length === 0,
      )
      assert.deepEqual(
        Buffer.from(await getObject(rustfs, BUCKET, 'storage.pkpass')),
        storagePass,
      )
      ctx.step('storage pass: import dialog, staged copy removed')

      await runAction(instance, 'wm.app.open', {
        appId: 'system.files',
        at: `/device?p=${encodeURIComponent(files.folder)}`,
      })
      await instance.waitForDisplayed('files-entry-train.pkpass')

      // A pass file and a picture together: a selection with a text file is not offered, this one is.
      await selectEntries(instance, ['train.pkpass', 'scan.png', 'notes.txt'])
      await contextMenu(instance, 'files-entry-train.pkpass')
      await instance.waitForDisplayed('files-context-menu')
      assert.equal(await present(instance, 'files-menu-addToWallet'), false)
      await closeMenu(instance, 'train.pkpass')
      await selectEntries(instance, ['train.pkpass', 'scan.png'])
      await contextMenu(instance, 'files-entry-train.pkpass')
      await instance.waitForDisplayed('files-context-menu')
      await instance.click('files-menu-addToWallet')
      await instance.waitForDisplayed('wallet-import-form')
      // Both dialogs open at once for a pass file and a picture, and the capture dialog is in front
      // of the import form, so a driver click on "skip" would be intercepted: click it in the page.
      await instance.exec(
        `document.querySelector('[data-testid="wallet-import-skip"]').click()
         return true`,
      )
      await instance.waitForDisplayed('wallet-capture-dialog')
      ctx.step('selection: import dialog, then capture dialog')

      // Nothing was copied or removed on the disk.
      for (const name of [
        'train.pkpass',
        'shop.pkpass',
        'scan.png',
        'scan.pdf',
        'notes.txt',
      ])
        assert.ok(files.files().includes(name), `${name} is still there`)
    } finally {
      files.remove()
    }
  },
)
