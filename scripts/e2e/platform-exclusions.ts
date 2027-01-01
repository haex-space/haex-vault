// Scenarios that do not run on a platform (spec 043 FR-033b, data-model.md). `excluded` is final: the
// function does not exist there (FR-016) or works differently (FR-006), and a counter case checks the
// "not available" answer. `harness-limited` records an adapter that cannot supply a test-only fixture,
// with a counter case that still exercises the product capability. `pending` runs there once the named
// stage of the plan is done; after stage 5 none is left (`PENDING_ALLOWED`).
// `pnpm check:e2e-exclusions` checks these rules.

export type Platform = 'android'

export type PlatformExclusion =
  | {
      scenario: string
      platform: Platform
      kind: 'excluded'
      /** Why, with the requirement (FR-006 or FR-016). */
      reason: string
      /** The scenario that checks the "not available" answer (or the different behaviour) instead. */
      counterCase: string
    }
  | {
      scenario: string
      platform: Platform
      kind: 'pending'
      /** The stage of the plan that makes it run (`2`, `3`, `1c`, …). */
      stage: string
      reason: string
    }
  | {
      scenario: string
      platform: Platform
      kind: 'harness-limited'
      /** Why this test fixture cannot be passed through the platform adapter. */
      reason: string
      /** A platform scenario that still exercises the product capability. */
      counterCase: string
    }

/** False from stage 5 on: every scenario then runs or is excluded for good (SC-007). */
export const PENDING_ALLOWED = false

/** The least share of the desktop scenarios that must run on Android (SC-007). */
export const MINIMUM_COVERAGE = 0.8

