import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createAdb } from './adb.ts'
import type { AdbRunner } from './adb.ts'
import { PACKAGE } from './android-app.ts'
import { fakeAdb } from './android-fake-adb.testlib.ts'
import {
  AndroidData,
  closeVault,
  createAndroidHost,
  mapAndroidUrl,
  prepareDevice,
} from './android.ts'
import { LinuxData, VAULT_DIR } from './linux.ts'

describe('prepareDevice', () => {
  it('clears the data, sizes the display like the Linux screen and sets the colour scheme', () => {
    const fake = fakeAdb()
    prepareDevice(createAdb('emu', fake.run), { colorScheme: 'dark' })
    assert.deepEqual(fake.calls, [
      `-s emu shell pm clear ${PACKAGE}`,
      `-s emu shell appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE allow`,
      '-s emu shell wm size 1280x800',
      '-s emu shell wm density 160',
      '-s emu shell cmd uimode night yes',
    ])
  })

  it('starts without the access to all files when the scenario asks', () => {
    const fake = fakeAdb()
    prepareDevice(createAdb('emu', fake.run), { withoutAllFiles: true })
    assert.ok(
      fake.calls.includes(
        `-s emu shell appops set ${PACKAGE} MANAGE_EXTERNAL_STORAGE default`,
      ),
    )
  })

  it('allows notifications before the start when asked, after clearing the data', () => {
    const fake = fakeAdb()
    prepareDevice(createAdb('emu', fake.run), { notificationsAllowed: true })
    assert.deepEqual(fake.calls.slice(0, 2), [
      `-s emu shell pm clear ${PACKAGE}`,
      `-s emu shell pm grant ${PACKAGE} android.permission.POST_NOTIFICATIONS`,
    ])
    const without = fakeAdb()
    prepareDevice(createAdb('emu', without.run), {})
    assert.ok(!without.calls.some((call) => call.includes('pm grant')))
  })

  it('keeps the data when the scenario reuses it', () => {
    const fake = fakeAdb()
    prepareDevice(createAdb('emu', fake.run), { reuse: true })
    assert.ok(!fake.calls.some((call) => call.includes('pm clear')))
    assert.ok(fake.calls.includes('-s emu shell cmd uimode night no'))
  })
})

describe('mapAndroidUrl', () => {
  it('maps the desktop app and extension origins to the ones Tauri serves on Android', () => {
    assert.equal(
      mapAndroidUrl('tauri://localhost/closing.html'),
      'http://tauri.localhost/closing.html',
    )
    assert.equal(
      mapAndroidUrl('haex-ext://localhost/a/b'),
      'http://haex-ext.localhost/a/b',
    )
    assert.equal(mapAndroidUrl('https://example.org/'), 'https://example.org/')
  })
})

describe('createAndroidHost', () => {
  it('gives one device per scenario and clears its data on dispose', () => {
    const fake = fakeAdb()
    const host = createAndroidHost({
      adb: createAdb('emu', fake.run),
      chromedriver: '/nonexistent/chromedriver',
      marker: 'm',
      logDir: '/tmp',
    })
    const data = host.newData('anna-phone')
    assert.ok(data instanceof AndroidData)
    assert.throws(() => host.newData('anna-laptop'), /one Android device/)
    data.dispose()
    assert.deepEqual(fake.calls, [
      '-s emu shell wm size reset',
      '-s emu shell wm density reset',
      `-s emu shell pm clear ${PACKAGE}`,
    ])
  })
})

