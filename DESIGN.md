# tonka design draft

This document describes `tonka`, a small tool for tracking work in any codebase, from a personal project to a large monorepo. People and coding agents use it the same way.

Status: draft. Nothing is implemented yet. Decisions that are hard to reverse are recorded in [docs/adr/](docs/adr/).

## Goals

- Track work where it actually lives, which is usually a specific place in the code.
- Give every piece of work a stable ID that can be referenced from code, commits, PRs, chats and other tools.
- Cost an agent close to zero context until it asks for something, and very little when it does.
- Add no new structure to the repo beyond one plain file. No folder per feature, no database, no server.
- Stay useful without the tool. Everything it writes is readable with `cat` and `git log`.

## Non-goals

- Replacing GitHub Issues, Linear or Jira for teams that already use them. `tonka` can sit next to them.
- An MCP server. Tool schemas cost tokens on every turn and only work with MCP clients. A CLI costs nothing until it runs, and every agent with a shell can use it.
- A code knowledge graph. Tools like Code Atlas and CodeGraph already do that. `tonka` tracks intent, not structure.
- Spec frameworks with a folder per change (Spec Kit, OpenSpec, Kiro). Design notes go in the PR description or an ADR, where people already look for them.
- Coordinating many agents on one task graph, with dependencies, claims and ready queues. Beads does that. Agents running in parallel work on separate branches or worktrees, and `tonka` stays out of the way.

## Quality attributes

In priority order. When two of them conflict, the higher one wins.

