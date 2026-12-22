// What the command passes to the scenario files through the environment (see the README), read once.
import { toTools } from './preflight.ts'
import type { Tools } from './preflight.ts'
import type { E2EEnv } from './scenario-types.ts'

/** Read what the command passes to the scenario files. */
export function readEnv(source: NodeJS.ProcessEnv = process.env): E2EEnv {
  const need = (key: string): string => {
    const value = source[key]
    if (value === undefined || value === '') {
      throw new Error(
        `${key} is not set: scenarios are started by "pnpm test:e2e", not run on their own`,
      )
    }
    return value
  }
  const closeBehavior = need('E2E_CLOSE_BEHAVIOR')
  if (closeBehavior !== 'exit' && closeBehavior !== 'relaunch') {
    throw new Error(
      `E2E_CLOSE_BEHAVIOR must be exit or relaunch, got ${closeBehavior}`,
    )
  }
  const platform = source.E2E_PLATFORM ?? 'linux'
  if (platform !== 'linux' && platform !== 'android') {
    throw new Error(`E2E_PLATFORM must be linux or android, got ${platform}`)
  }
  const timeScale = Number(source.E2E_TIME_SCALE ?? '1')
  if (!Number.isFinite(timeScale) || timeScale <= 0)
    throw new Error('E2E_TIME_SCALE must be a positive number')
  return {
    runDir: need('E2E_RUN_DIR'),
    app: need('E2E_APP'),
    closeBehavior,
    // An Android run has the Linux tools only where this machine can run the other devices of a
    // group (stage 2); without them a Linux device fails at its start with what is missing.
    tools:
      platform === 'android'
        ? linuxToolsOrNone(source.E2E_TOOLS)
        : toTools(JSON.parse(need('E2E_TOOLS'))),
    scenarioTimeoutMs: Number(source.E2E_SCENARIO_TIMEOUT_MS ?? '60000'),
    timeScale,
    marker: need('HAEX_E2E_RUN'),
    keep: source.E2E_KEEP === '1',
    requireEnvironment: source.E2E_REQUIRE_ENVIRONMENT === '1',
    android:
      platform === 'android'
        ? {
            serial: need('ANDROID_SERIAL'),
            chromedriver: need('E2E_CHROMEDRIVER'),
            linuxApp: source.E2E_LINUX_APP || undefined,
          }
        : undefined,
  }
}

/** Linux tools an Android run does not have; a Linux device started with them fails at once. */
const NO_LINUX_TOOLS: Tools = {
  tauriDriver: 'tauri-driver (not available in this Android run)',
  webKitWebDriver: 'WebKitWebDriver (not available in this Android run)',
  xvfbRun: 'xvfb-run (not available in this Android run)',
}

function linuxToolsOrNone(found: string | undefined): Tools {
  try {
    return toTools(JSON.parse(found || '{}'))
  } catch {
    return NO_LINUX_TOOLS
  }
}
