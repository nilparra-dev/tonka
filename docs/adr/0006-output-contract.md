# ADR-0006: Text and JSON output are a versioned contract

Status: accepted
Date: 2026-11-11

## Context

Agents read the compact text output of `tonka` and scripts read `--json`. Once enough people use it, any visible change to the output breaks somebody (Hyrum's law). An agent that learned the format from `tonka help agents` or a skill will keep expecting it.

## Decision drivers

- Agents can rely on the format between versions.
- The format can still evolve.
- Works with existing CLI conventions and CI tools.

## Considered options

1. Treat output as free-form and change it whenever it helps.
2. Freeze the text and JSON formats per major version, with tests that catch any change.

## Decision

Option 2.

- The text output of each command is specified in the docs and covered by snapshot tests. Changing it is a breaking change.
- Every JSON document has a top-level `"schema": 1`. Adding fields is allowed. Removing or renaming them bumps the schema.
- Data goes to stdout, messages to stderr.
- Exit codes: 0 success, 1 `lint` or `doctor` found problems, 2 usage or environment error.
- `doctor` reports the running binary, version, workspace root, Git, clone depth, item format and commit hook. It prints a report even outside a Git repository. The JSON `issues` list gives the fixes.
- `-V` prints the package version. `--version` appends the build commit in parentheses if known. `doctor --json` keeps `version` separate and returns `revision` as the full commit ID or `null`.
- A failed stdout write or flush is an environment error. Tonka reports it on stderr because stdout cannot carry the error document. A broken pipe leaves the command's exit code alone.
- `lint` prints `file:line:col: message`, and `--format github` prints GitHub Actions annotations.
- `why` prints one line per `Work:` item, or `path:line unknown commit` when the commit has no trailer. JSON uses `commit: null` for an uncommitted line.
- `why --explain` also includes IDs anchored on the requested line. Each JSON item has an `evidence` array containing `anchor`, `trailer` or both.
- `ls --limit N` caps the number of items after filtering. `show --limit N` caps anchors and commits separately. JSON includes `totals.items` or `totals.anchors` and `totals.commits` before truncation. Without `--limit`, all matching rows are printed.
- `near --limit N` caps matches and reasons per match. `review --limit N` caps items, commits and unlinked commits, plus each item's added anchors, removed anchors and commits. JSON reports `totals` before truncation at the top level and on each returned match or item. A zero limit returns the summary with empty lists.
- `done` acknowledges the file removal. Queries report `pending` with the item text from `HEAD` until the deletion is committed. Only a recorded closure appears in `ls --done` or supplies `closed_by` in `resume`.
- With `--json`, errors that exit with 2 return one document on stdout with `error.code` and `error.message`. When lint cannot verify history, the same document includes the other `problems`. Each problem has an `id` string or `null` if there is no known item ID.
- Colour only on a TTY, and never when `NO_COLOR` is set.

These follow the Command Line Interface Guidelines (clig.dev).

## Consequences

Good: agents and scripts can depend on the output, and changes are deliberate and visible in review.

Bad, accepted: small cosmetic improvements to the text output wait for a major version.

## Revisit when

The principle stays. Specific formats change through new ADRs that supersede this one.
