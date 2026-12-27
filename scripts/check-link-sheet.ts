// Part of `pnpm check:settings` (spec 127, user story 5): the steps of linking this device. The scan
// comes first, the form after it, and a finished link opens its vault without the passphrase being
// entered again.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { computed, nextTick, ref, type Ref } from 'vue'

import { errorKey, openErrorKey } from '../src/lib/onboarding/errorKey.ts'
import {
  isLinkTextInput,
  linkFormFocus,
  serversTakenOver,
} from '../src/lib/sync/linkForm.ts'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

type State = { state: string; vaultName?: string; reason?: string }

interface Sheet {
  props: Record<string, unknown>
  step: Ref<'start' | 'form'>
  byHand: Ref<boolean>
  code: Ref<string>
  vaultName: Ref<string>
  deviceName: Ref<string>
  passphrase: Ref<string>
  passphraseConfirm: Ref<string>
  vaultNameError: Ref<string | undefined>
  deviceNameError: Ref<string | undefined>
  title: Ref<string>
  onManual: () => void
  onScanned: (text: string) => Promise<boolean>
  onSubmit: () => Promise<void>
  reset: () => void
}

interface Doubles {
  joinStartAsync?: (args: Record<string, unknown>) => Promise<State>
  joinOpenAsync?: () => Promise<{ name: string }>
  suggested?: string | null
  /** What a scan reads; `false` when it read no link code. */
  scan?: boolean
  /** Runs while the scanned text is being read. */
  whileReading?: () => Promise<void>
}

const PASSPHRASE = 'zz-link-sheet-marker-zz'

function load(doubles: Doubles = {}) {
  const state = ref<State | null>(null)
  const events: string[] = []
  const toasts: string[] = []
  let cancelled = 0
  let discarded = 0
  const taken = (form: { code: Ref<string>; vaultName: Ref<string> }) => {
    if (doubles.scan === false) return false
    form.code.value = 'ABCD-EFGH-IJKL-MNOP-QRST-UV'
    form.vaultName.value = 'Privat'
    return true
  }
  const sheet = loadScriptSetup<Sheet>(
    'src/components/onboarding/LinkSheet.vue',
    [
      'step',
      'byHand',
      'code',
      'vaultName',
      'deviceName',
      'passphrase',
      'passphraseConfirm',
      'vaultNameError',
      'deviceNameError',
      'title',
      'onManual',
      'onScanned',
      'onSubmit',
      'reset',
    ],
    {
      props: { open: true, resumed: null, resuming: false },
      emit: (event, value) => events.push(`${event}:${String(value)}`),
      imports: {
        'vue-sonner': {
          toast: { error: (message: string) => toasts.push(message) },
        },
        '~/lib/onboarding/errorKey': { errorKey, openErrorKey },
        '~/lib/sync/linkForm': { isLinkTextInput, serversTakenOver },
      },
      useDeviceLink: () => ({
        joinStartAsync:
          doubles.joinStartAsync ?? (async () => ({ state: 'searching' })),
        joinCancelAsync: async () => {
          cancelled += 1
        },
        joinOpenAsync:
          doubles.joinOpenAsync ?? (async () => ({ name: 'Privat' })),
        suggestedDeviceNameAsync: async () => doubles.suggested ?? null,
        onJoinState: async () => () => {},
        parseTextAsync: async () => ({}),
      }),
      autoImports: {
        withDefaults: (props: unknown) => props,
        useLinkJoinState: () => ({
          state,
          running: computed(
            () =>
              state.value !== null &&
              !['done', 'failed'].includes(state.value.state),
          ),
          stateKind: computed(() => state.value?.state ?? ''),
          transferProgress: ref(null),
          paused: ref(false),
          reconnecting: ref(false),
          remoteId: ref(null),
        }),
        useLinkFormText: (form: {
          code: Ref<string>
          vaultName: Ref<string>
        }) => ({
          fields: () => ({}),
          discardPendingRead: () => {
            discarded += 1
          },
          readLinkText: async () => true,
          onFocusOut: () => {},
          onScan: () => {},
          acceptScanned: async () => {
            const before = discarded
            await doubles.whileReading?.()
            return before === discarded && taken(form)
          },
        }),
      },
    },
  )
  return { sheet, state, events, toasts, cancelled: () => cancelled }
}

