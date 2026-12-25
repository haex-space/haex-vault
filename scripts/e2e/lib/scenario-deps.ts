// What a scenario run is wired to on this machine: the instance of the app on Linux or on the Android
// device, the hosts of a group and the capture of a failure.
import { join } from 'node:path'
import { startInstance } from './instance.ts'
import { captureFailure } from './artifacts.ts'
import { createLinuxHost } from './platform/linux.ts'
import { createAdb } from './platform/adb.ts'
import { createAndroidHost, startAndroidInstance } from './platform/android.ts'
import type { E2EEnv, RunDeps } from './scenario-types.ts'

export function runDepsFor(env: E2EEnv): RunDeps {
  const android = env.android
  const adb = android === undefined ? undefined : createAdb(android.serial)
  return {
    env,
    startInstance: (request) =>
      android !== undefined && adb !== undefined
        ? startAndroidInstance({
            adb,
            chromedriver: android.chromedriver,
            marker: request.env.marker,
            logFile: request.logFile,
            colorScheme: request.colorScheme,
            reuse: request.reuse,
            phoneScreen: request.phoneScreen,
            withoutAllFiles: request.withoutAllFiles,
            step: request.step,
          })
        : startInstance({
            app: request.env.app,
            tools: request.env.tools,
            root: request.root,
            marker: request.env.marker,
            logFile: request.logFile,
            colorScheme: request.colorScheme,
            reuse: request.reuse,
            step: request.step,
            framebufferDir: request.framebufferDir,
            signal: request.signal,
          }),
    // The devices of a group run on Linux; in an Android run one of them runs on the phone.
    createHost: (request) =>
      createLinuxHost(
        android === undefined
          ? request
          : {
              ...request,
              env: {
                ...request.env,
                app:
                  android.linuxApp ??
                  'the Linux build (not available in this Android run)',
              },
            },
      ),
    createPhoneHost:
      android !== undefined && adb !== undefined
        ? (request) =>
            createAndroidHost({
              adb,
              chromedriver: android.chromedriver,
              marker: request.env.marker,
              logDir: join(request.env.runDir, request.scenario),
            })
        : undefined,
    onFailure: (info) =>
      captureFailure({
        runDir: info.env.runDir,
        scenario: info.scenario,
        error: info.error,
        steps: info.steps,
        failedStep: info.failedStep,
        deadlineMs: info.deadlineMs,
        instances: info.instances,
        providers: info.providers,
        devices: info.devices,
      }),
  }
}
