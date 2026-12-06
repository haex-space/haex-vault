---
id: ui-design
kind: constitution_fragment
atom_source: ui-design
tags: [ui, ux, design, components, reuse, consistency]
---
# Principle: one design document, shared building blocks

**Status**: Opt-in through molecule `com.github.haexmas.atoms.ui-design`.
**Applies to**: agents that write or change anything a user sees or operates.

## Rule

`DESIGN.md` at the repository root describes how this project's interface
looks and behaves: its colour roles, components and their states, layouts and
feedback. The interface is built from the building blocks it names, so that a
button, a field or a page layout exists once and looks and behaves the same
everywhere.

- Before writing or changing user-facing UI, you MUST read `DESIGN.md` and the
  document it names under `Extends`.
- When `DESIGN.md` does not exist yet, you MUST create it with
  `/speckit-design-init` before the UI work, not after it.
- You MUST use the components, layouts and tokens `DESIGN.md` names. You MUST
  NOT write a raw element, a local copy or a slightly different variant where
  a listed building block covers the need.
- When an existing building block covers most of the need, you MUST extend it
  (one more variant, state or option) rather than add a second one beside it.
- A building block that is missing MUST be added to the shared components and
  to `DESIGN.md` in the same change, and only then used. It MUST NOT be built
  inside a page.
- `DESIGN.md` names tokens, components and layouts; you MUST NOT write a
  colour, length or duration into it that the code already defines.
- When the task needs something `DESIGN.md` forbids or does not decide, stop
  and ask the operator. Do not settle it in one feature.
- Before handing off UI work, you SHOULD run the commands `DESIGN.md` lists
  under "Checks".
