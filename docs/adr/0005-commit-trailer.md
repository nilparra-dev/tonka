# ADR-0005: Link commits with a `Work:` trailer

Status: accepted
Date: 2026-11-11

## Context

Commits need to point to the item they work on, so `tonka show` can list them and `tonka why` can go from a line of code back to its item. Whatever we pick stays in git history, which nobody rewrites.

## Decision drivers

- Standard git, parseable with `git log` and `git interpret-trailers`.
- Costs nothing to add, or people won't add it.
- Doesn't collide with trailers other tools already use.

## Considered options

1. ID in the subject line (`feat(auth-7f3k): ...`).
2. A `Work: <id>` trailer.
3. Reuse an existing trailer such as `Refs:` or `Closes:`.

## Decision

Option 2. Trailers are the git convention for structured metadata (`Signed-off-by:`, `Fixes:` in the Linux kernel), `git log --format='%(trailers:key=Work)'` reads them directly, and they don't take space in the subject. `Refs:` and `Closes:` already mean things to GitHub and other tools, so reusing them would trigger behaviour we don't control.

A commit can have several `Work:` trailers.

A `commit-msg` hook installed with `tonka hook install` adds the trailer from the branch name, so a branch called `auth-7f3k-passkeys` gets `Work: auth-7f3k` automatically. Without it people would forget the trailer, and `tonka show` and `tonka why` would come back empty.

## Consequences

Good: standard git, `tonka` never stores history, and `tonka why` works through `git blame`.

Bad, accepted: squash merges on GitHub may drop or combine trailers depending on how the final message is written. The CI example should check the trailer on the squashed commit. Commits made before adopting `tonka` have no trailers.

## Revisit when

A popular tool starts using `Work:` for something else.
