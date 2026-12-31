// What `pnpm worktrees test` copies out of the shared cargo target, so that the tests run without
// the build lock: cargo would start its test binaries from that target one after another, and a
// build in another worktree replaces those not yet started. On btrfs the copies are reflinks, which
// take neither time nor space (the binaries of this repository are some 90 GB together).
import {
  constants,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readlinkSync,
  rmSync,
  symlinkSync,
} from 'node:fs'
import { dirname, isAbsolute, join, relative } from 'node:path'

/** The parts read of `cargo nextest list --list-type binaries-only --message-format json`. */
export interface BinariesList {
  'rust-build-meta': {
    'target-directory': string
    'base-output-directories': string[]
    'non-test-binaries': Record<string, { path: string }[]>
    'build-script-out-dirs': Record<string, string>
    'linked-paths': string[]
  }
  'rust-binaries': Record<string, { 'binary-path': string }>
}

/** The options of the build that take their value as the next argument. */
const WITH_VALUE = new Set(
  '-p --package --exclude --test --bin --example --bench --features -F -j --jobs --cargo-profile --target --config -Z --color --target-dir --build-jobs --profile -P --message-format --lockfile-path'.split(
    ' ',
  ),
)

/** `<build arguments> -- <arguments of nextest run>`. */
export function splitArguments(args: string[]): {
  build: string[]
  run: string[]
} {
  const end = args.indexOf('--')
  const build = end === -1 ? args : args.slice(0, end)
  // A test name there would be ignored and the whole suite would run.
  const name = build.find(
    (a, i) => !a.startsWith('-') && !WITH_VALUE.has(build[i - 1] ?? ''),
  )
  if (name !== undefined)
    throw new Error(`test names go after --: pnpm worktrees test -- ${name}`)
  return { build, run: end === -1 ? [] : args.slice(end + 1) }
}

/** The files and folders a run needs, relative to the target directory. */
export function snapshotPaths(list: BinariesList): string[] {
  const meta = list['rust-build-meta']
  const target = meta['target-directory']
  const paths = [
    ...Object.values(list['rust-binaries']).map((b) => b['binary-path']),
    ...Object.values(meta['non-test-binaries']).flatMap((all) =>
      all.map((b) => b.path),
    ),
    ...Object.values(meta['build-script-out-dirs']),
    ...meta['linked-paths'],
    // The speech libraries, where scripts/cargo-run-linux.sh looks for them.
    'sherpa-onnx-prebuilt',
    ...meta['base-output-directories'].map((d) => `${d}/sherpa-onnx-prebuilt`),
  ]
  // Shared libraries cargo and the build scripts put next to the programs.
  for (const base of meta['base-output-directories'])
    for (const folder of [base, `${base}/deps`])
      if (existsSync(join(target, folder)))
        paths.push(
          ...readdirSync(join(target, folder))
            .filter((name) => /\.so(\.\d+)*$/.test(name))
            .map((name) => `${folder}/${name}`),
        )
  const own = paths.map((p) => (isAbsolute(p) ? relative(target, p) : p))
  // What lies outside the target stays where it is.
  const inside = [...new Set(own)].filter(
    (p) => p !== '' && !p.startsWith('..'),
  )
  return inside.filter((p) => !inside.some((o) => p.startsWith(`${o}/`)))
}

/** `cpSync` of a folder copies the data although asked for a reflink, so file by file. */
function copy(from: string, to: string): void {
  const stats = lstatSync(from)
  if (stats.isSymbolicLink()) {
    symlinkSync(readlinkSync(from), to)
  } else if (stats.isDirectory()) {
    mkdirSync(to, { recursive: true })
    for (const name of readdirSync(from)) copy(join(from, name), join(to, name))
  } else {
    copyFileSync(from, to, constants.COPYFILE_FICLONE)
  }
}

/** Copies what `list` names into `destination`, as reflinks where the file system has them. */
export function takeSnapshot(list: BinariesList, destination: string): void {
  const target = list['rust-build-meta']['target-directory']
  for (const path of snapshotPaths(list)) {
    if (!existsSync(join(target, path))) continue
    mkdirSync(dirname(join(destination, path)), { recursive: true })
    copy(join(target, path), join(destination, path))
  }
}

/** Removes the snapshots of runs whose process is gone; each folder is named by its process id. */
export function removeAbandoned(runs: string): void {
  if (!existsSync(runs)) return
  for (const name of readdirSync(runs)) {
    if (!/^\d+$/.test(name)) continue
    try {
      process.kill(Number(name), 0)
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ESRCH')
        rmSync(join(runs, name), { recursive: true, force: true })
    }
  }
}
