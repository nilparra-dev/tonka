# ADR-0003: Area prefix plus four Crockford base32 characters

Status: accepted
Date: 2026-11-11

## Context

Every item has an ID that appears in code, commits, PRs and chats, often typed or read aloud. IDs are created on different branches and by different agents at the same time, with no central server to hand out numbers.

## Decision drivers

- No coordination needed to create an ID.
- Short and easy to read, type and grep.
- Doesn't clash with issue numbers like `#123` or with common words.

## Considered options

1. Sequential numbers (`auth-12`).
2. Area prefix plus a random suffix (`auth-7f3k`).
3. ULIDs or UUIDs.

## Decision

Option 2. The prefix is free text matching `[a-z][a-z0-9]*`, usually a package or folder name. The suffix is four characters of lowercase Crockford base32: `0-9` and `a-z` without `i`, `l`, `o`, `u`.

Sequential numbers collide as soon as two branches create items. ULIDs and UUIDs don't collide but are too long to type or say.

`tonka new` checks the IDs it can see locally, so a collision needs two branches to pick the same suffix in the same area. Four characters give about a million values per area. With 100 items in one area the chance of any pair matching is around 0.5%, and `tonka lint` reports duplicates.

The prefix is a hint, not a key. Renaming an area does not rename its IDs.

## Consequences

Good: no coordination, short IDs, and the excluded letters avoid `1/l` and `0/o` confusion and make accidental words unlikely.

Bad, accepted: IDs carry no ordering, so "newest first" needs git history. Old IDs keep a stale prefix after an area is renamed.

## Revisit when

An area passes a few thousand items, or `lint` starts reporting real collisions. A fifth character fixes it without breaking existing IDs, since the regex can accept both lengths.
