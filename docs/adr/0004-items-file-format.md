# ADR-0004: One line per open item, sorted by ID, closed items deleted

Status: superseded by [ADR-0007](0007-one-file-per-item.md)
Date: 2026-11-11

> Superseded. A single sorted file conflicts when two branches touch adjacent
> items, even if they change different items. ADR-0007 keeps one file per item.

## Context

Work with no place in the code yet lives in one plain file at the repo root. Several branches and agents edit it at the same time, and it is merged by local git and by GitHub, GitLab or Bitbucket on PRs.

The first draft used one line per item with a status column, optional indented descriptions, items appended at the end, and `merge=union` in `.gitattributes`. That breaks in two ways:

- Hosted PR merges ignore `merge=union`, according to open community requests on all three platforms. With items appended at the end, two branches that each add an item conflict on the PR.
- Locally, if one branch changes an item's status and another edits its title, union keeps both lines and the file ends up with a duplicate ID. Indented descriptions from two items can end up interleaved.

## Decision drivers

- Two branches that add or close different items merge cleanly everywhere.
- Two branches that change the same item never lose data silently.
- Readable with `cat` and in a PR diff.

## Considered options

1. The first draft: status column, append at the end, `merge=union`.
2. One line per open item, sorted by ID, closed items deleted.
3. An append-only event log (`created`, `renamed`, `closed`) that `tonka` folds into current state.

## Decision

Option 2.

```
# tonka 1
auth-7f3k  Passkey login  @nil  | Store WebAuthn credentials per user, fall back to password.
bill-2m9q  PDF invoices
```

- The file is called `TONKA` and lives at the repo root.
- The first line is a version header.
- One line per item: ID, two or more spaces, title, optional `@owner` tokens, optional description after ` | `. No continuation lines.
- Lines are sorted by ID. Random suffixes spread new items across the file, so two branches adding items rarely touch neighbouring lines.
- `tonka done` deletes the line. There is no status column, so lines are almost never edited in place. Closed items are read from git history.
- `tonka lint` fails on duplicate IDs, unparseable lines and a missing or unknown header.
- `merge=union` is optional and not relied on.

The event log merges perfectly, but it is hard to read with `cat`, grows forever and needs the tool to make sense of it. That goes against the goal of staying useful without `tonka`.

## Consequences

Good: clean merges for the common cases on every platform, a small file that only shows open work, and every line readable on its own.

Bad, accepted: descriptions are limited to one line. `tonka ls --done` and `tonka show` on a closed item need `git log`, which is slower. Two items that sort next to each other, added on two branches, can still conflict. That is rare, and it is a normal conflict, not data loss.

## Revisit when

- Merge tests or real use show frequent conflicts anyway.
- People need multi-line descriptions often enough that PRs and ADRs don't cover it.
