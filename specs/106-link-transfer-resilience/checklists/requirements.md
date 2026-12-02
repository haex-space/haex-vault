# Specification Quality Checklist: Linking shows what it does, and survives a standby

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-02
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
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

- The operator's either/or in item 4 (background or pause-and-continue) is decided by the operator's own reasoning
  (iOS needs pause-and-continue): the baseline is pause-and-continue, the Android foreground service is optional
  (FR-016) and its stage is left to the plan.
- SC-004 has no fixed MB/s: the cause of the slow transfer on one network is unmeasured, so the plan fixes the
  figure after its first measurement. This is stated in Assumptions, not left as a marker.
- The spec names iroh-Relay, Nostr-Relay and the file sync because they are the product's vocabulary; it names no
  code structure except `Change::wire_size` in an assumption, to say which size is meant.
- SC-003 and SC-005 are measured by two-device tests with a cut connection; SC-005 on a phone needs the manual
  quickstart check, as the e2e rig has no standby.
