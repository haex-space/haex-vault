# DESIGN.md: how [PROJECT] looks and behaves

<!--
  Written by /speckit-design-init. Rules for this document:
  - It names tokens, components and layouts. It repeats no value: a colour,
    a length or a duration lives in the code and is referred to by its name,
    so this document cannot drift from the code.
  - Every component and layout carries the path where it lives.
  - Delete a section that does not apply and say so in one line, so a reader
    knows it was decided and not forgotten.
-->

**Extends**: [path or package of the design document this project builds on, or "none"]

<!-- When this project extends another design document, every section below
     holds only what this project adds or does differently. -->

## 1. Character

[Two or three sentences: what the interface feels like and what it is for.
What colour and emphasis mean here.]

## 2. Colour and tokens

**Values live in**: [file, e.g. the theme stylesheet or the framework config]

| Token / role | Use |
| ------------ | --- |
| [name]       | [what it marks; when not to use it] |

[State colours: destructive, error, success, warning. Whether a literal colour
or a palette class is ever allowed, and where.]

## 3. Typography

[Font, the size steps in use and what each is for, weights.]

## 4. Components

**Shared components live in**: [directory or package]

| Component | Use it for | Variants | States and behaviour | Path |
| --------- | ---------- | -------- | -------------------- | ---- |
| [Button]  | [every action] | [default, secondary, ghost, destructive] | [hover, focus, disabled, loading; destructive turns red on hover] | [path] |

Raw elements that must not appear outside the shared components: [e.g.
`<button>`, `<input>`, `<select>`], because [the component above] exists.

**A missing building block is added to the shared components and to this table
first, then used.** It is not built locally in a page.

## 5. Layouts

| Layout | Use it for | Regions | Path |
| ------ | ---------- | ------- | ---- |
| [name] | [which pages] | [header, sidebar, content, …] | [path] |

[Spacing and radius steps, maximum content width, breakpoints and what changes
at each.]

A page uses one of these layouts and defines no outer structure of its own.

## 6. Interaction and feedback

- **Success**: [where a successful action shows: the changed state, a toast, …]
- **Error of an action**: [toast, inline, dialog; who may retry]
- **Wrong input**: [where and when a field shows it]
- **Loading and empty**: [skeleton, spinner, empty-state text]
- **Destructive action**: [confirmation or undo]
- **Keyboard and focus**: [focus ring, tab order, shortcuts]

## 7. Do and don't

- Do: [rule]
- Don't: [rule]

## 8. Exceptions

| Place | What it may do differently | Why |
| ----- | -------------------------- | --- |
| [path] | [rule it is exempt from] | [reason] |

## 9. Checks

[The command that verifies these rules mechanically, e.g. a lint or a design
check, and what it covers. "None yet" is an answer; then name the rule that
most needs one.]
