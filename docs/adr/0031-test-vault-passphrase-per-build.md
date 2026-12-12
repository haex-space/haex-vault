# The published test vault uses a build-generated passphrase

Status: accepted
Date: 2026-12-11

## Context

The device self-test (spec 111) runs in a vault that is known to hold nothing of a person: the published test vault. Anyone
must be able to open the published artifact, so its passphrase travels with that artifact. Constitution principle I
forbids committing "passwords, encrypted secret blobs and other key material", including public test credentials.

## Decision

**Each build generates a passphrase for its published test vault. The passphrase is delivered only with the matching
vault artifact; neither it nor the encrypted vault file is committed to git.**

- The passphrase is generated during the build and is never written to tracked source or logs. It accompanies the vault
  only in the same workflow or release artifact, so anyone downloading that artifact can open it.
- The vault content is deterministic from a public seed, while its encryption and passphrase are build-specific.
  `src-tauri/examples/build_test_vault.rs` (planned, spec 111 T016) builds it, and a CI job (planned, T017) will check
  that its content fingerprint equals the constant in the app and upload the vault with its passphrase as one artifact.
  The release attaches that artifact. Both land with stage B (PR B); until then this is the rule they are built to.
- The app recognises the vault by its identity and by the fingerprint of its entries, never by the passphrase.

Principle I applies to every password and key, whether or not its associated data is public.

## Consequences

- The tasks that build and publish the vault (spec 111, stage B) follow this ADR.
- No fixed test password is recorded in source, documentation or workflow configuration.
- The operator confirmed the approach through research R3 of spec 111.
