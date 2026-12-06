---
name: speckit-design-init
description: 'Create or amend DESIGN.md: colours, components and their behaviour, layouts, feedback'
compatibility: Requires spec-kit project structure with .specify/ directory
metadata:
  author: haexmas
  source: design:commands/speckit.design.init.md
---

# Create or amend the project's DESIGN.md

## User Input

```text
$ARGUMENTS
```

Consider the user input before proceeding (if not empty).

## Goal

`DESIGN.md` at the repository root is the one description of how this
project's interface looks and behaves. Agents read it before any UI work, so
that a button, an input or a page layout is built once and reused instead of
being written again, slightly differently, in every feature.

This command writes that document. It changes no application code.

## Steps

1. **Existing document.** If `DESIGN.md` already exists, read it and amend it:
   keep what is decided, add or correct only what the user input or the
   findings below call for. Never start over.

2. **What the project builds on.** Find out whether the interface comes from a
   shared layer that has a design document of its own (a UI package in the
   workspace or among the dependencies, a framework layer, a component
   library). If it does, set `Extends` to that document and record below only
   what this project adds or does differently. Copy none of its rules.

3. **Take inventory of the code.** Before asking anything, read what exists:
   - where colours, spacing and radius are defined, and which tokens exist;
   - the shared components, their variants and their states;
   - the page layouts;
   - how success, errors, wrong input, loading and empty states are shown.

   While reading, collect **inconsistencies**: the same role solved in more
   than one way. Give each one with its places, for example "four delete
   buttons, two turn red on hover (`a.vue:12`, `b.vue:40`), two do not
   (`c.vue:8`, `d.vue:77`)". A project without any UI code yet has no
   inventory; say so and go on.

4. **Let the operator decide.** Ask only what the code cannot answer:
   - for each inconsistency, which way is the rule;
   - for each section of the template the code says nothing about, what the
     rule is.

   Ask in small batches, most consequential first, and offer the answer the
   inventory suggests as the default. Do not invent a rule the operator has
   not confirmed; write `[OPEN: question]` instead.

5. **Write `DESIGN.md`** from
   `.specify/extensions/design/templates/design-template.md`, following the
   rules in its opening comment: name tokens, components and layouts with
   their paths, and repeat no value that lives in the code.

6. **Report**:
   - the path of the document and whether it was created or amended;
   - every `[OPEN: …]` that is left;
   - the inconsistencies that are now decided but still wrong in the code, as
     a list of places. Fixing them is a separate change, not part of this
     command.