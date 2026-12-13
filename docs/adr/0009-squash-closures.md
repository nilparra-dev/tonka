# ADR-0009: Preserve closed items in squash commits

Status: accepted
Date: 2026-12-11

## Context

A feature branch can create and close an item before reaching the default branch. A squash keeps the resulting tree but discards the intermediate commits. If neither tree contains the item, no path history on the default branch records its title. `Work:` alone identifies the item but cannot recover that text.

## Decision

After committing the closures, run `tonka review --base <target> --trailers` on the feature branch. It exports one pair per ID in sorted order for closures that a squash would lose. It ignores local changes, items still open at `HEAD` and items already present at the merge base. Use `tonka show <id> --trailers` for a single item. Put the output in the trailer block of the final squash commit:

```text
Work: auth-7f3k
Work-Closed: auth-7f3k  Passkey login  @nil  | Store one credential per device.
```

`Work-Closed:` carries one item line in the existing format. It must have a matching `Work:` trailer in the same commit. A message can carry several pairs. The JSON export contains `schema` and a `trailers` array of complete lines.

An open item takes precedence. For a closed item, prefer its recorded deletion. The paired trailer supplies a fallback when a squash leaves no deletion to read. The squash commit then serves as the closing commit. Ordinary merges need no extra metadata.

## Consequences

The person or service writing the squash message must preserve these lines. A local hook cannot control a message rewritten by a hosting provider. Without a recorded deletion or a paired trailer, the item remains unknown. A shallow clone may lack that evidence even when the complete history has it.

This keeps closed items out of the working tree. A directory of permanent closure files would grow with every task. Git notes would need extra refs that a normal clone does not fetch.
