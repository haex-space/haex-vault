# Agent attribution is checked per pull request; earlier history stays as it is

Status: accepted
Date: 2026-12-25

## Context

The constitution forbids commit messages that name an agent as co-author or say an agent generated the change (section
"Agent attribution and self-reference"). The rule came after the fact: 151 commits on `main` from September to November
2026 carry such trailers, the last one `647f6bffa` (2026-11-23), and the merge commit `14d9884e6` names an agent branch
in its subject (issue #1336, RULE-7). The commit hook that rejects them (`677b2c322`) runs only in clones that enable it.

## Decision

**Every pull request's own commits are checked in CI; commits already on `main` are not rewritten.** The CI job runs
`python3 .code-checks/check.py --commits <base>..<head>` over the commits a pull request adds, merge commits included
(`.github/workflows/ci.yml`, step "Check commit messages"). A commit naming an agent fails the pull request.

The trailers in the history are grandfathered. Removing them would rewrite every commit after the first of them, change
all later hashes and break every clone, tag and reference to them.

## Consequences

- New attribution cannot reach `main` through a pull request; a direct push to `main` bypasses the check, as it bypasses
  the rest of CI.
- `git log` keeps showing the old trailers. `check.py --commits` over a range that reaches back to `647f6bffa` or earlier
  reports them; start manual checks after that commit.
