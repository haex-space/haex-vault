# The published test vault has a public passphrase

Status: accepted
Date: 2026-12-11

## Context

The device self-test (spec 111) runs in a vault that is known to hold nothing of a person: the published test vault. Anyone
must be able to build and open it, so its passphrase is written down. Constitution principle I forbids committing
"passwords, encrypted secret blobs and other key material", and a vault file is an encrypted blob with a password.
ADR 0012 settled the same question for test signing keys.

## Decision

**The passphrase of the published test vault is a documented public test value, and the file is never committed.**

- The passphrase protects nothing: the vault holds only entries that a public seed produces. It names its purpose in the
  text ("test vault of the device self-test, public, protects nothing"), is never used for a vault that holds anything of
  a person, and is never added to any list of trusted values.
- The file is not in git. `src-tauri/examples/build_test_vault.rs` builds it deterministically from a public seed, and a
  CI job builds it, checks that its content fingerprint equals the constant in the app, and uploads it as a workflow
  artifact. The release attaches it.
- The app recognises the vault by its identity and by the fingerprint of its entries, never by the passphrase.

Principle I keeps its full force for every vault, key and credential that protects something.

## Consequences

- The tasks that build and publish the vault (spec 111, stage B) follow this ADR.
- A second public test value of this kind follows the same pattern: a text that says it is for tests only, and no file in
  git.
- The operator confirmed the approach through research R3 of spec 111.
