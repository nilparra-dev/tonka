# ADR-0002: `TODO(id)` anchors found by a regex, not a comment parser

Status: accepted
Date: 2026-11-11

## Context

Work that has a place in the code lives in a comment at that place. The syntax ends up in other people's source files, so changing it later means rewriting their code. The scanner has to work in any language, including ones we have never heard of.

## Decision drivers

- Works in every language and in docs without per-language support.
- Readable by people and tools that don't know `tonka` exists.
- Few false positives.

## Considered options

1. `TODO(id)`, `FIXME(id)` and `HACK(id)`, matched by one regex over all text files.
2. The same syntax, matched only inside real comments, with a comment parser per language (as ianlewis/todos does for 50+ languages).
3. A new marker such as `@work id` or `tonka:id`.

## Decision

Option 1. The pattern is:

```
\b(TODO|FIXME|HACK)\(([a-z][a-z0-9]*-[0-9a-hjkmnp-tv-z]{4})\)
```

`TODO(label)` is already a common convention, so the anchors read naturally and existing tools (TODO Tree, IDE TODO views) already show them. The ID format (ADR-0003) makes accidental matches in strings or code rare. Matching outside comments is mostly a feature: an anchor in a Markdown doc is still pending work.

The scanner respects `.gitignore` and `.ignore` and skips the items directory.

## Consequences

Good: works everywhere from day one, no language tables to maintain, and the scanner stays a few dozen lines.

Bad, accepted: a string literal that happens to contain `TODO(abc-1234)` counts as an anchor. Test fixtures that contain anchors need an `.ignore` entry.

Follow-up: no `@work` marker. The trace from code to intent after the TODOs are gone comes from `git blame` plus trailers (ADR-0005), through `tonka why`.

## Revisit when

False positives show up in real repos often enough that people complain. Then add comment detection for the languages where it happens, not for all of them.
