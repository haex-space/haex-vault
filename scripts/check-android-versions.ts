// `pnpm check:android-versions` (spec 043, research R15): the CI sets up its own Android
// environment instead of the Nix devShell, so this check keeps both on the same versions. The
// devShell is the source: `.devshell/packages.nix` (SDK platforms, build tools, NDK) and
// `.devshell/rust-toolchain.toml` (Rust channel and Android targets), both delivered by the atoms
// molecule `haex-vault`. Every workflow that installs SDK packages must name exactly the devShell's
// packages, the same Rust channel, and only Android targets the devShell has.
import assert from 'node:assert/strict'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { test } from 'node:test'

interface AndroidVersions {
  platforms: string[]
  buildTools: string[]
  ndk: string[]
  rustChannel: string | null
  rustTargets: string[]
}

const sorted = (values: Iterable<string>): string[] =>
  [...new Set(values)].sort()

const quotedList = (text: string, name: string): string[] => {
  const list = new RegExp(`${name}\\s*=\\s*\\[([^\\]]*)\\]`).exec(text)
  return list ? [...list[1]!.matchAll(/"([^"]+)"/g)].map((m) => m[1]!) : []
}

/** The versions the devShell installs. */
function fromDevshell(
  packagesNix: string,
  toolchainToml: string,
): AndroidVersions {
  const ndkVersion = /ndkVersion\s*=\s*"([^"]+)"/.exec(packagesNix)?.[1]
  return {
    platforms: sorted(quotedList(packagesNix, 'platformVersions')),
    buildTools: sorted(quotedList(packagesNix, 'buildToolsVersions')),
    ndk: ndkVersion ? [ndkVersion] : [],
    rustChannel: /channel\s*=\s*"([^"]+)"/.exec(toolchainToml)?.[1] ?? null,
    rustTargets: sorted(quotedList(toolchainToml, 'targets')),
  }
}

