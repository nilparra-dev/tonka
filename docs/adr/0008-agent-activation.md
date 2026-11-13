# ADR-0008: Agent activation: global rule, skill, and `AGENTS.md`

Status: accepted
Date: 2026-11-13

## Context

Agents need to know three things: that tonka exists, how to use it, and whether the current repository uses it. Loading a full guide into every session costs context. Most agents read `AGENTS.md` at the project root, and OpenCode discovers skills by description.

The tool already has `tonka help agents`, a short guide for the current build. That is the source of truth for commands, but an agent has to know to run it.

## Decision

- `tonka init` creates `TONKA/` and appends a marked "Work tracking" section to `AGENTS.md`. Running it twice changes nothing. It preserves the rest of the file.
- The project section says the repository uses tonka and points at the `tonka` skill or `tonka help agents`.
- The global agent instructions say that a repository with `TONKA/` uses tonka, that the `tonka` skill has the workflow, and that an agent should not create `TONKA/` unless the user asks.
- The global skill holds the full workflow and is loaded on demand. Its description mentions `TONKA/`, item files, anchors and `Work:` trailers, so an agent can find it when the topic comes up.
- `tonka help agents` stays the CLI-side guide, so the instructions travel with the binary and cannot drift from the commands it supports.
- The `TONKA/` directory is the machine-readable activation marker. A project with no directory is not using tonka, even if the global rule is loaded.

## Consequences

Good: one `tonka init` sets up a project. Agents pay for the full guide only when the skill is relevant. Humans can read the `AGENTS.md` section and understand the setup. The CLI guide remains the versioned source of truth.

Bad, accepted: the global rule costs a few tokens in every session. `AGENTS.md` is an OpenCode convention that other harnesses may read differently. The global skill lives outside the repository, so it has to be installed once per machine.

## Revisit when

- A cross-tool standard replaces `AGENTS.md` for global instructions.
- Agents commonly support only project files. Then `tonka init` should also write a fuller project guide, or a project-local skill.
- The skill catalog is unavailable. `tonka help agents` is the fallback.
