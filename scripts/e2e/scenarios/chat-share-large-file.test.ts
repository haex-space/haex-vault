import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { closeSync, createReadStream, openSync, writeSync } from 'node:fs'
import { unwrap, openChat } from '../lib/flows.ts'
import { acceptCard } from '../lib/peers.ts'
import { deviceFiles } from '../lib/platform/device-files.ts'
import { scenario } from '../lib/scenario.ts'
import { ownCardText } from '../lib/share.ts'
import { errorToasts } from '../lib/toasts.ts'
import { runAction, wmSnapshot } from '../lib/settings.ts'
import type { Page } from '../lib/storage-files.ts'

// Spec 125 US1, US2 (quickstart steps 1 to 6): Anna shares a file above the chat limit with Ben in
// their conversation; both see the card, Ben opens the file and copies it, Anna ends the access, and
// Ben learns the difference between "no longer shared" and "not reachable". Carla had access to the
// same file before and keeps it. The system's file dialog cannot be driven, so the scenario runs the
// action the dialog of the chat runs; `check-chat-share-large-flow.ts` covers the way there.

const SIZE = 201 * 1024 * 1024
const REACHED_MS = 90_000

type Share = { id: string; active: boolean | null; shareId: string }
type Message = { own: boolean; text: string | null; shares: Share[] }
type Contact = { contactName: string; vaultPubkey: string }
type FileShare = { id: string; grants: { vaultPubkey: string }[] }
type Resolved = { state: string; storageId: string; path: string }

const TRANSFERS = `document.querySelector('#__nuxt').__vue_app__.config.globalProperties.$pinia._s.get('filesTransfers')`

async function sha256(path: string): Promise<string> {
  const hash = createHash('sha256')
  for await (const part of createReadStream(path)) hash.update(part)
  return hash.digest('hex')
}

/** The share cards of the messages with the one other vault. */
async function cards(
  page: Page,
): Promise<{ thread: string; found: Message[] }> {
  const thread = unwrap<{ id: string; kind: string }[]>(
    'chat_conversations_list',
    await page.invoke('chat_conversations_list'),
  ).find((conversation) => conversation.kind === 'direct')?.id
  if (thread === undefined) return { thread: '', found: [] }
  const messages = unwrap<Message[]>(
    'chat_peer_messages_list',
    await page.invoke('chat_peer_messages_list', {
      args: { threadId: thread },
    }),
  )
  return { thread, found: messages.filter((m) => m.shares.length > 0) }
}

const textOf = (page: Page, hook: string) =>
  page.exec<string>(
    `return document.querySelector('[data-testid="' + arguments[0] + '"]')?.textContent ?? ''`,
    [hook],
  )

