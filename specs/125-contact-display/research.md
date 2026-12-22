# Research: Readable Contact Names

## Deterministic name source

- **Decision**: Derive a stable readable given-name and family-name pair directly from the 32-byte vault public key, using a fixed in-app vocabulary and no network lookup.
- **Rationale**: The same address must resolve consistently across views and sessions, including when a contact is not yet in the user's address book. A fixed local vocabulary avoids relay availability and changing remote profile data.
- **Alternatives considered**: Nostr profile-name lookup (mutable and network-dependent); showing an npub prefix (not readable); randomly assigned names (not reproducible).

## Existing code to extend

- **Decision**: Extend `src-tauri/src/contacts/share/name.rs::name_for` and reuse its existing `NameParts` result for outgoing cards and contact name resolution.
- **Rationale**: It already owns the rule that turns contact name parts and a vault identity into the name carried by a contact share. Extending it avoids a second Rust naming policy.
- **Alternatives considered**: A parallel name generator in Vue or a new share-only fallback. Both risk differing names across backend, onboarding, import and file-browser views.

## Saved contact data

- **Decision**: Store generated names in existing given-name and family-name fields only when the contact has no user-provided name. Keep the own contact's fixed “Ich” presentation and allow its generated name parts to be replaced through first-open onboarding or the contact editor.
- **Rationale**: The fields already sync as contact data and are editable in the existing UI. No schema or user-facing control is needed.
- **Alternatives considered**: Storing a separate generated label (duplicates contact data); deriving labels only in the file browser (leaves the contact overview and editor without the name fields).

## First-open onboarding

- **Decision**: The first-open flow treats a generated own-contact name as an editable default, not as evidence that the user has already supplied a real name. It pre-fills the existing first-open fields and retains the current once-per-vault decision flow.
- **Rationale**: Persisting the generated pair when the vault is created must not suppress the user's existing opportunity to enter a real name on first open.
- **Alternatives considered**: Leaving the fields blank (does not show the generated name); treating generated values as user-entered (silently removes the onboarding edit opportunity).

## Existing contacts

- **Decision**: Contact reads and file-browser projections must supply the deterministic pair for legacy address-bearing contacts with no user name, while new own contacts and imported contacts seed the existing name fields at creation/acceptance.
- **Rationale**: Existing contacts should gain readable names without replacing values a user has entered. Creation and import can persist the default immediately; read projections cover old rows.
- **Alternatives considered**: A broad database rewrite that fills every contact row regardless of identity (could assign names to contacts without a vault address); leaving old contacts on the npub fallback.

## UI design

- **Decision**: Reuse current contact name fields, first-open sheet, import preview, contact overview, and file-browser sharing controls. Extend `SettingsMultiSelect` with an explicit empty-selection behavior for the share recipient picker while keeping its current “all” behavior for filters.
- **Rationale**: The existing multi-select supports the required recipient and contact-filter interactions; the share dialog separately keeps per-recipient access levels editable.
- **Alternatives considered**: A new selector or per-contact share view (duplicates current UI and adds a separate place to find shares).
