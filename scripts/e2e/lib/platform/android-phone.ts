// The phone's own controls for the Android scenarios (spec 043, contract e2e-android.md), and the
// readers of what the device reports: the resumed activity, the app's notifications, its crash log and
// the log kept as failure material.
import type { PhoneControls } from '../instance-types.ts'
import type { Adb } from './adb.ts'
import { contactControls } from './android-contacts.ts'
import {
  ACTIVITY,
  ALL_FILES,
  MICROPHONE,
  NOTIFICATIONS,
  PACKAGE,
} from './android-app.ts'

/** The phone's own controls for the Android scenarios (spec 043, contract e2e-android.md). */
export function phoneControls(adb: Adb): PhoneControls {
  return {
    ...contactControls(adb),
    back: () => void adb.shell('input', 'keyevent', 'KEYCODE_BACK'),
    reachAppPort: (port) => {
      adb.forward(port)
      return () => adb.unforward(port)
    },
    // As the system does under memory pressure: no shutdown of the app's own. `am kill` does not
    // end a process that has only just gone to the background, so the app's own user ends it.
    killInBackground: () => {
      adb.shell('input', 'keyevent', 'KEYCODE_HOME')
      const pid = adb.pidof(PACKAGE)
      if (pid !== undefined) adb.runAs(PACKAGE, `kill -9 ${pid}`)
    },
    screenProtected: () => windowFlags(adb).includes('SECURE'),
    // Granting does not end the app; a refusal only marks the permission as decided, since revoking
    // a granted one would end the process.
    allowNotifications: (allowed) => {
      if (allowed) {
        adb.shell(
          'pm',
          'clear-permission-flags',
          PACKAGE,
          NOTIFICATIONS,
          'user-fixed',
        )
        adb.shell('pm', 'grant', PACKAGE, NOTIFICATIONS)
      } else {
        adb.shell(
          'pm',
          'set-permission-flags',
          PACKAGE,
          NOTIFICATIONS,
          'user-set',
          'user-fixed',
        )
      }
    },
    notificationTitles: () =>
      notificationTitles(adb.shell('dumpsys', 'notification', '--noredact')),
    crashLines: (pid) =>
      crashLines(adb.shell('logcat', '-d', '-b', 'crash', `--pid=${pid}`)),
    // Each question on its own: one that fails or hangs leaves the other's answer in the material.
    logTail: (pid) => {
      const ask = (...filter: string[]): string | Error => {
        try {
          return adb.shellWithin(LOG_LIMIT_MS, 'logcat', '-d', ...filter)
        } catch (error) {
          return error instanceof Error ? error : new Error(String(error))
        }
      }
      return logTail(ask(`--pid=${pid}`), ask('*:W'))
    },
    setPermission: (permission, granted) =>
      void adb.shell('pm', granted ? 'grant' : 'revoke', PACKAGE, permission),
    home: () => void adb.shell('input', 'keyevent', 'KEYCODE_HOME'),
    // Granting does not end the app (taking it would); the person's way back is the back key.
    allowAllFiles: () => {
      adb.shell('appops', 'set', PACKAGE, ALL_FILES, 'allow')
    },
    frontPackage: () =>
      frontPackage(adb.shell('dumpsys', 'activity', 'activities')),
    appInFront: () =>
      frontPackage(adb.shell('dumpsys', 'activity', 'activities')) === PACKAGE,
    frontDetail: () =>
      adb
        .shell('dumpsys', 'activity', 'activities')
        .split('\n')
        .filter((line) => /ResumedActivity/.test(line))
        .map((line) => line.trim())
        .join(' | '),
    // The link goes to the app's intent filter, as from another app; the quotes keep the shell off it.
    openLink: (url) =>
      void adb.shell(
        'am',
        'start',
        '-a',
        'android.intent.action.VIEW',
        '-d',
        `'${url.replaceAll("'", "'\\''")}'`,
        '-p',
        PACKAGE,
      ),
    // As a share sheet sends a file: the stream is the address, the app is named so no chooser
    // opens. The read permission goes with the intent, but the system grants it only for the data
    // address and the clip data, and `am` cannot set a clip (a share sheet's own process does): the
    // address is also the data, so the app may open the one in the stream. Without it the app is
    // refused ("Permission Denial: opening provider … that is not exported") and copies nothing.
    // `am` reports a start that failed in its output, not in its exit code.
    shareContent: (uri, mime) => {
      const address = `'${uri.replaceAll("'", "'\\''")}'`
      const output = adb.shell(
        'am',
        'start',
        '-a',
        'android.intent.action.SEND',
        '-d',
        address,
        '-t',
        `'${mime.replaceAll("'", "'\\''")}'`,
        '--eu',
        'android.intent.extra.STREAM',
        address,
        '--grant-read-uri-permission',
        '-p',
        PACKAGE,
      )
      if (/\b(Error|Exception)\b/.test(output))
        throw new Error(`the share did not start: ${output}`)
    },
    // The task exists: the single-task activity comes to the front without a new process.
    bringToFront: () => void adb.shell('am', 'start', '-n', ACTIVITY),
    // Not granted until now, so marking it decided does not end the app.
    refuseMicrophone: () => {
      adb.shell(
        'pm',
        'set-permission-flags',
        PACKAGE,
        MICROPHONE,
        'user-set',
        'user-fixed',
      )
    },
  }
}

