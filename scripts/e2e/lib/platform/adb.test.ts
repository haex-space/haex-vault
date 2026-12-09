import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import { createAdb, deviceSerial } from './adb.ts'
import type { AdbRunner } from './adb.ts'
import { PACKAGE } from './android-app.ts'
import { fakeAdb } from './android-fake-adb.testlib.ts'

describe('createAdb', () => {
  it('addresses the one device by serial and reads the pid of the app', () => {
    const fake = fakeAdb({ '-s emu shell pidof': '4321\n' })
    const adb = createAdb('emu', fake.run)
    assert.equal(adb.pidof(PACKAGE), 4321)
    assert.deepEqual(fake.calls, [`-s emu shell pidof ${PACKAGE}`])
  })

  it('reads no pid when pidof finds nothing', () => {
    const fake = fakeAdb({ '-s emu shell pidof': new Error('exit 1') })
    assert.equal(createAdb('emu', fake.run).pidof(PACKAGE), undefined)
  })

  it('sees the web view open for debugging by its DevTools socket', () => {
    const fake = fakeAdb({
      '-s emu shell cat /proc/net/unix':
        '00: 0001 @webview_devtools_remote_77\n00: 0001 @other\n',
    })
    const adb = createAdb('emu', fake.run)
    assert.equal(adb.devtoolsOpen(77), true)
    assert.equal(adb.devtoolsOpen(78), false)
  })

  it('makes a port of this machine reachable from the device under the same number', () => {
    const fake = fakeAdb()
    createAdb('emu', fake.run).reverse(4711)
    assert.deepEqual(fake.calls, ['-s emu reverse tcp:4711 tcp:4711'])
  })
})

describe('a device adb lost for a moment', () => {
  it('runs a refused command again once the device is back', () => {
    const calls: string[] = []
    let refused = false
    const run: AdbRunner = (args) => {
      const line = args.join(' ')
      calls.push(line)
      if (line === '-s emu get-state') return Buffer.from('device\n')
      if (!refused) {
        refused = true
        throw new Error(
          'Command failed: adb -s emu shell mkdir -p /x\nadb: device offline',
        )
      }
      return Buffer.from('')
    }
    createAdb('emu', run).shell('mkdir', '-p', '/x')
    assert.deepEqual(calls, [
      '-s emu shell mkdir -p /x',
      '-s emu get-state',
      '-s emu shell mkdir -p /x',
    ])
  })

  it('runs a pull again after any failure, up to three times', () => {
    let pulls = 0
    const calls: string[] = []
    const run: AdbRunner = (args) => {
      const line = args.join(' ')
      calls.push(line)
      if (line === '-s emu get-state') return Buffer.from('device\n')
      pulls += 1
      if (pulls === 1) throw new Error('Command failed: adb -s emu pull /a /b')
      return Buffer.from('')
    }
    createAdb('emu', run).pull('/a', '/b')
    assert.deepEqual(calls, [
      '-s emu pull /a /b',
      '-s emu get-state',
      '-s emu pull /a /b',
    ])
    let twice = 0
    const flaky: AdbRunner = (args) => {
      if (args.join(' ') === '-s emu get-state') return Buffer.from('device\n')
      twice += 1
      if (twice <= 2) throw new Error('Command failed: adb -s emu pull /a /b')
      return Buffer.from('')
    }
    createAdb('emu', flaky).pull('/a', '/b')
    assert.equal(twice, 3)
    const missing = fakeAdb({
      '-s emu get-state': 'device\n',
      '-s emu pull': new Error('remote object does not exist'),
    })
    assert.throws(
      () => createAdb('emu', missing.run).pull('/a', '/b'),
      /does not exist/,
    )
    assert.equal(
      missing.calls.filter((call) => call.includes('pull')).length,
      3,
    )
  })

  it('does not run a command again that failed on the device', () => {
    const fake = fakeAdb({ '-s emu shell false': new Error('exit 1') })
    assert.throws(() => createAdb('emu', fake.run).shell('false'), /exit 1/)
    assert.deepEqual(fake.calls, ['-s emu shell false'])
  })
})

describe('withDevice', () => {
  it('runs the action again once the device is back after adb dropped it', async () => {
    const { withDevice } = await import('./adb.ts')
    const fake = fakeAdb({ '-s emu get-state': 'device\n' })
    const adb = createAdb('emu', fake.run)
    let tries = 0
    const result = withDevice(adb, () => {
      tries += 1
      if (tries === 1) throw new Error('adb: device offline')
      return 'cleared'
    })
    assert.equal(result, 'cleared')
    assert.equal(tries, 2)
    assert.deepEqual(fake.calls, ['-s emu get-state'])
  })

  it('gives up with the first error when the device does not come back', async () => {
    const { withDevice } = await import('./adb.ts')
    const adb = {
      ...createAdb('emu', fakeAdb().run),
      waitForDevice: () => false,
    }
    assert.throws(
      () =>
        withDevice(adb, () => {
          throw new Error('adb: device offline')
        }),
      /device offline/,
    )
  })
})

describe('deviceSerial', () => {
  it('takes ANDROID_SERIAL when set', () => {
    assert.equal(
      deviceSerial({ ANDROID_SERIAL: 'x' }, () => Buffer.from('')),
      'x',
    )
  })

  it('takes the one device adb sees and refuses none or several', () => {
    const list = (body: string) => () =>
      Buffer.from(`List of devices attached\n${body}\n`)
    assert.equal(
      deviceSerial({}, list('emulator-5554\tdevice')),
      'emulator-5554',
    )
    assert.throws(() => deviceSerial({}, list('')), /no device/)
    assert.throws(
      () => deviceSerial({}, list('a\tdevice\nb\tdevice')),
      /2 devices/,
    )
    assert.throws(() => deviceSerial({}, list('a\toffline')), /no device/)
  })
})

describe('the adb calls of the failure material', () => {
  it('gives a logcat question a limit and no second try', () => {
    const seen: Array<number | undefined> = []
    const run: AdbRunner = (_args, _input, timeoutMs) => {
      seen.push(timeoutMs)
      throw new Error('ETIMEDOUT')
    }
    assert.throws(
      () => createAdb('emu', run).shellWithin(15_000, 'logcat', '-d'),
      /ETIMEDOUT/,
    )
    assert.deepEqual(seen, [15_000])
  })
})
