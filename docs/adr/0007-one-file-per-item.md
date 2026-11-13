# ADR-0007: One file per open item in `TONKA/`

Status: accepted
Date: 2026-11-13
Supersedes: [ADR-0004](0004-items-file-format.md)

## Context

ADR-0004 stored all open items in one sorted `TONKA` file, one line per item. The quality attribute behind it is explicit: two branches that create or close different items must merge without conflicts, including on GitHub, GitLab and Bitbucket.

The merge tests in ADR-0004 used items that were far apart. When the missing adjacent cases were run with real git, they conflicted:

```
# base
auth-1111  First
auth-5555  Middle
auth-9999  Last

# branch a: close auth-1111
# branch b: close auth-5555
# merge -> CONFLICT
```

The same happens when one branch closes an item and another adds an item that sorts next to it. Different items, normal line-based merge, conflict. This is not data loss, but it breaks the promise that made the one-file format worth its constraints.

The conflict is a property of line-based merges, not of git configuration. A custom merge driver or `merge=union` cannot fix it on hosted PRs, which do not run them.

## Decision drivers

- Quality attribute 2: no merge pain between different items.
- No silent data loss when the same item changes on two branches.
- Plain text, readable without `tonka`.
- Fewer moving parts than a database or a server.

The single-file goal is below quality attribute 2 in DESIGN.md. When they conflict, the merge guarantee wins.

## Considered options

1. Keep the sorted file and weaken the guarantee to "usually merges, adjacent changes may conflict".
2. One file per item in a `TONKA/` directory.
3. A merge driver or `merge=union`. Dropped: hosted PR merges ignore both.
4. An append-only event log. Dropped: unreadable with `cat`, grows forever, and concurrent appends still conflict.

## Decision

Option 2. The repo root contains a directory named `TONKA`:

```
TONKA/
  README              # tonka 2
  auth-7f3k           Passkey login  @nil  | Store WebAuthn credentials per user.
  bill-2m9q           PDF invoices
```

- `TONKA/README` holds the format version on its first line.
- One file per open item. The file name is the item ID. The content is exactly one line with the same syntax ADR-0004 used.
- `tonka done` deletes the file. Closed items are read from the history of `TONKA/<id>`.
- `tonka new` writes a unique temporary file and renames it with no-clobber semantics, so two writers in one worktree cannot lose an item.
- `tonka lint` checks duplicate IDs, file names that don't match the ID inside, unparseable files and the README header.

Different items are different paths. Two branches that add or close different items do not touch the same file, so git merges them cleanly. Two branches that edit or delete the same item conflict at the file level, which is the intended signal.

## Consequences

Good: the merge guarantee is now true for different items, including hosted PRs. Each item's history is isolated, so `tonka show` and `tonka ls --done` can read one path instead of parsing every past version of a shared file. The content format stays one line, so the agent cost does not change.

Bad, accepted: the repo gets a directory with one file per open item instead of a single file. `cat TONKA` no longer shows the items; `cat TONKA/*` does. A v1 `TONKA` file is refused with a migration message, because the two formats cannot share the path. A `tonka migrate` command is an open question.

## Revisit when

- The directory becomes noticeable clutter in large projects. A generated index could help, but it must stay out of the merge path.
- Git or the hosting platforms offer a reliable merge driver that makes a single-file CRDT practical.
