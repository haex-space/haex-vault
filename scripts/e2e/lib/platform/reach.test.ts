import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import { createAdb } from './adb.ts'
import { fakeAdb } from './android-fake-adb.testlib.ts'

describe('reachFromDevice', () => {
  it('reverses the port on an Android run and does nothing otherwise', async () => {
    const { reachFromDevice } = await import('./reach.ts')
    const fake = fakeAdb()
    reachFromDevice(
      5000,
      { E2E_PLATFORM: 'android', ANDROID_SERIAL: 'emu' },
      fake.run,
    )
    reachFromDevice(5001, {}, fake.run)
    assert.deepEqual(fake.calls, ['-s emu reverse tcp:5000 tcp:5000'])
  })

  it("sends the port on through the emulator's network once the preflight prepared it", async () => {
    const { reachFromDevice } = await import('./reach.ts')
    const fake = fakeAdb()
    reachFromDevice(
      5000,
      {
        E2E_PLATFORM: 'android',
        ANDROID_SERIAL: 'emu',
        E2E_ANDROID_REDIRECT: '1',
      },
      fake.run,
    )
    assert.deepEqual(fake.calls, [
      "-s emu shell su 0 sh -c 'iptables -t nat -A haex_e2e_out -p tcp -d 127.0.0.1 --dport 5000 -j DNAT --to-destination 10.0.2.2:5000'",
    ])
  })
})

describe('redirectWorks', () => {
  it('is true once the device gets the answer of this machine', async () => {
    const { redirectWorks } = await import('./reach.ts')
    const fake = fakeAdb()
    let tries = 0
    const works = await redirectWorks(
      'emu',
      5000,
      async () => (++tries < 2 ? '' : 'haex-e2e-reach\n'),
      fake.run,
    )
    assert.equal(works, true)
    assert.equal(tries, 2)
    assert.match(fake.calls[0]!, /DNAT --to-destination 10\.0\.2\.2:\d+/)
  })

  it('is false when the device never reaches this machine', async () => {
    const { redirectWorks } = await import('./reach.ts')
    const works = await redirectWorks(
      'emu',
      0,
      async () => {
        throw new Error('nc: connect: Network is unreachable')
      },
      fakeAdb().run,
    )
    assert.equal(works, false)
  })
})

describe('prepareRedirect', () => {
  it('sets up its chains on a device with su', async () => {
    const { prepareRedirect } = await import('./reach.ts')
    const fake = fakeAdb({ "-s emu shell su 0 sh -c 'id -u'": '0\n' })
    assert.equal(prepareRedirect(createAdb('emu', fake.run)), true)
    assert.equal(fake.calls.length, 2)
    assert.match(fake.calls[1]!, /route_localnet=1/)
    assert.match(fake.calls[1]!, /iptables -t nat -F haex_e2e_out/)
    assert.match(fake.calls[1]!, /-j MASQUERADE/)
  })

  it('leaves a device without su (a phone) to adb reverse', async () => {
    const { prepareRedirect } = await import('./reach.ts')
    const fake = fakeAdb({
      '-s emu shell su': new Error(
        '/system/bin/sh: su: inaccessible or not found',
      ),
    })
    assert.equal(prepareRedirect(createAdb('emu', fake.run)), false)
    assert.equal(fake.calls.length, 1)
  })
})