describe('copying a vault file from the phone (stage 2)', () => {
  const runAs = `-s emu exec-out run-as ${PACKAGE} sh -c`
  const phoneWith = (overrides: Record<string, string | Error> = {}) =>
    fakeAdb({
      [`${runAs} ls vaults/v`]:
        'vault.db\nvault.db-wal\nvault.db.lock\nvault.db.vault-id\nnotes.txt\n',
      [`${runAs} cat vaults/v/vault.db-wal`]: 'wal',
      [`${runAs} cat vaults/v/vault.db.vault-id`]: 'id\n',
      [`${runAs} cat vaults/v/vault.db`]: 'vault',
      [`${runAs} stat -c %s vaults/v/vault.db-wal`]: '3',
      [`${runAs} stat -c %s vaults/v/vault.db.vault-id`]: '3',
      [`${runAs} stat -c %s vaults/v/vault.db`]: '5',
      ...overrides,
    })

  it('copies the vault and what it keeps beside it to a Linux device, never the lock', async () => {
    const root = mkdtempSync(join(tmpdir(), 'haex-android-copy-'))
    try {
      const source = new AndroidData(createAdb('emu', phoneWith().run))
      await source.copyVaultFile('v', new LinuxData(root))
      const target = join(root, ...VAULT_DIR, 'v')
      assert.deepEqual(readdirSync(target).sort(), [
        'vault.db',
        'vault.db-wal',
        'vault.db.vault-id',
      ])
      assert.equal(readFileSync(join(target, 'vault.db'), 'utf8'), 'vault')
    } finally {
      rmSync(root, { recursive: true, force: true })
    }
  })

  it('leaves nothing behind when a file arrives only in part', async () => {
    const root = mkdtempSync(join(tmpdir(), 'haex-android-copy-'))
    try {
      const fake = phoneWith({
        [`${runAs} stat -c %s vaults/v/vault.db.vault-id`]: '9',
        '-s emu get-state': 'device\n',
      })
      const source = new AndroidData(createAdb('emu', fake.run))
      await assert.rejects(
        source.copyVaultFile('v', new LinuxData(root)),
        /vault\.db\.vault-id was read only in part/,
      )
      assert.equal(existsSync(join(root, ...VAULT_DIR, 'v')), false)
      // Read three times before it gives up.
      assert.equal(
        fake.calls.filter((call) =>
          call.endsWith('cat vaults/v/vault.db.vault-id'),
        ).length,
        3,
      )
    } finally {
      rmSync(root, { recursive: true, force: true })
    }
  })

  it('reads a file again when adb lost the device in the middle of the transfer', async () => {
    const root = mkdtempSync(join(tmpdir(), 'haex-android-copy-'))
    try {
      const phone = phoneWith({ '-s emu get-state': 'device\n' })
      let cut = true
      const run: AdbRunner = (args, input) => {
        if (cut && args.join(' ').endsWith('cat vaults/v/vault.db')) {
          cut = false
          return Buffer.from('va') // what arrived before the connection broke
        }
        return phone.run(args, input)
      }
      await new AndroidData(createAdb('emu', run)).copyVaultFile(
        'v',
        new LinuxData(root),
      )
      assert.equal(
        readFileSync(join(root, ...VAULT_DIR, 'v', 'vault.db'), 'utf8'),
        'vault',
      )
    } finally {
      rmSync(root, { recursive: true, force: true })
    }
  })

  it('refuses a running source and another phone as the target', async () => {
    const source = new AndroidData(createAdb('emu', phoneWith().run))
    await assert.rejects(
      source.copyVaultFile(
        'v',
        new AndroidData(createAdb('emu', phoneWith().run)),
      ),
      /Linux device only/,
    )
    source.running = true
    await assert.rejects(
      source.copyVaultFile('v', new LinuxData('/nowhere')),
      /still running/,
    )
  })
})

describe('stopping the phone of a group (stage 2)', () => {
  it('closes the vault and waits for the app to end', async () => {
    let running = true
    const calls: string[] = []
    await closeVault(
      {
        pid: 7,
        invoke: async (command: string) => {
          calls.push(command)
          setTimeout(() => (running = false), 30)
          return { ok: true, data: null }
        },
      } as never,
      { pidof: () => (running ? 7 : undefined) },
    )
    assert.deepEqual(calls, ['close_instance'])
    assert.equal(running, false)
  })

  it('goes on at once when no vault is open', async () => {
    const started = Date.now()
    await closeVault(
      {
        pid: 7,
        invoke: async () => ({ ok: false, error: 'no vault' }),
      } as never,
      { pidof: () => 7 },
      5_000,
    )
    assert.ok(Date.now() - started < 1_000)
  })
})
