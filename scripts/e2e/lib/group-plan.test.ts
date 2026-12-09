import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import {
  DEFAULT_MAX_DEVICES,
  maxDevicesFrom,
  nextState,
  planGroup,
} from './group-plan.ts'
import type { DeviceOperation, DeviceState } from './group-plan.ts'

describe('planning a group', () => {
  it('names every device, its folder and which one makes the vault', () => {
    const plan = planGroup(
      {
        users: {
          anna: ['laptop', 'phone', { name: 'desk', main: true }],
          ben: ['pc'],
        },
      },
      6,
    )
    assert.deepEqual(
      plan.flatMap((user) =>
        user.devices.map((d) => [d.address, d.first, d.main, d.folder]),
      ),
      [
        ['anna/laptop', true, true, '4-anna-6-laptop'],
        ['anna/phone', false, false, '4-anna-5-phone'],
        ['anna/desk', false, true, '4-anna-4-desk'],
        ['ben/pc', true, true, '3-ben-2-pc'],
      ],
    )
    assert.equal(plan[0]?.vaultName, 'e2e-anna')
  })

  it('refuses a device name used twice, also by another user', () => {
    assert.throws(
      () => planGroup({ users: { anna: ['a', 'a'] } }, 6),
      /appears twice for user "anna"/,
    )
    assert.throws(
      () => planGroup({ users: { anna: ['a'], ben: ['a'] } }, 6),
      /used by users "anna" and "ben"/,
    )
  })

  it('refuses unusable names, no user and a user without a device', () => {
    assert.throws(
      () => planGroup({ users: { 'a/b': ['x'] } }, 6),
      /not a usable user name/,
    )
    assert.throws(
      () => planGroup({ users: { anna: ['x/y'] } }, 6),
      /not a usable device name/,
    )
    assert.throws(() => planGroup({ users: {} }, 6), /at least one user/)
    assert.throws(
      () => planGroup({ users: { anna: [] } }, 6),
      /at least one device/,
    )
  })

  it('refuses more devices than the limit and names the variable', () => {
    assert.throws(
      () => planGroup({ users: { anna: ['a', 'b', 'c'] } }, 2),
      /3 devices is more than the limit of 2.*E2E_MAX_DEVICES/,
    )
    assert.doesNotThrow(() => planGroup({ users: { anna: ['a', 'b'] } }, 2))
  })

  it('reads the limit from the environment', () => {
    assert.equal(maxDevicesFrom({}), DEFAULT_MAX_DEVICES)
    assert.equal(maxDevicesFrom({ E2E_MAX_DEVICES: '4' }), 4)
    assert.throws(
      () => maxDevicesFrom({ E2E_MAX_DEVICES: '0' }),
      /E2E_MAX_DEVICES/,
    )
    assert.throws(
      () => maxDevicesFrom({ E2E_MAX_DEVICES: 'many' }),
      /E2E_MAX_DEVICES/,
    )
  })
})

describe('the states of a device', () => {
  const ok: Array<[DeviceState, DeviceOperation, boolean, DeviceState]> = [
    ['stopped', 'start', false, 'running'],
    ['killed', 'start', false, 'running'],
    ['stopped', 'start', true, 'offline'],
    ['running', 'stop', false, 'stopped'],
    ['offline', 'stop', true, 'stopped'],
    ['running', 'kill', false, 'killed'],
    ['offline', 'kill', true, 'killed'],
    ['running', 'goOffline', false, 'offline'],
    ['offline', 'goOnline', true, 'running'],
  ]
  for (const [state, operation, offline, expected] of ok) {
    it(`${state} + ${operation}${offline ? ' (offline mode)' : ''} -> ${expected}`, () => {
      assert.equal(nextState(state, operation, offline), expected)
    })
  }

  it('refuses every other combination', () => {
    const states: DeviceState[] = ['stopped', 'running', 'offline', 'killed']
    const operations: DeviceOperation[] = [
      'start',
      'stop',
      'kill',
      'goOffline',
      'goOnline',
    ]
    const allowed = new Set(ok.map(([s, o]) => `${s}/${o}`))
    for (const state of states) {
      for (const operation of operations) {
        if (allowed.has(`${state}/${operation}`)) continue
        assert.throws(
          () => nextState(state, operation, false),
          new RegExp(`cannot ${operation} a device that is ${state}`),
        )
      }
    }
  })
})
