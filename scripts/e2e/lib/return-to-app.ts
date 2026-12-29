import type { PhoneControls } from './instance-types.ts'
import type { ScenarioContext } from './scenario-types.ts'

/** How long a back key gets to bring HaexVault to the front before the next try. */
const BACK_AGAIN_MS = 3_000
/** How often the back key is pressed before coming back through the app's task. */
const BACK_PRESSES = 2
const HAEX = 'space.haex.vault'

/**
 * Comes back to HaexVault from a page of the system's settings, and says which way it took, for the
 * report. The settings may open in two steps, a forwarding screen and then the page; a back key
 * pressed between the two is lost and the page stays. Like a person, press it again while HaexVault
 * is not back in front, and after the last press come back through the app's task (on the CI emulator
 * the page sometimes stayed in front although the key was pressed every few seconds).
 */
export async function returnFromSystemPage(
  ctx: Pick<ScenarioContext, 'waitFor'>,
  phone: PhoneControls,
): Promise<string> {
  let pressedAt = 0
  let presses = 0
  let throughTask = false
  try {
    await ctx.waitFor(
      'HaexVault in front again',
      () => {
        if (phone.frontPackage() === HAEX) return Promise.resolve(true)
        if (performance.now() - pressedAt > BACK_AGAIN_MS) {
          if (presses < BACK_PRESSES) {
            phone.back()
            presses += 1
          } else {
            phone.bringToFront()
            throughTask = true
          }
          pressedAt = performance.now()
        }
        return Promise.resolve(false)
      },
      { timeoutMs: 20_000 },
    )
  } catch (error) {
    throw new Error(
      `${(error as Error).message}; in front: ${phone.frontPackage()}, ${phone.frontDetail()}`,
      { cause: error },
    )
  }
  return throughTask
    ? `back through the app's task: ${presses} back keys did not return`
    : `back with ${presses} back key${presses === 1 ? '' : 's'}`
}