1. **Low, predictable agent cost.** `tonka show` for a typical feature fits in about 100 tokens. The output format only changes with a version bump.
2. **No lost work and no merge pain.** Two branches that create or close different items merge without conflicts, including merges done by GitHub, GitLab or Bitbucket on a PR. Two branches that change the same item produce a conflict or a lint error, never silent data loss.
3. **No lock-in.** Every piece of state is plain text in the tree or in git history. Dropping the tool leaves readable TODOs, a readable items file and readable commits.
4. **Fast enough without a cache.** See [Performance budget](#performance-budget).

## Prior art

We looked at what exists in late 2026. Each tool covers one part of the problem and none of them connect the parts.

| Area | Tools | What they get right | What's missing for us |
|---|---|---|---|
| In-repo trackers for agents | Beads, Backlog.md, Task Master | Work survives across agent sessions and context compaction. Beads handles many agents at once. Backlog.md is easy to review in a PR. | Tasks are not tied to places in the code. Beads now runs on Dolt and is heavy for one person. Backlog.md creates a file per task. |
| TODO scanners and TODO-to-issue tools | todocheck, ianlewis/todos, tdg, todo-to-issue, imdone | todocheck fails the build when a TODO points to a closed or missing issue. ianlewis/todos parses comments properly in 50+ languages. | Tied to an external tracker, no stable IDs of their own, no link to git history. |
| Agent harness task lists | Claude Code Tasks and similar | Built in, zero setup. | Live inside one tool and one session. Not in the repo, not tied to code. |
| Spec-driven development | Spec Kit, OpenSpec, Kiro, BMAD | A clear flow from proposal to tasks to code. | A lot of ceremony, and specs drift from the code because nothing checks where they were implemented. |
| Code graphs over MCP | Code Atlas, Codebase-Memory, CodeGraph | Agents query structure instead of grepping. | Know nothing about tasks or features. |
| Requirements tracing | OpenFastTrace, sphinx-needs | Tags in code point to requirements, and a report shows coverage. This is the closest idea to ours. | Built for safety-critical projects, too heavy for everyday use. |
| Repo context | Nested AGENTS.md | A cross-tool standard. | A 2026 ETH Zurich study reportedly found README-style AGENTS.md files slightly hurt agents and raised token use by more than 20%. We have not checked the paper itself. Either way, context should be minimal. |

The gap is a light way to link three things: anchors in the code, units of work, and git history. The part nobody else does is going back from a line of code to the work that produced it, which `tonka why` covers.

## Design

There are four pieces.

1. A single CLI binary.
2. TODO comments with IDs. The code is the tracker.
3. One plain file for open work that has no place in the code yet.
4. Git commit trailers to link history.

`tonka` owns no data. The items file owns item titles and descriptions, the code owns the anchors and git owns the history. Every command reads those three sources and computes its answer. This is the decision that keeps everything else simple: no index to rebuild, no state to corrupt, nothing to migrate except the formats themselves.

```mermaid
flowchart LR
  Person[Person or agent] --> CLI[tonka]
  CLI --> Items[Items file<br/>open work]
  CLI --> Code[Source files<br/>TODO anchors]
  CLI --> Git[git history<br/>Work: trailers, blame]
  CI[CI and pre-commit] --> CLI
```

### 1. The CLI

- One binary, no daemon, no persistent index. Scanning uses the ripgrep crates. A cache comes only if the performance budget is broken.
- Output is compact by default: one line per result, `file:line` paths, no decoration. `--json` is there for scripts.
- Data goes to stdout and messages to stderr. Exit codes are documented: 0 success, 1 lint found problems, 2 usage or environment error.
- Agents find out about it from one line in `AGENTS.md` that says to run `tonka help agents`, or from a skill. `tonka help agents` prints about ten lines of usage written for an agent, so the cost is only paid when the agent needs it.

The text output and the JSON output are a contract with agents and scripts. See [ADR-0006](docs/adr/0006-output-contract.md).

What an agent sees:

```
$ tonka show auth-7f3k
auth-7f3k open  Passkey login  @nil
  Store WebAuthn credentials per user, fall back to password.
anchors 3
  src/auth/webauthn.ts:42  TODO validate challenge before saving
  src/auth/routes.ts:88    TODO /passkeys/register endpoint
  src/db/schema.sql:120    TODO credentials table
commits 2
  a1b2c3d add credentials model
  9f8e7d6 webauthn route skeleton
```

That is about 100 tokens for the full state of a feature, and the agent only pays them when it asks.

### 2. Anchors in code

A task with a place in the code lives in the comment itself:

```ts
// TODO(auth-7f3k): validate challenge before saving
```

- No line numbers are stored anywhere. The scanner finds the anchor wherever the code moves, so refactors don't break links.
- `FIXME(id)` and `HACK(id)` work the same way.
- Plain `TODO` comments without an ID are fine. `tonka adopt` gives them an ID and rewrites the comment.
- The scanner does not try to understand comment syntax. It runs one strict regex over every text file that is not ignored, so it works in any language and also finds anchors in Markdown docs. The ID format makes false positives rare. Detecting real comments in 50+ languages is a project of its own and buys very little here.

```
\b(TODO|FIXME|HACK)\(([a-z][a-z0-9]*-[0-9a-hjkmnp-tv-z]{4})\)
```

- The scanner respects `.gitignore` and `.ignore`, and skips the items file. `.ignore` is the ripgrep convention, so excluding test fixtures needs no config file of our own.

See [ADR-0002](docs/adr/0002-anchor-syntax.md).

#### No `@work` markers

A separate "this code implements the item" marker was considered and dropped. The permanent trace from code to intent already exists: `git blame` on a line gives the commit, and the commit carries a `Work:` trailer. `tonka why` follows that chain.

```
$ tonka why src/auth/webauthn.ts:42
auth-7f3k  Passkey login  (done)  a1b2c3d validate webauthn challenge
```

It stores nothing and keeps working long after the TODOs are gone.

### 3. Features are planned with TODOs, not folders

1. `tonka new "Passkey login"` creates an ID and a one-line entry. Nothing else.
2. The plan is written in the code. You or the agent leave a skeleton of `TODO(auth-7f3k)` comments where each change goes. The plan has exact locations and is reviewed as a normal diff.
3. Progress is the number of anchors left. `tonka done auth-7f3k` refuses to close the item while live TODOs still point to it.
4. If a feature needs real design work, it goes in the PR description or an ADR.

### 4. The items file

Open work with no place in the code yet (epics, bugs not located, ideas) goes in a file called `TONKA` at the repo root:

```
# tonka 1
auth-7f3k  Passkey login  @nil  | Store WebAuthn credentials per user, fall back to password.
bill-2m9q  PDF invoices
```

- The first line declares the format version, so the format can be migrated later.
- Exactly one line per item: ID, title, optional `@owner`, optional description after ` | `. Anything longer than a line belongs in a PR or an ADR.
- Lines are sorted by ID. Suffixes are random, so new items land in different places in the file and two branches that add items almost never touch the same lines. This is what prevents conflicts, including in PR merges on GitHub, GitLab and Bitbucket, which do not apply `merge=union`.
- `tonka done` deletes the line. Every line in the file is open work, so there is no status column and almost nothing gets edited in place. The history of closed items lives in git: the trailers and the commit that deleted the line. `tonka show` and `tonka ls --done` read it from there.
- `tonka lint` fails on duplicate IDs, in case a manual merge lets one through.
- `merge=union` in `.gitattributes` is optional and only helps local merges. It is not part of the design.

The file is called `TONKA`, in capitals and without an extension, like `README` or `LICENSE`. It stays visible at the root, so people notice it in a repo listing and in PR diffs. `TODO` was ruled out because many repos already have one, and a hidden `.tonka` would be easy to miss.

See [ADR-0004](docs/adr/0004-items-file-format.md).

### 5. Commit trailers

Commits link to items with a git trailer, the same way the Linux kernel uses `Fixes:`:

```
feat(auth): validate webauthn challenge

Work: auth-7f3k
```

- `tonka show` reads trailers from `git log`, so history is never stored twice.
- A `commit-msg` hook adds the trailer from the branch name. A branch called `auth-7f3k-passkeys` gets `Work: auth-7f3k` without anyone typing it. Trailers only get used if they cost nothing, so this hook ships with the first version that reads them. `tonka hook install` sets it up.
- A commit can carry more than one `Work:` trailer.

See [ADR-0005](docs/adr/0005-commit-trailer.md).

### IDs

- An area prefix plus a four-character random suffix, for example `auth-7f3k`.
- The suffix uses lowercase Crockford base32 (`0-9` and `a-z` without `i`, `l`, `o`, `u`). The characters are hard to confuse when read aloud or typed, and dropping `u` makes accidental English words unlikely.
- Random suffixes avoid collisions when two branches or two agents create items at the same time, which sequential numbers can't do. `tonka new` checks the IDs it can see locally, so a collision needs two branches to pick the same ID. With 100 items in one area the chance of any pair matching is around 0.3%, and `tonka lint` catches it.
- The prefix is free text and usually matches a package or folder. It is only a hint and is never migrated. If the `auth` area is renamed to `identity`, old IDs keep their prefix.
- IDs are easy to grep and don't clash with common words or issue numbers like `#123`.

See [ADR-0003](docs/adr/0003-id-format.md).

## Commands

| Command | What it does |
|---|---|
| `tonka new "title" [--area auth]` | Creates an item and prints its ID |
| `tonka ls [--area] [--done]` | Lists open items with their anchor count. `--done` lists closed ones from git history |
| `tonka show <id>` | Description, anchors and commits for one item |
| `tonka why <file:line>` | Follows `git blame` and the `Work:` trailer back to the item behind a line |
| `tonka adopt [path] [--write]` | Gives IDs to plain TODOs. Dry run unless `--write` is passed |
| `tonka done <id>` | Removes the item from the items file. Fails if anchors remain |
| `tonka lint [--changed] [--format github]` | Checks anchors, items and trailers. For CI and pre-commit |
| `tonka hook install` | Installs the `commit-msg` hook that adds trailers from the branch name |
| `tonka help agents` | Short usage guide written for coding agents |

### What `tonka lint` checks

- Anchors that point to an ID missing from the items file. This covers closed items too, since `done` deletes the line.
- Duplicate IDs in the items file.
- Lines in the items file that don't parse, or a missing or unknown version header.
- `Work:` trailers that point to an ID that never existed (with `--changed`, only in the commits being checked).
- Plain TODOs without an ID, off by default and enabled per repo.

`--changed` only checks lines and commits that differ from the merge base with the default branch. A monorepo with thousands of old TODOs can adopt `tonka` without fixing them all first.

Output is `file:line:col: message`, which editors and most CI systems pick up without a plugin. `--format github` prints GitHub Actions annotations.

### `tonka adopt`

It rewrites other people's code, so it is careful by default.

- Dry run unless `--write` is passed. The dry run prints the exact diff.
- The area comes from `--area` or from the path (`packages/auth/...` becomes `auth`).
- Line endings and encoding are preserved. CRLF files stay CRLF.

## Agent cost

| Piece | Context cost |
|---|---|
| CLI | Zero until called |
| `AGENTS.md` line | One line, pointing to `tonka help agents` |
| TODOs with IDs | Zero, they are already in the files the agent reads |
| Items file | Zero unless the agent reads it |
| Commit trailers | Zero |
| `tonka lint` | Zero, it runs in CI and never reaches the agent |

## Performance budget

"Milliseconds" holds for small repos. In a repo with 100k+ files, on Windows with Defender and a cold file cache, a full scan can take seconds, and `git log` over a long history adds to that. The budget:

| Operation | 10k files | 100k files |
|---|---|---|
| `tonka show <id>` | under 300 ms | under 2 s |
| `tonka lint --changed` | under 300 ms | under 1 s |

- `tonka show` limits how far back it reads `git log` by default. `--all-history` reads everything.
- A benchmark in CI runs against a generated repo of each size. A cache gets designed only when this budget breaks.

## Implementation

### Language

Rust. See [ADR-0001](docs/adr/0001-rust.md). The ripgrep crates (`ignore`, `grep-searcher`, `grep-regex`) give us the hard parts of scanning for free, and the result is one small binary for Windows, Linux and macOS. Go was the fallback and is still the answer if Rust slows the MVP down more than the crates save.

### Structure

A Cargo workspace with two crates.

- `tonka-core`: the library. Items file parser and printer, anchor scanner, ID generation, lint rules, and a `Git` trait for everything that touches history. No console output, no `process::exit`.
- `tonka-cli`: argument parsing with `clap`, output formatting, exit codes.

The `Git` trait is implemented by shelling out to `git` at first. Tests use a fake implementation or a real repo in a temp directory. Switching to `gix` later only touches the implementation, and only if shelling out breaks the performance budget.

### Testing

- Snapshot tests of every command's text and JSON output, with `insta`. The output is a contract, so any change has to show up in a reviewed diff.
- Round-trip tests for the items file: parsing and printing gives back the same text.
- Merge tests with real git in a temp directory: two branches add items, close items, or edit the same item, then merge. The first two must merge cleanly. The third must produce a conflict or a lint error.
- Scanner tests over a fixture tree with CRLF files, non-UTF-8 files, ignored paths and binary files.
- The performance benchmark above.

We use `tonka` to track the development of `tonka` from the first working build.

### Distribution

- Release binaries for Windows, Linux and macOS built with `cargo-dist`.
- Install through Homebrew, Scoop or winget, `cargo install tonka`, and an npm wrapper package. Agents and their tooling usually install with `npx`, and Beads ships the same way.
- `tonka` is free on crates.io and Homebrew as of 2026-11-11. On npm the name is taken by an unrelated package (a 0.0.1 release of static site utilities), so the wrapper needs a scoped name such as `@tonka/cli`, or `tonka-cli`.

### Editor support

Before any LSP, document the regex for TODO Tree and similar extensions so anchors are highlighted in the editor. An LSP (hover and go-to-definition on IDs) waits until people ask for it.

## Alternatives considered

- **MCP server.** Dropped because of token cost and client lock-in. A thin MCP wrapper over the CLI can be added later if someone needs it.
- **Folder per feature (OpenSpec style).** Dropped. Too much structure for most changes, and the plan is more useful as anchors in the code.
- **File per task (Backlog.md style).** Dropped. It clutters the repo and one line per item is enough.
- **Items file with a status column and `merge=union`.** Dropped. Hosted PR merges ignore `merge=union`, and even locally a status change on one branch plus a title edit on another leaves two lines with the same ID. Sorting by ID and deleting closed items avoids both problems.
- **`@work` implementation markers.** Dropped. `git blame` plus trailers gives the same trace without extra comments in the code.
- **Real comment parsing per language.** Dropped for now. A strict regex is enough given the ID format.
- **More states (`doing`, `blocked`).** Dropped. `doing` can be derived from commits or anchors on a branch that isn't merged. `blocked` leads to dependency tracking, which is out of scope.
- **git-bug.** Stores issues as git objects in their own refs, with no files in the tree, and bridges to GitHub, GitLab and Jira. Clean, but invisible in diffs and unreadable with `cat`, which matters for agents. Worth keeping in mind as a storage backend.
- **External tracker as the store.** A good fit for teams already on GitHub Issues or Linear. In that mode `tonka` would only handle the code side. Not part of the first version.

## Roadmap

1. **Walking skeleton.** Items file parser and printer with the version header, anchor scanner, `new`, `show`, and `lint` running in the CI of the `tonka` repo. This exercises all three sources (code, items file, git) end to end.
2. **Daily use.** `ls`, `done`, trailers in `show`, `hook install`, `help agents`, `lint --changed` and `--format github`.
3. **Adoption.** `adopt`, `why`, a skill and `AGENTS.md` snippet, a pre-commit hook and a CI example, release binaries and package managers.
4. **Only if people ask.** A thin MCP wrapper, an LSP, sync with GitHub Issues, a scan cache.

## Open questions

- Name of the npm wrapper package, since `tonka` is taken there. Check Scoop and winget too before the first release.
- How `lint --changed` finds the default branch when `origin/HEAD` is not set. Probably a flag with `main` as the fallback.
- How far back `tonka show` reads history by default.

## To verify before relying on it

- That GitHub PR merges ignore `merge=union`. Community threads say so and we found no official statement either way. Test with a real PR. The design doesn't depend on it.
- The ETH Zurich AGENTS.md study cited in prior art.
- Whether "Tonka" as a name for a free software tool is a trademark problem. Hasbro owns Tonka for toys, which is a different class of goods, so the risk looks low. Worth a quick check before a public launch.
- Current details of every prior-art project. Most come from blogs and third-party listings, not official docs. Beads, for example, has moved to Dolt and to a new GitHub organization.

## Sources

- [Beads on the Thoughtworks Radar](https://www.thoughtworks.com/radar/tools/beads)
- [Beads README](https://cdn.jsdelivr.net/gh/steveyegge/beads@main/README.md)
- [Beads on ecosyste.ms](https://awesome.ecosyste.ms/projects/github.com%2Fgastownhall%2Fbeads)
- [Beads and Claude Code Tasks](https://www.morphllm.com/beads-agent-memory)
- [Backlog.md](https://github.com/MrLesk/Backlog.md)
- [todocheck](https://github.com/mehdy/todocheck)
- [ianlewis/todos](https://github.com/ianlewis/todos)
- [tdg GitHub Action](https://awesome.ecosyste.ms/projects/github.com%2Fribtoks%2Ftdg-github-action)
- [OpenSpec on the Thoughtworks Radar](https://www.thoughtworks.com/radar/tools/openspec)
- [Spec Kit vs BMAD vs OpenSpec](https://dev.to/willtorber/spec-kit-vs-bmad-vs-openspec-choosing-an-sdd-framework-in-2026-d3j)
- [Code Atlas](https://github.com/SerPeter/code-atlas)
- [Codebase-Memory (arXiv 2603.27277)](https://arxiv.org/html/2603.27277v1)
- [OpenFastTrace user guide](https://github.com/itsallcode/openfasttrace/blob/main/doc/user_guide.md)
- [AGENTS.md standard research](https://rywalker.com/research/agents-md-standard)
- [git-bug](https://github.com/git-bug/git-bug)
- [gitattributes(5), union merge driver](https://man.archlinux.org/man/gitattributes.5.en)
- [GitHub community discussion #9288: merge=union in pull requests](https://www.Github.com/orgs/community/discussions/9288)
- [GitLab issue #17325: merge=union in merge requests](https://gitlab.com/gitlab-org/gitlab-foss/-/issues/17325)
- [Command Line Interface Guidelines](https://clig.dev)
- [cargo-dist](https://github.com/axodotdev/cargo-dist)