/** A sheet whose form is ready to be sent, as after a scan and with the passphrase entered. */
async function filled(doubles: Doubles = {}) {
  const loaded = load(doubles)
  await loaded.sheet.onScanned('haex-vault://link')
  loaded.sheet.passphrase.value = PASSPHRASE
  loaded.sheet.passphraseConfirm.value = PASSPHRASE
  return loaded
}

test('linking begins with the scan: the form is not there yet', () => {
  const { sheet } = load()

  assert.equal(sheet.step.value, 'start')
  assert.equal(sheet.title.value, 'onboarding.link.title')
})

test('a scan leads to the form without a field for the code', async () => {
  const { sheet } = load()

  assert.equal(await sheet.onScanned('haex-vault://link'), true)

  assert.equal(sheet.step.value, 'form')
  assert.equal(sheet.byHand.value, false)
  assert.equal(sheet.vaultName.value, 'Privat')
  assert.equal(sheet.title.value, 'onboarding.link.formTitle')
})

test('a scan that read no link code stays on the first step', async () => {
  const { sheet } = load({ scan: false })

  assert.equal(await sheet.onScanned('something else'), false)

  assert.equal(sheet.step.value, 'start')
})

test('a scan that ends after the sheet was closed leaves nothing behind', async () => {
  const { sheet } = load({
    whileReading: async () => {
      sheet.props.open = false
      await nextTick()
    },
  })

  await sheet.onScanned('haex-vault://link')

  assert.equal(sheet.step.value, 'start')
  assert.equal(sheet.code.value, '')
})

test('the quiet way leads to the form with the field for the code', () => {
  const { sheet } = load()

  sheet.onManual()

  assert.equal(sheet.step.value, 'form')
  assert.equal(sheet.byHand.value, true)
})

test('the name the system knows is suggested, unless the person typed one', async () => {
  const fresh = load({ suggested: 'pixel' })
  await fresh.sheet.mount()
  assert.equal(fresh.sheet.deviceName.value, 'pixel')

  const typed = load({ suggested: 'pixel' })
  typed.sheet.deviceName.value = 'My phone'
  await typed.sheet.mount()
  assert.equal(typed.sheet.deviceName.value, 'My phone')

  const unknown = load({ suggested: null })
  await unknown.sheet.mount()
  assert.equal(
    unknown.sheet.deviceName.value,
    'onboarding.firstOpen.device.defaultName',
  )
})

test('going back clears what belongs to the code and the passphrase, not the device name', async () => {
  const { sheet } = await filled()
  sheet.deviceName.value = 'My phone'

  sheet.reset()

  assert.equal(sheet.step.value, 'start')
  assert.deepEqual(
    [
      sheet.code.value,
      sheet.vaultName.value,
      sheet.passphrase.value,
      sheet.passphraseConfirm.value,
    ],
    ['', '', '', ''],
  )
  assert.equal(sheet.deviceName.value, 'My phone')
})

test('a device without a name is not linked, and its field says so', async () => {
  let started = 0
  const { sheet } = await filled({
    joinStartAsync: async () => {
      started += 1
      return { state: 'searching' }
    },
  })
  sheet.deviceName.value = '  '
  await nextTick()

  await sheet.onSubmit()

  assert.equal(started, 0)
  assert.equal(sheet.deviceNameError.value, 'onboarding.link.deviceNameMissing')
  sheet.deviceName.value = 'My phone'
  await nextTick()
  assert.equal(sheet.deviceNameError.value, undefined)
})

