---
name: speckit-design-plan
description: Name the existing UI building blocks a feature reuses, extends or adds, before planning
compatibility: Requires spec-kit project structure with .specify/ directory
metadata:
  author: haexmas
  source: design:commands/speckit.design.plan.md
---

# Check the feature's UI against DESIGN.md

Runs before `/speckit-plan`. Its result is a list the plan must contain.

## User Input

```text
$ARGUMENTS
```

## Steps

1. **Does this feature touch the interface?** Read the specification of the
   current feature. If nothing in it is seen or operated by a user (a CLI
   flag, a background job, an API, a refactoring), output exactly

   ```text
   design: this feature has no user-facing UI, nothing to check.
   ```

   and stop. Do nothing else.

2. **Is there a design document?** If `DESIGN.md` is missing at the repository
   root, run `/speckit-design-init` first and continue when it has been
   written.

3. **Read** `DESIGN.md` and the document it names under `Extends`.

4. **Match the feature to what exists.** For every screen, dialog and control
   the specification asks for, look in the shared components and layouts that
   `DESIGN.md` lists, and in the code where they live, and sort it into one of
   three lists:

   - **Reused as it is**: the component or layout and its path.
   - **Extended**: the component or layout, its path, and the one variant,
     state or option it gains. Prefer this over a new building block whenever
     an existing one covers most of the need.
   - **New**: what it is, why nothing existing can be extended to cover it,
     where in the shared components it will live, and the line it adds to
     `DESIGN.md`. A new building block never lives inside a page.

   Check the feature's feedback (success, error, wrong input, loading, empty)
   against the section "Interaction and feedback" the same way.

5. **Stop for the operator** when the feature needs something `DESIGN.md`
   forbids or does not decide. State the conflict and the options; do not pick
   one.

6. **Hand over to the plan.** Output the three lists under the heading
   `## UI Building Blocks`. The plan written next MUST contain this section
   unchanged, and its tasks MUST build every "Extended" and "New" entry in the
   shared components, with the `DESIGN.md` change, before the pages that use
   them.