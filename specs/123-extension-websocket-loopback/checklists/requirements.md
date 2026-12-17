# Specification Quality Checklist: WebSocket and loopback targets for the `web` permission

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-17
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs) — beyond the contract level that the neighbouring specs
      (017, 109, 110) use: bridge calls, error codes and the names of existing permission kinds
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders — as far as a permission and bridge contract allows; the user stories are plain
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain (both answered by the operator, 2026-12-17)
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

- Items marked incomplete require spec updates before `/speckit-clarify` or `/speckit-plan`.
- Finding from the code (`main` at `d31282ea6`): `web.rs` never looks at the address a name resolves to, so loopback was
  reachable through any grant whose name resolves there. US3 closes this for new and stored grants alike (operator, option A).
- Spec 110's WebAssembly backend gets no WebSocket calls (operator, option A); the exception is written into FR-020.