scenario('chat-share-large-file', { timeoutMs: 600_000 }, async (ctx) => {
  const group = await ctx.group({
    users: { anna: ['laptop'], ben: ['desktop'], carla: ['desktop'] },
    irohRelay: true,
  })
  const annaDevice = group.device('anna/laptop')
  const anna = annaDevice.page
  const ben = group.device('ben/desktop').page
  const benOnAnna = await acceptCard(anna, await ownCardText(ben, 'Ben'))
  await acceptCard(
    anna,
    await ownCardText(group.device('carla/desktop').page, 'Carla'),
  )
  await acceptCard(ben, await ownCardText(anna, 'Anna'))

  // Both run on Linux: their files are host files. Mostly holes, so writing it takes no time.
  const linux = { E2E_PLATFORM: 'linux' }
  const annaFiles = deviceFiles('haex-share-large-anna-', linux)
  ctx.onTeardown(() => annaFiles.remove())
  const benFiles = deviceFiles('haex-share-large-ben-', linux)
  ctx.onTeardown(() => benFiles.remove())
  benFiles.ensureFolder()
  annaFiles.write('film.bin', 'Anfang')
  const film = annaFiles.path('film.bin')
  const file = openSync(film, 'r+')
  writeSync(file, 'Mitte', SIZE / 2)
  writeSync(file, 'Ende', SIZE - 4)
  closeSync(file)

  const { contacts } = unwrap<{ contacts: Contact[] }>(
    'files_sources',
    await anna.invoke('files_sources'),
  )
  const vaultOf = (name: string) => {
    const vault = contacts.find((c) => c.contactName === name)?.vaultPubkey
    assert.ok(
      vault,
      `${name} is a contact with a card, got ${JSON.stringify(contacts)}`,
    )
    return vault
  }
  const [benVault, carlaVault] = [vaultOf('Ben'), vaultOf('Carla')]
  const forCarla = unwrap<FileShare>(
    'file_share_save',
    await anna.invoke('file_share_save', {
      args: {
        source: { kind: 'device' },
        path: film,
        name: 'film.bin',
        grants: [{ vaultPubkey: carlaVault, level: 'read' }],
      },
    }),
  )
  const grantsNow = async () =>
    unwrap<FileShare[]>(
      'file_shares_list',
      await anna.invoke('file_shares_list'),
    )
      .find((share) => share.id === forCarla.id)
      ?.grants.map((grant) => grant.vaultPubkey)
      .sort()
  ctx.step('Carla has access to the file')

  const { threadId } = unwrap<{ threadId: string }>(
    'chat_conversation_open_direct',
    await anna.invoke('chat_conversation_open_direct', {
      args: { contactId: benOnAnna },
    }),
  )
  await openChat(anna)
  await anna.click('chat-peer')
  await anna.waitForDisplayed('chat-peer-conversation')
  const shared = await runAction(anna, 'chat.peer.shareFiles', {
    threadId,
    paths: [film],
    idempotencyKey: randomUUID(),
  })
  assert.ok(shared.ok, `sharing failed: ${JSON.stringify(shared)}`)
  await anna.waitForDisplayed('chat-share-card-end')
  assert.deepEqual(
    await grantsNow(),
    [benVault, carlaVault].sort(),
    'Ben joins the share, Carla keeps her access',
  )
  ctx.step('Anna sees the card')

  let card = ''
  await ctx.waitFor(
    'the card to reach Ben',
    async () => {
      card = (await cards(ben)).found[0]?.shares[0]?.id ?? ''
      return card !== ''
    },
    { timeoutMs: REACHED_MS, fixed: true },
  )
  await openChat(ben)
  await ben.click('chat-peer')
  await ben.waitForDisplayed('chat-share-card')
  assert.match(await textOf(ben, 'chat-share-card-name'), /film\.bin/)
  const { found } = await cards(ben)
  const shown = await textOf(ben, 'chat-peer-messages')
  const fallback = found[0]?.text?.split('\n').at(-1) ?? ''
  assert.notEqual(fallback, '', 'the message carries a text for old versions')
  assert.ok(
    !shown.includes(fallback),
    `the card replaces that text, got "${shown}"`,
  )
  ctx.step('Ben sees the card')

  await ben.click('chat-share-card-open')
  await ben.waitForDisplayed('files-viewer', REACHED_MS)
  await ben.click('files-viewer-close')
  ctx.step('Ben opened the file')

  // "Kopieren nach …" offers the folders; the scenario's own one lies outside the places it starts
  // with, so the copy goes through the same store under the chat's tab.
  await ben.click('chat-share-card-copy')
  await ben.waitForDisplayed('chat-share-copy', REACHED_MS)
  await ben.click('chat-share-copy-cancel')
  const resolved = unwrap<Resolved>(
    'chat_share_resolve',
    await ben.invoke('chat_share_resolve', { args: { attachmentId: card } }),
  )
  assert.equal(resolved.state, 'ready')
  const chatTab = (await wmSnapshot(ben)).windows
    .flatMap((window) => window.tabs)
    .find((tab) => tab.appId === 'system.chat')
  assert.ok(chatTab, 'Ben has a chat tab')
  await ben.exec(
    `return ${TRANSFERS}.startAsync('copy', arguments[0], arguments[1], arguments[2], arguments[3]).then(() => true)`,
    [
      { kind: 'storage', storageId: resolved.storageId },
      [resolved.path],
      { source: { kind: 'device' }, path: benFiles.folder },
      chatTab.id,
    ],
  )
  await ctx.waitFor(
    'the copy to end',
    async () => {
      const left = await ben.exec<{ error: unknown }[]>(
        `return JSON.parse(JSON.stringify(${TRANSFERS}.transfers))`,
      )
      assert.equal(left[0]?.error ?? null, null, 'the copy failed')
      return left.length === 0
    },
    { timeoutMs: 180_000, fixed: true },
  )
  assert.equal(await sha256(benFiles.path('film.bin')), await sha256(film))
  ctx.step('Ben copied the file')

  await anna.click('chat-share-card-end')
  await anna.waitForDisplayed('chat-share-end-confirm')
  await anna.click('chat-share-end-confirm')
  await ctx.waitFor(
    "Anna's card to show that the access has ended",
    async () => (await cards(anna)).found[0]?.shares[0]?.active === false,
  )
  assert.deepEqual(await grantsNow(), [carlaVault], 'Carla keeps her access')
  await ben.click('chat-share-card-open')
  let said = ''
  await ctx.waitFor(
    'Ben to learn that the file is no longer shared',
    async () => {
      said = (await errorToasts(ben)).join(' | ')
      return /nicht mehr freigegeben|no longer shared/.test(said)
    },
    { timeoutMs: REACHED_MS },
  )
  ctx.step('the access has ended')

  await annaDevice.kill()
  await ben.click('chat-share-card-open')
  await ctx.waitFor(
    'Ben to learn that Anna cannot be reached',
    async () => {
      said = (await errorToasts(ben)).join(' | ')
      return /nicht erreichbar|cannot be reached/.test(said)
    },
    { timeoutMs: REACHED_MS },
  )
  ctx.step('Anna is not reachable')
})
