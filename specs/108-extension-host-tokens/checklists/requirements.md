# Specification Quality Checklist: The host tells extensions the colours (design system, step 2)

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-03
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs) — the context field `tokens`, the SDK type and the event name appear because they are the interface between the host, the SDK and the layer of spec 107; no framework or library choice is fixed
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders — the readers are the operator and the people who build extensions, same register as the other specs of this repository
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- Two corrections to the request, from reading the code: the SDK is the repository `haex-space/vault-sdk` (6.1.0), not a package of `haextension`; and haex-vault opens extensions only as tabs (`displayMode` is ignored, spec 017 FR-014), so the "native webview mode" has no delivery path in the host and is out of scope rather than untested.
- FR-016 is the one place where the spec reaches into step 3: until haex-vault renames its neutral tokens, the host translates `accent` and `sidebar-accent` when it builds the map, while omitting neutral `secondary` because `muted` already carries that value. It is a decision the plan should confirm, not an open question.
- Open for the plan: how the burst coalescing (FR-009) interacts with the existing "changed" comparison in the Rust context; where the host's copy of the name list lives and how the parity test with the layer works before the pin moves (FR-015); the SDK release path (release-please).