test('a taken vault name stands under its field and loses nothing', async () => {
  const { sheet, state, toasts } = await filled({
    joinStartAsync: async () => {
      throw { kind: 'NameConflict' }
    },
  })

  await sheet.onSubmit()

  assert.equal(sheet.vaultNameError.value, 'onboarding.link.vaultNameTaken')
  assert.deepEqual(toasts, [])
  assert.equal(state.value, null, 'the form is there again')
  assert.equal(sheet.step.value, 'form')
  assert.equal(sheet.passphrase.value, PASSPHRASE)
})

test('the passphrase leaves the fields once the link has started', async () => {
  const { sheet } = await filled()

  await sheet.onSubmit()

  assert.equal(sheet.passphrase.value, '')
  assert.equal(sheet.passphraseConfirm.value, '')
})

test('a finished link opens its vault once and goes into it', async () => {
  let opened = 0
  const { sheet, state, events, toasts, cancelled } = await filled({
    joinOpenAsync: async () => {
      opened += 1
      return { name: 'Privat' }
    },
  })
  await sheet.onSubmit()

  state.value = { state: 'done', vaultName: 'Privat' }
  await nextTick()
  state.value = { state: 'done', vaultName: 'Privat' }
  await nextTick()

  assert.equal(opened, 1)
  assert.deepEqual(events, ['opened:Privat', 'update:open:false'])
  assert.deepEqual(toasts, [])
  assert.equal(cancelled(), 0, 'closing the sheet cancels nothing any more')
})

test('a paused link the person went on with opens its vault too', async () => {
  const { state, events } = load()
  state.value = { state: 'paused' }
  await nextTick()

  state.value = { state: 'done', vaultName: 'Privat' }
  await nextTick()
  await nextTick()

  assert.deepEqual(events, ['opened:Privat', 'update:open:false'])
})

test('a vault that does not open by itself is handed over to be unlocked', async () => {
  const { sheet, state, events, toasts } = await filled({
    joinOpenAsync: async () => {
      throw { kind: 'InvalidInput' }
    },
  })
  await sheet.onSubmit()

  state.value = { state: 'done', vaultName: 'Privat' }
  await nextTick()
  await nextTick()

  assert.deepEqual(events, ['linked:Privat', 'update:open:false'])
  assert.equal(toasts.length, 1, 'the reason is a toast')
})

test('a scan that ends after the person chose to type leaves the form empty', async () => {
  const { sheet } = load({ whileReading: async () => sheet.onManual() })

  await sheet.onScanned('haex-vault://link')

  assert.equal(sheet.code.value, '')
  assert.equal(sheet.byHand.value, true)
})

test('a sheet closed and opened again while the vault opened stays open', async () => {
  let fail: (error: unknown) => void = () => {}
  const { sheet, state, events } = await filled({
    joinOpenAsync: () =>
      new Promise((_, reject) => {
        fail = reject
      }),
  })
  await sheet.onSubmit()
  state.value = { state: 'done', vaultName: 'Privat' }
  await nextTick()

  sheet.props.open = false
  await nextTick()
  sheet.props.open = true
  await nextTick()
  fail({ kind: 'CrdtIo' })
  await nextTick()
  await nextTick()

  assert.deepEqual(events, ['linked:Privat'])
})

test('a vault that cannot be read says why', async () => {
  const { sheet, state, toasts } = await filled({
    joinOpenAsync: async () => {
      throw { kind: 'CrdtIo' }
    },
  })
  await sheet.onSubmit()

  state.value = { state: 'done', vaultName: 'Privat' }
  await nextTick()
  await nextTick()

  assert.deepEqual(toasts, ['errors.vaultIo'])
})

test('the focus is on the first field that still needs the person', () => {
  const scanned = {
    byHand: false,
    vaultName: 'Privat',
    vaultNameRefused: false,
  }

  assert.equal(linkFormFocus(scanned), 'link-passphrase')
  assert.equal(
    linkFormFocus({ ...scanned, vaultName: ' ' }),
    'link-vault-name',
    'an older code brings no name',
  )
  assert.equal(linkFormFocus({ ...scanned, byHand: true }), 'link-code')
  assert.equal(
    linkFormFocus({ ...scanned, vaultNameRefused: true }),
    'link-vault-name',
  )
})