export const EXCLUSIONS: PlatformExclusion[] = [
  {
    scenario: 'mcp-agent',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the stand-in agent starts the `--mcp-agent` helper, which a phone does not have (FR-016, spec 021 research R12); there agents use the HTTP way with OAuth instead',
    counterCase: 'android-mcp-agent',
  },
  {
    scenario: 'extension-agent-tools-call',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the stand-in agent starts the `--mcp-agent` helper, which a phone does not have (FR-016, spec 021 research R12); the extension tools of an agent over HTTP are left to android-mcp-agent',
    counterCase: 'android-mcp-agent',
  },
  {
    scenario: 'brain-external-agent',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the stand-in agent starts the `--mcp-agent` helper, which a phone does not have (FR-016, spec 021 research R12); what an agent is offered and may call is the same Rust code as on desktop, and the HTTP way is covered by android-mcp-agent',
    counterCase: 'android-mcp-agent',
  },
  {
    scenario: 'agent-profiles',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the stand-in agents start the `--mcp-agent` helper, which a phone does not have (FR-016, spec 021 research R12); the pages of agent profiles are the same, and over HTTP an agent registers through the same dialog (android-mcp-agent)',
    counterCase: 'android-mcp-agent',
  },
  {
    scenario: 'agent-browser',
    platform: 'android',
    kind: 'excluded',
    reason:
      'a phone has no agent browser: HaexVault steers a Chromium of its own only on the desktop (FR-016, spec 065 research R13), and its stand-in agent needs the `--mcp-agent` helper',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'local-model-answer',
    platform: 'android',
    kind: 'excluded',
    reason:
      'local models are no target on a phone (operator, 2026-11-10): even the 4B models are too weak on the desktop, and the x86_64 emulator CPU lacks the AVX2, FMA and BMI2 the llama.cpp engine needs (spec 070 T040); the chat of a phone talks to a provider (FR-016)',
    counterCase: 'chat-model-search',
  },
  {
    scenario: 'model-checks-first-load',
    platform: 'android',
    kind: 'excluded',
    reason:
      'local models are no target on a phone (operator, 2026-11-10): the x86_64 emulator CPU lacks the AVX2, FMA and BMI2 the llama.cpp engine needs; the chat of a phone talks to a provider (spec 070 T040, FR-016)',
    counterCase: 'chat-model-search',
  },
  {
    scenario: 'chat-files',
    platform: 'android',
    kind: 'harness-limited',
    reason:
      'the files are given to the command by a path on the test host, which a phone cannot reach; the rig cannot produce the content address a phone picker returns',
    counterCase: 'chat-two-vaults',
  },
  {
    scenario: 'chat-note-files',
    platform: 'android',
    kind: 'harness-limited',
    reason:
      'the file is given to the command by a path on the test host, which a phone cannot reach; the rig cannot produce the content address a phone picker returns',
    counterCase: 'chat-two-vaults',
  },
  {
    scenario: 'files-split-restore',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the two-panel file browser is not offered on a phone (FR-016, spec 062 FR-021)',
    counterCase: 'files-restore',
  },
  {
    scenario: 'files-split-large',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the two-panel file browser is not offered on a phone (FR-016, spec 062 FR-021)',
    counterCase: 'files-large-folder',
  },
  {
    scenario: 'files-split-storage',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the two-panel file browser is not offered on a phone (FR-016, spec 062 FR-021)',
    counterCase: 'files-basic',
  },
  {
    scenario: 'files-split',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the two-panel file browser is not offered on a phone (FR-016, spec 062 FR-021)',
    counterCase: 'files-basic',
  },
  {
    scenario: 'extension-backend-close',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the scene starts a folder watch and a shell from the backend, which a phone does not offer (FR-016, spec 043 FR-016); the close question itself is the same',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'extension-backend-lock',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the scene starts a folder watch and a shell from the backend, which a phone does not offer (FR-016, spec 043 FR-016); closing the vault itself is covered by `lock-while-streaming`',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'cli-tools-codex-untested',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'cli-tools-install',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'cli-tools-untested',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'cli-tools-update',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'provider-accounts-two-devices',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'provider-views',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'provider-add',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'abacus-connect',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'provider-accounts',
    platform: 'android',
    kind: 'excluded',
    reason:
      'CLI delegates and their tools are not offered on a phone (spec 043 FR-016, spec 094 FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'browser-bridge',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the External Bridge for browser extensions is not offered on a phone (FR-016, spec 049 FR-043)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'extension-files',
    platform: 'android',
    kind: 'excluded',
    reason:
      'free file paths and folder watching do not exist on Android (FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'extension-file-streams',
    platform: 'android',
    kind: 'excluded',
    reason:
      'streams a file at a free path, which does not exist on Android (FR-016); a document streams with spec 109 stage C',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'extension-file-streams-measure',
    platform: 'android',
    kind: 'excluded',
    reason:
      'measures streams of files at free paths on a desktop, which do not exist on Android (FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'extension-dev-mode',
    platform: 'android',
    kind: 'excluded',
    reason:
      'loads an extension from a project folder, which needs a folder path (FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'extension-encrypted-device',
    platform: 'android',
    kind: 'excluded',
    reason:
      'an extension reaches an encrypted folder on the device only by file access to its place, and there are no free paths on Android (FR-016)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'relaunch-after-lock',
    platform: 'android',
    kind: 'excluded',
    reason:
      'closing the vault ends the app on Android; there is no relaunch (FR-006)',
    counterCase: 'lock-twice',
  },
  {
    scenario: 'sync-link-pause',
    platform: 'android',
    kind: 'harness-limited',
    reason:
      "the scenario holds the pages of the main device back with a variable of the debug build (HAEX_E2E_LINK_PAGE_DELAY_MS), and the main device is the group's first device, which runs on the phone, where the rig passes no variable; a phone in standby stays a manual check (spec 106 T072)",
    counterCase: 'sync-link',
  },
  {
    scenario: 'sync-link-restart',
    platform: 'android',
    kind: 'harness-limited',
    reason:
      'the same variable as sync-link-pause, which the app on the phone does not get (spec 106)',
    counterCase: 'sync-link',
  },
  {
    scenario: 'selftest-extension',
    platform: 'android',
    kind: 'excluded',
    reason:
      'the suite of the test extension streams files at free paths, which do not exist on Android (FR-016); there its checks are not applicable (spec 111 T048)',
    counterCase: 'android-not-available',
  },
  {
    scenario: 'selftest-published-vault',
    platform: 'android',
    kind: 'harness-limited',
    reason:
      "the scenario imports the vault that CI built from a file path of the runner, and `import_instance` on a phone takes the file only from the system's file dialog; the published vault on a phone stays a manual check (spec 111 T064)",
    counterCase: 'selftest-run',
  },
]

/** The entries of `platform`, by scenario. */
export function exclusionsFor(
  platform: Platform,
  entries: PlatformExclusion[] = EXCLUSIONS,
): Map<string, PlatformExclusion> {
  return new Map(
    entries
      .filter((entry) => entry.platform === platform)
      .map((entry) => [entry.scenario, entry]),
  )
}
