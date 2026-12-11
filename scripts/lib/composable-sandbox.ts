// The sandbox the frontend check scripts run real source files in: a file is transpiled to
// CommonJS once and executed in its own `new Function(...)` scope, with its imports and the
// auto-imports Nuxt would give it passed in. Used by the chat-state harness and by checks that run
// one composable or store on its own.

import { readFileSync } from 'node:fs'
import { dirname, resolve as resolvePath } from 'node:path'
import { fileURLToPath } from 'node:url'
import ts from 'typescript'

const repoRoot = resolvePath(dirname(fileURLToPath(import.meta.url)), '../..')

/** Same shape the page's own `useI18n()` gets — see the bare-globals list of the chat-state harness. */
export const useI18nDouble = () => ({ t: (key: string) => key })

export const CJS_OPTIONS = {
  compilerOptions: {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.CommonJS,
    esModuleInterop: true,
  },
}

const transpiledFileCache = new Map<string, string>()

function transpileFile(absPath: string): string {
  let cached = transpiledFileCache.get(absPath)
  if (cached === undefined) {
    cached = ts.transpileModule(
      readFileSync(absPath, 'utf8'),
      CJS_OPTIONS,
    ).outputText
    transpiledFileCache.set(absPath, cached)
  }
  return cached
}

/** A real composable's absolute path, for `runComposable` below or a case that needs the raw path
 * (e.g. `check-vault-lifecycle.ts` running `useErrorString` on its own, with no chat page around
 * it). */
export function composablePath(name: string): string {
  return resolvePath(repoRoot, 'src/composables', `${name}.ts`)
}

/**
 * Executes one real composable file's transpiled CommonJS output in its own
 * sandbox and returns its exports. `req` is threaded through so a composable
 * that itself imports another `~/composables/*` module (none do today, but
 * a future page split may add one) resolves the same way as the page does.
 *
 * Returns whatever `Function`'s own call signature returns (loosely typed
 * by design, like the rest of this sandbox — see `noImplicitAny` above).
 */
export function runComposable(
  absPath: string,
  req: (specifier: string) => unknown,
  autoImports: Record<string, unknown> = {},
) {
  const autoImportNames = Object.keys(autoImports)
  return new Function(
    'exports',
    'require',
    // `useModelsStore` (and `useErrorString`, which it depends on) call the
    // real ambient `useI18n()` — no `import` in their source, same as the
    // page's own macros — so it's injected here too, not just for the page.
    'useI18n',
    ...autoImportNames,
    `${transpileFile(absPath)}\nreturn exports;`,
  )({}, req, useI18nDouble, ...autoImportNames.map((name) => autoImports[name]))
}
