// Part of `pnpm check:files` (spec 092, US9, FR-045): when the file browser offers "Add to Wallet",
// which kind of dialog each file goes to, and what the menu shows.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  WALLET_MAX_FILES,
  walletKindOf,
  walletOffer,
  walletOpens,
} from '../src/lib/files/walletOffer.ts'
import { entriesMenu } from '../src/lib/files/menus.ts'

const file = (name: string, encrypted = false) => ({
  name,
  kind: 'file' as const,
  encrypted: encrypted
    ? { role: 'entry' as const, state: 'unlocked' as const, foreign: 0 }
    : null,
})

test('a pass file, a PDF and the pictures the capture reads have a kind', () => {
  assert.equal(walletKindOf('ticket.pkpass'), 'pkpass')
  assert.equal(walletKindOf('Ticket.PKPASS'), 'pkpass')
  assert.equal(walletKindOf('boarding.pdf'), 'pdf')
  for (const name of ['a.png', 'a.jpg', 'a.JPEG', 'a.webp', 'a.gif'])
    assert.equal(walletKindOf(name), 'image', name)
})

test('what the capture cannot read has no kind', () => {
  // The viewer shows these as pictures, the capture does not read them (`SharedKind::of`).
  for (const name of ['a.svg', 'a.bmp', 'a.avif', 'a.heic'])
    assert.equal(walletKindOf(name), null, name)
  for (const name of [
    'notes.txt',
    'archive.zip',
    'pkpass',
    '.pdf',
    'a.pkpass.bak',
  ])
    assert.equal(walletKindOf(name), null, name)
})

test('the offer needs every entry to be a supported file outside an encrypted folder', () => {
  assert.equal(walletOffer([file('a.pkpass')]), true)
  assert.equal(
    walletOffer([file('a.pkpass'), file('b.pdf'), file('c.png')]),
    true,
  )
  assert.equal(walletOffer([file('a.pkpass'), file('b.txt')]), false)
  assert.equal(walletOffer([file('a.pkpass', true)]), false)
  assert.equal(walletOffer([file('a.pkpass'), file('b.pdf', true)]), false)
  assert.equal(
    walletOffer([{ ...file('a.pkpass'), kind: 'dir' as const }]),
    false,
  )
})

test('nothing selected is no offer, and at most 20 files are', () => {
  assert.equal(walletOffer([]), false)
  const many = (n: number) =>
    Array.from({ length: n }, (_, i) => file(`p${i}.pkpass`))
  assert.equal(WALLET_MAX_FILES, 20)
  assert.equal(walletOffer(many(20)), true)
  assert.equal(walletOffer(many(21)), false)
})

test('a double click or Enter opens a single pass file in Wallet, nothing else', () => {
  assert.equal(walletOpens(file('a.pkpass')), true)
  assert.equal(walletOpens(file('a.pkpass', true)), false)
  assert.equal(
    walletOpens({ ...file('a.pkpass'), kind: 'dir' as const }),
    false,
  )
  // PDFs and pictures keep opening in the viewer.
  assert.equal(walletOpens(file('a.pdf')), false)
  assert.equal(walletOpens(file('a.png')), false)
})

test('the menu offers "Add to Wallet" for one file and for several', () => {
  const ids = (input: Parameters<typeof entriesMenu>[0]) =>
    entriesMenu(input).flatMap((e) => ('id' in e ? [e.id] : []))
  const base = { readOnly: false, selecting: false, singleFile: true }
  assert.ok(ids({ ...base, count: 1, wallet: true }).includes('addToWallet'))
  assert.ok(
    ids({ ...base, count: 3, singleFile: false, wallet: true }).includes(
      'addToWallet',
    ),
  )
  assert.ok(!ids({ ...base, count: 1 }).includes('addToWallet'))
  assert.ok(!ids({ ...base, count: 1, wallet: false }).includes('addToWallet'))
})

test('"Add to Wallet" sits with the commands that act on the file, before the selection ones', () => {
  const entries = entriesMenu({
    count: 1,
    singleFile: true,
    readOnly: false,
    selecting: false,
    wallet: true,
  })
  const order = entries.flatMap((e) => ('id' in e ? [e.id] : []))
  assert.ok(order.indexOf('addToWallet') > order.indexOf('openWith'))
  assert.ok(order.indexOf('addToWallet') < order.indexOf('copy'))
  const item = entries.find((e) => 'id' in e && e.id === 'addToWallet')
  assert.ok(item && 'labelKey' in item)
  assert.equal(item.labelKey, 'files.actions.addToWallet')
  assert.equal(item.disabled, false)
})

test('the menu is not locked by a read-only place: adding reads the file only', () => {
  const entries = entriesMenu({
    count: 1,
    singleFile: true,
    readOnly: true,
    selecting: false,
    wallet: true,
  })
  const item = entries.find((e) => 'id' in e && e.id === 'addToWallet')
  assert.ok(item && 'disabled' in item)
  assert.equal(item.disabled, false)
})