/** The versions a workflow installs; empty lists when it sets up no Android SDK. */
function fromWorkflow(workflow: string): AndroidVersions {
  const all = (pattern: RegExp): string[] =>
    sorted([...workflow.matchAll(pattern)].map((m) => m[1]!))
  const targets = [...workflow.matchAll(/targets:\s*([^\n#]+)/g)]
    .flatMap((m) => m[1]!.split(/[,\s]+/))
    .filter((target) => target.includes('android'))
  return {
    platforms: all(/"platforms;android-([^"]+)"/g),
    buildTools: all(/"build-tools;([^"]+)"/g),
    ndk: all(/"ndk;([^"]+)"/g),
    rustChannel: /toolchain:\s*['"]?([0-9][0-9.]*)/.exec(workflow)?.[1] ?? null,
    rustTargets: sorted(targets),
  }
}

/** What a workflow gets wrong against the devShell; empty when it matches. */
function mismatches(
  devshell: AndroidVersions,
  workflow: AndroidVersions,
): string[] {
  const problems: string[] = []
  for (const key of ['platforms', 'buildTools', 'ndk'] as const) {
    if (JSON.stringify(workflow[key]) !== JSON.stringify(devshell[key])) {
      problems.push(
        `${key}: workflow ${workflow[key].join(' ')} ≠ devShell ${devshell[key].join(' ')}`,
      )
    }
  }
  if (workflow.rustChannel !== devshell.rustChannel) {
    problems.push(
      `rust: workflow ${workflow.rustChannel} ≠ devShell ${devshell.rustChannel}`,
    )
  }
  const foreign = workflow.rustTargets.filter(
    (target) => !devshell.rustTargets.includes(target),
  )
  if (foreign.length > 0)
    problems.push(`rust targets not in the devShell: ${foreign.join(' ')}`)
  if (workflow.rustTargets.length === 0) problems.push('no Android rust target')
  return problems
}

const DEVSHELL_NIX = `
  ndkVersion = "28.2.13676358";
  android = composeAndroidPackages {
    platformVersions = [ "36" "37.0" ];
    buildToolsVersions = [ "36.0.0" "37.0.0" ];
  };`
const TOOLCHAIN = `[toolchain]
channel = "1.98.1"
targets = [
  "aarch64-linux-android",
  "x86_64-linux-android",
]`
const WORKFLOW = `
      - uses: dtolnay/rust-toolchain@master
        with:
          toolchain: 1.98.1
          targets: aarch64-linux-android, x86_64-linux-android
      - run: >-
          sdkmanager --install "platforms;android-36" "platforms;android-37.0"
          "build-tools;36.0.0" "build-tools;37.0.0" "ndk;28.2.13676358"`

test('reads the devShell versions', () => {
  assert.deepEqual(fromDevshell(DEVSHELL_NIX, TOOLCHAIN), {
    platforms: ['36', '37.0'],
    buildTools: ['36.0.0', '37.0.0'],
    ndk: ['28.2.13676358'],
    rustChannel: '1.98.1',
    rustTargets: ['aarch64-linux-android', 'x86_64-linux-android'],
  })
})

test('a workflow with the same versions matches', () => {
  assert.deepEqual(
    mismatches(fromDevshell(DEVSHELL_NIX, TOOLCHAIN), fromWorkflow(WORKFLOW)),
    [],
  )
})

test('a different NDK, Rust channel or foreign target is reported', () => {
  const devshell = fromDevshell(DEVSHELL_NIX, TOOLCHAIN)
  const drifted = WORKFLOW.replace('ndk;28.2.13676358', 'ndk;29.0.1')
    .replace('toolchain: 1.98.1', 'toolchain: 1.99.0')
    .replace('x86_64-linux-android', 'riscv64-linux-android')
  const problems = mismatches(devshell, fromWorkflow(drifted))
  assert.equal(problems.length, 3)
  assert.match(problems[0]!, /^ndk:/)
  assert.match(problems[1]!, /^rust:/)
  assert.match(problems[2]!, /riscv64-linux-android/)
})

test('a missing platform is reported', () => {
  const devshell = fromDevshell(DEVSHELL_NIX, TOOLCHAIN)
  const problems = mismatches(
    devshell,
    fromWorkflow(WORKFLOW.replace(' "platforms;android-37.0"', '')),
  )
  assert.deepEqual(problems, ['platforms: workflow 36 ≠ devShell 36 37.0'])
})

test('the CI workflows use the devShell versions', () => {
  const devshell = fromDevshell(
    readFileSync('.devshell/packages.nix', 'utf8'),
    readFileSync('.devshell/rust-toolchain.toml', 'utf8'),
  )
  const workflows = [
    '.github/workflows/android-debug-apk.yml',
    '.github/workflows/android-release.yml',
  ].filter((path) => existsSync(path))
  const android = workflows.filter((path) =>
    readFileSync(path, 'utf8').includes('sdkmanager'),
  )
  assert.ok(
    android.includes('.github/workflows/android-debug-apk.yml'),
    'android-debug-apk.yml sets up no Android SDK',
  )
  for (const path of android) {
    assert.deepEqual(
      mismatches(devshell, fromWorkflow(readFileSync(path, 'utf8'))),
      [],
      path,
    )
  }
})

// Issue #1336 (CI-4): a `dtolnay/rust-toolchain` step without `toolchain:` installs the current
// stable, so `clippy -D warnings` or `cargo fmt --check` can turn red without a code change. Every
// such step in every workflow must name the devShell's channel, not only the Android ones above.
/** The `dtolnay/rust-toolchain` steps of a workflow whose `toolchain:` is not `channel`. */
function unpinnedToolchains(workflow: string, channel: string): string[] {
  const lines = workflow.split('\n')
  const indent = (line: string): number => /^\s*/.exec(line)![0].length
  const problems: string[] = []
  lines.forEach((line, index) => {
    if (!/uses:\s*dtolnay\/rust-toolchain/.test(line)) return
    const stepIndent = indent(line)
    let toolchain: string | null = null
    for (const next of lines.slice(index + 1)) {
      if (next.trim() === '') continue
      if (indent(next) < stepIndent) break
      if (/^\s*- /.test(next) && indent(next) <= stepIndent) break
      toolchain =
        /^\s*toolchain:\s*['"]?([^'"\s#]+)/.exec(next)?.[1] ?? toolchain
    }
    if (toolchain !== channel)
      problems.push(`line ${index + 1}: toolchain ${toolchain} ≠ ${channel}`)
  })
  return problems
}

test('a rust-toolchain step without the devShell channel is reported', () => {
  const workflow = `
    steps:
      - name: Pinned
        uses: dtolnay/rust-toolchain@master
        with:
          toolchain: 1.98.1
          components: rustfmt, clippy
      - name: Floating
        uses: dtolnay/rust-toolchain@master
        with:
          components: rustfmt, clippy
      - uses: dtolnay/rust-toolchain@master
      - name: Next step
        run: echo toolchain: 1.98.1
      - uses: dtolnay/rust-toolchain@master
        with:
          toolchain: '1.97.0'`
  assert.deepEqual(unpinnedToolchains(workflow, '1.98.1'), [
    'line 9: toolchain null ≠ 1.98.1',
    'line 12: toolchain null ≠ 1.98.1',
    'line 15: toolchain 1.97.0 ≠ 1.98.1',
  ])
})

test('every workflow pins the Rust toolchain to the devShell channel', () => {
  const channel = fromDevshell(
    '',
    readFileSync('.devshell/rust-toolchain.toml', 'utf8'),
  ).rustChannel
  assert.ok(channel, '.devshell/rust-toolchain.toml names no channel')
  for (const name of readdirSync('.github/workflows')) {
    if (!/\.ya?ml$/.test(name)) continue
    const path = `.github/workflows/${name}`
    assert.deepEqual(
      unpinnedToolchains(readFileSync(path, 'utf8'), channel),
      [],
      path,
    )
  }
})

// Spec 106 FR-020 (T091): Android 17 (targetSdk 37) drops the local network traffic of an app that
// does not declare `ACCESS_LOCAL_NETWORK`, so a link on one Wi-Fi would silently go through the
// relay. The manifest lives in `src-tauri/gen/android`, which a regeneration can overwrite.
const LOCAL_NETWORK = 'android.permission.ACCESS_LOCAL_NETWORK'

const targetSdk = (gradle: string): number | null => {
  const value = /targetSdk\s*=\s*(\d+)/.exec(gradle)?.[1]
  return value ? Number(value) : null
}

/** What is wrong with the manifest for this `targetSdk`; empty when it declares what it must. */
function localNetworkProblems(manifest: string, gradle: string): string[] {
  const target = targetSdk(gradle)
  if (target === null) return ['build.gradle.kts names no targetSdk']
  if (target < 37) return []
  const declared = new RegExp(
    `<uses-permission[^>]*android:name="${LOCAL_NETWORK}"`,
  ).test(manifest.replace(/<!--[\s\S]*?-->/g, ''))
  return declared
    ? []
    : [`targetSdk ${target} needs ${LOCAL_NETWORK} in AndroidManifest.xml`]
}

const GRADLE_37 = 'defaultConfig {\n  targetSdk = 37\n}'
const MANIFEST_WITH = `<manifest>
  <uses-permission android:name="${LOCAL_NETWORK}" />
</manifest>`
const MANIFEST_WITHOUT = `<manifest>
  <uses-permission android:name="android.permission.INTERNET" />
</manifest>`

test('a manifest that declares the local network permission passes', () => {
  assert.deepEqual(localNetworkProblems(MANIFEST_WITH, GRADLE_37), [])
})

test('a manifest without it fails from targetSdk 37 on', () => {
  assert.equal(localNetworkProblems(MANIFEST_WITHOUT, GRADLE_37).length, 1)
  assert.equal(
    localNetworkProblems(MANIFEST_WITHOUT, GRADLE_37.replace('37', '38'))
      .length,
    1,
  )
})

test('an older targetSdk needs no local network permission', () => {
  assert.deepEqual(
    localNetworkProblems(MANIFEST_WITHOUT, GRADLE_37.replace('37', '36')),
    [],
  )
})

test('a commented-out declaration does not count', () => {
  const commented = `<manifest>\n  <!-- <uses-permission android:name="${LOCAL_NETWORK}" /> -->\n</manifest>`
  assert.equal(localNetworkProblems(commented, GRADLE_37).length, 1)
})

test('the Android manifest declares the local network permission', () => {
  assert.deepEqual(
    localNetworkProblems(
      readFileSync(
        'src-tauri/gen/android/app/src/main/AndroidManifest.xml',
        'utf8',
      ),
      readFileSync('src-tauri/gen/android/app/build.gradle.kts', 'utf8'),
    ),
    [],
  )
})
