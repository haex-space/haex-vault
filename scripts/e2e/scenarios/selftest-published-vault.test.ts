import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap, waitForWorkspace } from '../lib/flows.ts'
import { contactHeaders } from '../lib/contacts.ts'
import { publishedVaultPassphrase } from '../lib/file-fixtures.ts'

// The built vault of CI: `build_test_vault` writes the vault and the passphrase generated for that
// build into this folder (ADR 0031); neither is committed.
const FOLDER = process.env.HAEX_PUBLISHED_VAULT_DIR
const FILE = 'haex-selftest.db'
const IMPORTED = 'haex-selftest'
const NO_THREAD = '00000000-0000-0000-0000-000000000000'
const DOCUMENTED = ['Test Contact One', 'Test Contact Two']

type StatusAnswer = {
  published: boolean
  eligibility: { kind: string }
  declaredAtMs: number | null
}

// Spec 111 T019 (US2, SC-004): the published test vault, built by CI from the public seed, opens on
// this device with the passphrase of its build. It holds exactly the documented entries, a banner
// names it, the app takes it for the published vault without a declaration, and what would sync, link
// or share, and what would send a chat message, is refused with the reason. macOS, Windows and
// Android are checked by hand (T064).
scenario('selftest-published-vault', {}, async (ctx) => {
  assert.ok(
    FOLDER,
    'HAEX_PUBLISHED_VAULT_DIR names the folder `build_test_vault` wrote (the CI job sets it)',
  )
  const passphrase = publishedVaultPassphrase(FOLDER)
  const instance = await ctx.startInstance()

  const imported = unwrap<{ info: { name: string } }>(
    'import_instance',
    await instance.invoke('import_instance', {
      args: { file: `${FOLDER}/${FILE}`, passphrase },
    }),
  )
  assert.equal(imported.info.name, IMPORTED)
  await instance.navigate(
    `tauri://localhost/workspace/${encodeURIComponent(IMPORTED)}`,
  )
  await waitForWorkspace(instance)
  ctx.step('the built vault opens with the passphrase of its build')

  assert.deepEqual(
    (await contactHeaders(instance)).map((header) => header.name).sort(),
    DOCUMENTED,
    'the vault holds exactly the documented contacts',
  )
  ctx.step('it holds the documented entries')

  const status = unwrap<StatusAnswer>(
    'selftest_status',
    await instance.invoke('selftest_status'),
  )
  assert.equal(status.published, true, 'recognised by identity and content')
  assert.equal(status.declaredAtMs, null, 'nobody declared it')
  await instance.waitForDisplayed('test-vault-banner')
  assert.equal(
    await instance.exec<string | null>(
      `return document.querySelector('[data-testid="test-vault-banner"]')?.dataset.kind ?? null`,
    ),
    'published',
  )
  ctx.step('it is the published vault and a banner says so')

  for (const [command, args] of [
    ['link_code_create', undefined],
    [
      'sync_servers_set',
      { args: { nostrRelays: [], irohRelays: [], disabled: [] } },
    ],
    // The device keys of this vault are public: its chat does not deliver, so these refuse too.
    [
      'chat_peer_send',
      {
        args: {
          threadId: NO_THREAD,
          text: 'Forbidden message',
          idempotencyKey: NO_THREAD,
          files: [],
        },
      },
    ],
    [
      'chat_request_answer',
      { args: { threadId: NO_THREAD, answer: 'decline' } },
    ],
    ['chat_blossom_check', { args: { url: 'https://blossom.invalid' } }],
  ] as const) {
    const answer = await instance.invoke(command, args)
    assert.ok('ok' in answer && !answer.ok, `${command} must be refused`)
    assert.deepEqual(
      answer.error,
      { kind: 'PublishedTestVault' },
      `${command} says why`,
    )
  }
  const share = await instance.invoke('file_share_save', {
    args: {
      source: { kind: 'device' },
      path: `${FOLDER}/not-shared`,
      name: 'Forbidden share',
      grants: [],
    },
  })
  assert.ok('ok' in share && !share.ok, 'file_share_save must be refused')
  assert.deepEqual(share.error, {
    code: 'blocked',
    message: 'published test vaults cannot share files',
  })
  const shares = unwrap<unknown[]>(
    'file_shares_list',
    await instance.invoke('file_shares_list'),
  )
  assert.equal(shares.length, 0, 'the refused share leaves no row')
  ctx.step(
    'linking, server lists, file sharing and the chat are refused with the reason',
  )
})
