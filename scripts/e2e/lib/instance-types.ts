// The shapes of an instance of the application: the colour scheme it runs under, what starts one, what
// only a phone adds and what a scenario can do with a running one.
import type { Tools } from './preflight.ts'
import type { ContactControls } from './platform/android-contacts.ts'
import type { Page, StepRecorder } from './page.ts'

export type ColorScheme = 'light' | 'dark'

export interface StartInstanceOptions {
  /** The application under test, as given. */
  app: string
  tools: Tools
  /** The instance root. It is created here and removed by whoever owns the scenario. */
  root: string
  marker: string
  /** Driver, webview driver and application output goes here. */
  logFile: string
  colorScheme?: ColorScheme
  /** A fresh instance over the data of an earlier one. */
  reuse?: boolean
  /** How long the driver and the session may take to come up. */
  startLimitMs?: number
  parentEnv?: NodeJS.ProcessEnv
  /** Records a timeline entry on the scenario that started this instance. Default: does nothing. */
  step?: StepRecorder
  /** Keeps the screen's current XWD image at `<framebufferDir>/Xvfb_screen0` (research R11, T068). */
  framebufferDir?: string
  /** Ends the start: what it started is stopped, and it rejects instead of handing out the instance. */
  signal?: AbortSignal
}

/**
 * What only a phone has (spec 043, the Android scenarios): its system gestures, its screen and the
 * system's hand on the app's process. The platform layer provides it; a desktop instance has none.
 */
export interface PhoneControls extends ContactControls {
  /** The system's back gesture. */
  back(): void
  /** Sends the app to the background and lets the system end its process, as under memory pressure. */
  killInBackground(): void
  /** Whether the system keeps the window out of screenshots and recordings. */
  screenProtected(): boolean
  /**
   * Sets the answer to the system's notification permission as if the person had given it: allowed,
   * or refused for good (the system then asks no more).
   */
  allowNotifications(allowed: boolean): void
  /** Refuses the microphone for good, as the person's second "Don't allow" does (FR-029). */
  refuseMicrophone(): void
  /**
   * Grants or takes a runtime permission as the person does in the system's settings. Taking one
   * ends a running app.
   */
  setPermission(permission: string, granted: boolean): void
  /** The home gesture: the app goes to the background and stays alive. */
  home(): void
  /** Gives "Zugriff auf alle Dateien" as the person does in the system's settings (spec 044 FR-039). */
  allowAllFiles(): void
  /** The package whose activity is in front, e.g. the system's settings. */
  frontPackage(): string | undefined
  /** Whether this application's activity is in front. */
  appInFront(): boolean
  /** The line of the system's activity dump that names the resumed activity, for a failure message. */
  frontDetail(): string
  /**
   * Opens a link the way another app does (`am start -a VIEW -d <url>`); the system hands it to the
   * app that registered for its scheme (spec 060 FR-018a), which may be running or not.
   */
  openLink(url: string): void
  /**
   * Shares a file to the app the way a share sheet does (`am start -a SEND -t <mime>` with the
   * address as the stream and the read permission granted), so a pass file, a PDF or a picture
   * arrives as from another app (spec 092, FR-037). `uri` is a `content:` address of another app's
   * provider: the app refuses `file:` addresses and those of its own providers.
   */
  shareContent(uri: string, mime: string): void
  /** The app's task to the front again, as the person does by tapping it among the recent apps. */
  bringToFront(): void
  /** The titles of the app's notifications the system shows now. */
  notificationTitles(): string[]
  /** What the app's process `pid` left in the system's crash log, e.g. an abort while it ended. */
  crashLines(pid: number): string[]
  /**
   * What the app wrote to the system's log (`logcat`): every line of its process `pid`, then the
   * warnings and errors of the whole device as far as they were kept. The failure material of a
   * phone scenario, which has no `driver.log` of the app itself.
   */
  logTail(pid: number): string
  /**
   * Makes the app's loopback `port` reachable on this machine at the same port, so a client here
   * names the same `Host` (spec 021 HTTP way); returns the call that ends it.
   */
  reachAppPort(port: number): () => void
}

export interface Instance extends Page {
  root: string
  /** Files currently staged for a share or Wallet import in this desktop instance. */
  sharedFileCopies(): string[]
  marker: string
  logFile: string
  ports: { driver: number; native: number }
  driverPid: number
  /** The pid of the application process this instance started. */
  pid: number
  screenshot(callLimitMs?: number): Promise<Buffer>
  alive(): boolean
  /** End the session and everything the instance started. Safe to call more than once. */
  stop(): Promise<void>
  /** Records a timeline entry on the scenario that started this instance (used by scripts/e2e/lib/flows.ts). */
  step: StepRecorder
  /** Present when the instance runs on a phone. */
  phone?: PhoneControls
}