/** The package of the resumed activity in the output of `dumpsys activity activities`. */
export function frontPackage(dump: string): string | undefined {
  return /ResumedActivity:? ActivityRecord\{\S+ \S+ ([\w.]+)\//.exec(dump)?.[1]
}

/** How many of the newest log lines a failure keeps, per question. */
const LOG_LINES = 500

/** How long one `logcat` question may take; the buffer is small, a longer wait means a stuck adb. */
const LOG_LIMIT_MS = 15_000

/**
 * The log of a failed phone scenario in one text: the app's process first, then the device's
 * warnings and errors. Each part says when it is empty or could not be read, so a missing line is
 * never mistaken for a missing capture (a process that was already gone leaves the first part
 * empty). The newest `LOG_LINES` of each part are kept here, after the filter: `logcat -t` counts
 * before a priority filter, and would let newer informational lines push the warnings out.
 */
export function logTail(
  ofProcess: string | Error,
  warnings: string | Error,
): string {
  const part = (title: string, dump: string | Error): string => {
    if (dump instanceof Error) {
      return `== ${title} (not available) ==\n${dump.message.split('\n')[0]}\n`
    }
    const all = dump
      .split('\n')
      .map((line) => line.trimEnd())
      .filter((line) => line !== '' && !line.startsWith('---------'))
    const lines = all.slice(-LOG_LINES)
    const shown =
      lines.length === all.length
        ? `${lines.length} lines`
        : `the newest ${lines.length} of ${all.length} lines`
    return `== ${title} (${shown}) ==\n${lines.length === 0 ? '(nothing)' : lines.join('\n')}\n`
  }
  return `${part('the app process', ofProcess)}\n${part('warnings and errors of the device', warnings)}`
}

/** The entries of `logcat -b crash` output, without its section headers. */
export function crashLines(dump: string): string[] {
  return dump
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '' && !line.startsWith('---------'))
}

/** The titles of the app's notifications in the output of `dumpsys notification --noredact`. */
export function notificationTitles(dump: string): string[] {
  return dump
    .split('NotificationRecord(')
    .filter((record) => record.includes(`pkg=${PACKAGE}`))
    .flatMap((record) => {
      const title = /android\.title=String \((.*)\)/.exec(record)
      return title === null ? [] : [title[1]!]
    })
}

/** The flags of the app's window, as `dumpsys window` lists them (`fl=… SECURE …`). */
function windowFlags(adb: Adb): string {
  const dump = adb.shell('dumpsys', 'window', 'windows')
  const start = dump.search(new RegExp(`Window\\{[^}]*${PACKAGE}`))
  if (start === -1) return ''
  const rest = dump.slice(start)
  const next = rest.slice(1).search(/\n\s*Window #/)
  const block = next === -1 ? rest : rest.slice(0, next + 1)
  return block.match(/fl=[^\n]*/)?.[0] ?? ''
}
