import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import { createAdb } from './adb.ts'
import { PACKAGE } from './android-app.ts'
import { fakeAdb } from './android-fake-adb.testlib.ts'
import {
  crashLines,
  frontPackage,
  logTail,
  notificationTitles,
  phoneControls,
} from './android-phone.ts'

describe('frontPackage', () => {
  it('reads the package of the resumed activity', () => {
    const dump = [
      '  Stack #1: type=standard mode=fullscreen',
      '  topResumedActivity=ActivityRecord{6f1a2b u0 com.android.settings/.Settings$AppManageExternalStorageActivity t42}',
      '    mResumedActivity: ActivityRecord{6f1a2b u0 com.android.settings/.Settings$AppManageExternalStorageActivity t42}',
    ].join('\n')
    assert.equal(frontPackage(dump), 'com.android.settings')
    assert.equal(frontPackage('nothing resumed'), undefined)
  })
})

describe('the notifications of the app (stage 3)', () => {
  it('reads the titles of the notifications of the app only', () => {
    const dump = `
  NotificationRecord(0x1: pkg=com.android.systemui user=UserHandle{0} id=1
      android.title=String (USB debugging connected)
  NotificationRecord(0x2: pkg=${PACKAGE} user=UserHandle{0} id=7
      android.title=String (Standup)
      android.text=String (in 5 Minuten)
`
    assert.deepEqual(notificationTitles(dump), ['Standup'])
  })
})

describe('the crash log of the app', () => {
  it('keeps the entries and drops the section headers', () => {
    const dump = `--------- beginning of crash
10-14 01:02:47.405  3158  3172 F libc    : FORTIFY: pthread_mutex_lock called on a destroyed mutex (0x7efbf8e04880)

`
    assert.deepEqual(crashLines(dump), [
      '10-14 01:02:47.405  3158  3172 F libc    : FORTIFY: pthread_mutex_lock called on a destroyed mutex (0x7efbf8e04880)',
    ])
    assert.deepEqual(crashLines('--------- beginning of crash\n'), [])
    assert.deepEqual(crashLines(''), [])
  })
})

describe('opening a link as another app does (spec 060)', () => {
  it('sends a VIEW intent for the link to the app, quoted for the shell', () => {
    const fake = fakeAdb()
    phoneControls(createAdb('emu', fake.run)).openLink(
      'haex-vault://contact/AbC_-123',
    )
    assert.deepEqual(fake.calls, [
      `-s emu shell am start -a android.intent.action.VIEW -d 'haex-vault://contact/AbC_-123' -p ${PACKAGE}`,
    ])
  })

  it('keeps a quote in the link away from the shell', () => {
    const fake = fakeAdb()
    phoneControls(createAdb('emu', fake.run)).openLink("haex-vault://c/a'b")
    assert.match(fake.calls[0]!, / -d 'haex-vault:\/\/c\/a'\\''b' /)
  })
})

describe('sharing a file as a share sheet does (spec 092)', () => {
  it('sends a SEND intent with the type and the address as the stream and as the data, with the permission, to the app', () => {
    const fake = fakeAdb()
    phoneControls(createAdb('emu', fake.run)).shareContent(
      'content://com.android.shell/bugreports/t.pkpass',
      'application/vnd.apple.pkpass',
    )
    assert.deepEqual(fake.calls, [
      `-s emu shell am start -a android.intent.action.SEND -d 'content://com.android.shell/bugreports/t.pkpass' -t 'application/vnd.apple.pkpass' --eu android.intent.extra.STREAM 'content://com.android.shell/bugreports/t.pkpass' --grant-read-uri-permission -p ${PACKAGE}`,
    ])
  })

  it('fails with the output of am when the share did not start', () => {
    const fake = fakeAdb({
      '-s emu shell am start':
        'Error: Activity not started, unable to resolve Intent\n',
    })
    assert.throws(
      () =>
        phoneControls(createAdb('emu', fake.run)).shareContent(
          'content://x/a.pdf',
          'application/pdf',
        ),
      /the share did not start: Error: Activity not started/,
    )
  })

  it('keeps a quote in the address away from the shell', () => {
    const fake = fakeAdb()
    phoneControls(createAdb('emu', fake.run)).shareContent(
      "content://x/a'b.pdf",
      'application/pdf',
    )
    assert.match(fake.calls[0]!, / 'content:\/\/x\/a'\\''b\.pdf' /)
  })
})

describe('the log of a failed phone scenario', () => {
  it('puts the app process first, then the warnings, and counts the lines', () => {
    const text = logTail(
      '--------- beginning of main\n11-15 05:00:01 I Tauri: ready\n11-15 05:00:02 E Tauri: boom\n',
      '11-15 05:00:03 W System: slow\n',
    )
    assert.match(
      text,
      /^== the app process \(2 lines\) ==\n11-15 05:00:01 I Tauri: ready/,
    )
    assert.match(
      text,
      /== warnings and errors of the device \(1 lines\) ==\n11-15 05:00:03 W System: slow/,
    )
    assert.ok(text.indexOf('boom') < text.indexOf('slow'))
  })

  it('says when a part is empty, so a gone process is not a missing capture', () => {
    const text = logTail('--------- beginning of main\n', '')
    assert.match(text, /the app process \(0 lines\) ==\n\(nothing\)/)
    assert.match(text, /of the device \(0 lines\) ==\n\(nothing\)/)
  })

  it('keeps one part when the other could not be read, and names why', () => {
    const text = logTail(
      '11-15 05:00:01 I Tauri: ready\n',
      new Error('Command failed: adb logcat\nadb: device offline'),
    )
    assert.match(text, /the app process \(1 lines\) ==\n11-15 05:00:01 I Tauri/)
    assert.match(
      text,
      /of the device \(not available\) ==\nCommand failed: adb logcat\n$/,
    )
  })

  it('keeps the newest lines after the filter and says how many it cut', () => {
    const many = Array.from({ length: 600 }, (_, i) => `W line ${i}`).join('\n')
    const text = logTail('', many)
    assert.match(text, /\(the newest 500 of 600 lines\)/)
    assert.ok(text.includes('W line 599'))
    assert.ok(!text.includes('W line 99\n'))
  })
})
