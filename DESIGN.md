# tonka design

This document describes `tonka`, a small tool for tracking work in any codebase, from a personal project to a large monorepo. People and coding agents use it the same way.

Status: implemented through roadmap step 2, plus `tonka why`, `tonka review`, `tonka resume`, `tonka near`, `tonka adopt`, `tonka init` and the agent skill. Distribution is next. Decisions that are hard to reverse are recorded in [docs/adr/](docs/adr/).

## Goals

- Track work where it actually lives, which is usually a specific place in the code.
- Give every piece of work a stable ID that can be referenced from code, commits, PRs, chats and other tools.
- Cost an agent close to zero context until it asks for something, and very little when it does.
- Add no new structure to the repo beyond a `TONKA/` directory of one-line files. No folder per feature, no database, no server.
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
3. **No lock-in.** Every piece of state is plain text in the tree or in git history. Dropping the tool leaves readable TODOs, readable item files and readable commits.
4. **Fast enough without a cache.** See [Performance budget](#performance-budget).

## Prior art

These comparisons record the trade-offs behind the original design. Check the projects' current documentation before relying on a feature comparison.

| Area | Tools | What they get right | What's missing for us |
|---|---|---|---|
| In-repo trackers for agents | Beads, Backlog.md, Task Master | Work survives across agent sessions and context compaction. Beads handles many agents at once. Backlog.md is easy to review in a PR. | Tasks are not tied to places in the code. Beads now runs on Dolt and is heavy for one person. Backlog.md creates a full task file per item; we use one line per file, only for merge safety. |
| TODO scanners and TODO-to-issue tools | todocheck, ianlewis/todos, tdg, todo-to-issue, imdone | todocheck fails the build when a TODO points to a closed or missing issue. ianlewis/todos parses comments properly in 50+ languages. | Tied to an external tracker, no stable IDs of their own, no link to git history. |
| Agent harness task lists | Claude Code Tasks and similar | Built in, zero setup. | Live inside one tool and one session. Not in the repo, not tied to code. |
| Spec-driven development | Spec Kit, OpenSpec, Kiro, BMAD | A clear flow from proposal to tasks to code. | A lot of ceremony, and specs drift from the code because nothing checks where they were implemented. |
| Code graphs over MCP | Code Atlas, Codebase-Memory, CodeGraph | Agents query structure instead of grepping. | Know nothing about tasks or features. |
| Requirements tracing | OpenFastTrace, sphinx-needs | Tags in code point to requirements, and a report shows coverage. This is the closest idea to ours. | Built for safety-critical projects, too heavy for everyday use. |
| Repo context | Nested AGENTS.md | A cross-tool standard. | [Gloaguen et al.](https://www.sri.inf.ethz.ch/publications/gloaguen2026agentsmd) reported over 20% higher inference costs with context files in their experiments. Tonka keeps the project instructions short and loads the workflow on demand. |

[GitLens](https://help.gitkraken.com/gitlens/gitlens-docs-home/) links lines to commits, issues and PRs. [TickGit](https://github.com/augmentable-dev/tickgit) follows TODOs through git history. `tonka` links anchors, local item files and commit trailers in a CLI that works offline. A `Work:` trailer describes a commit. On its own it cannot attribute individual lines to different tasks within that commit.

## Design

There are four pieces.

1. A single CLI binary.
2. TODO comments with IDs. The code is the tracker.
3. A directory of one-line files for open work that has no place in the code yet.
4. Git commit trailers to link history.

`tonka` owns no data. The items directory owns item titles and descriptions, the code owns the anchors and git owns the history. Every command reads those three sources and computes its answer. This is the decision that keeps everything else simple: no index to rebuild, no state to corrupt, nothing to migrate except the formats themselves.

```mermaid
flowchart LR
  Person[Person or agent] --> CLI[tonka]
  CLI --> Items[Items directory<br/>open work]
  CLI --> Code[Source files<br/>TODO anchors]
  CLI --> Git[git history<br/>Work: trailers, blame]
  CI[CI and pre-commit] --> CLI
```

### 1. The CLI

- One binary, no daemon, no persistent index. Scanning uses the ripgrep crates. A cache comes only if the performance budget is broken.
- Output is compact by default: one line per result, `file:line` paths, no decoration. `--json` is there for scripts.
- Data goes to stdout and messages to stderr. Exit codes are documented: 0 success, 1 lint found problems, 2 usage or environment error.
- Agents find out from the section `tonka init` adds to `AGENTS.md`, or from the `tonka` skill. `tonka help agents` prints about fifteen lines of usage written for an agent, so the cost is only paid when the agent needs it.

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
- Plain `TODO` comments without an ID are fine. `tonka adopt` gives them an ID and rewrites the comment in place; it is a dry run unless `--write` is passed.
- The scanner does not try to understand comment syntax. It runs one strict regex over every text file that is not ignored, so it works in any language and also finds anchors in Markdown docs. The ID format makes false positives rare. Detecting real comments in 50+ languages is a project of its own and buys very little here.
- `adopt` is the exception, and on purpose: it writes into other people's files, so it reads the comment syntax of the languages it knows and only rewrites a marker inside a real comment. Finding an anchor that already has an ID and adding an ID to a plain `TODO` carry different risks.

```
\b(TODO|FIXME|HACK)\(([a-z][a-z0-9]*-[0-9a-hjkmnp-tv-z]{4})\)
```

- The scanner respects `.gitignore` and `.ignore`, and skips the items directory. `.ignore` is the ripgrep convention, so excluding test fixtures needs no config file of our own.

See [ADR-0002](docs/adr/0002-anchor-syntax.md).

#### No `@work` markers

`tonka why` uses `git blame` to find the last commit that touched a line and lists the items in its `Work:` trailers. A commit can cover several unrelated changes. `--explain` distinguishes a direct anchor on the requested line from a link to the commit as a whole.

```
$ tonka why src/auth/webauthn.ts:42
auth-7f3k  Passkey login  (done)  a1b2c3d validate webauthn challenge
```

It stores nothing and keeps working long after the TODOs are gone.

A line without a commit is part of the same answer: an untracked or just-created file has no blame entry and still has anchors, so `--explain` reports them with `commit: null`. Paths are handed to git as literal pathspecs, because a route folder named `[id]` is not a glob; a directory still covers everything under it.

### 3. Features are planned with TODOs, not folders

1. `tonka new "Passkey login"` creates an ID and a one-line file. Nothing else.
2. The plan is written in the code. You or the agent leave a skeleton of `TODO(auth-7f3k)` comments where each change goes. The plan has exact locations and is reviewed as a normal diff.
3. Commit the item so git can recover it. Remove each anchor when you implement that step. `tonka done auth-7f3k` refuses to close the item while live anchors still point to it. Commit the deletion to record the closure.
4. If a feature needs real design work, it goes in the PR description or an ADR.

### 4. The items directory

Open work with no place in the code yet (epics, bugs not located, ideas) goes in a directory called `TONKA` at the repo root:

```
TONKA/
  README              # tonka 2
  auth-7f3k           Passkey login  @nil  | Store WebAuthn credentials per user, fall back to password.
  bill-2m9q           PDF invoices
```

- `TONKA/README` starts with the format version, so the format can be migrated later.
- One file per item, named by its ID. The file contains exactly one line: ID, title, optional `@owner`, optional description after ` | `. Anything longer than a line belongs in a PR or an ADR.
- Different items are different paths. Two branches that add or close different items merge cleanly, including in PRs on GitHub, GitLab and Bitbucket. This replaced the first design, one sorted file, after adjacent closes and adjacent add/close pairs produced normal merge conflicts. See [ADR-0007](docs/adr/0007-one-file-per-item.md).
- `tonka done` deletes the file. Every item file is open work, so there is no status column. The history of closed items lives in git: the `Work:` trailer and the commit that deleted the file. `tonka show` and `tonka ls --done` read it from there.
- `tonka lint` fails on duplicate IDs, file names that don't match their item, and files that don't parse.
- There is no `.gitattributes` trick and no reliance on `merge=union`, which hosted PR merges ignore.

`tonka init` creates the directory and appends a small section to `AGENTS.md`:

```md
## Work tracking

This repository uses tonka. Load the `tonka` skill or run `tonka help agents`
before creating, closing, or linking tracked work.
```

That section is the per-project activation marker. The global agent instructions only need to say that a repository with `TONKA/` uses tonka and that the `tonka` skill has the workflow. `tonka init` is idempotent and preserves the rest of `AGENTS.md`.

The skill lives in [skills/tonka/SKILL.md](skills/tonka/SKILL.md) and is installed once per machine. It covers the workflow (planning with anchors, branches and trailers, closing, checks) and sends the agent to `tonka help agents` for the commands, so it does not have to change with every release.

See [ADR-0008](docs/adr/0008-agent-activation.md).

The directory is called `TONKA`, in capitals and without an extension, like `README` or `LICENSE`. It stays visible at the root, so people notice it in a repo listing and in PR diffs. `TODO` was ruled out because many repos already have one, and a hidden `.tonka` would be easy to miss.

The one-line file is intentionally not a task file: no description block, no checklist, no per-item folder. The line is enough for `ls` and `show`; the plan stays in the code and the design stays in the PR or ADR.

See [ADR-0007](docs/adr/0007-one-file-per-item.md).

### 5. Commit trailers

Commits link to items with a git trailer, the same way the Linux kernel uses `Fixes:`:

```
feat(auth): validate webauthn challenge

Work: auth-7f3k
```

- `tonka show` reads trailers from `git log`, so history is never stored twice.
- A `commit-msg` hook adds the trailer from the branch name. A branch called `auth-7f3k-passkeys` gets `Work: auth-7f3k` without anyone typing it. Trailers only get used if they cost nothing, so this hook ships with the first version that reads them. `tonka hook install` sets it up.
- A commit can carry more than one `Work:` trailer only when the lines are adjacent in the same trailer block. A blank line between them leaves only the last one linked.

An ordinary merge keeps the commits that created and closed an item. Git's default path simplification can hide both commits if the merged tree matches the first parent. Tonka uses `git log --full-history` for item paths. If a squash would drop the whole lifetime of an item, `tonka show <id> --trailers` exports the `Work:` and `Work-Closed:` trailers for the squash message.

See [ADR-0005](docs/adr/0005-commit-trailer.md) and [ADR-0009](docs/adr/0009-squash-closures.md).

### IDs

- An area prefix plus a four-character random suffix, for example `auth-7f3k`.
- The suffix uses lowercase Crockford base32 (`0-9` and `a-z` without `i`, `l`, `o`, `u`). The characters are hard to confuse when read aloud or typed, and dropping `u` makes accidental English words unlikely.
- Random suffixes avoid collisions when two branches or two agents create items at the same time, which sequential numbers can't do. `tonka new` checks the IDs it can see locally, so a collision needs two branches to pick the same ID. With 100 items in one area the chance of any pair matching is around 0.5%, and `tonka lint` catches it.
- The prefix is lowercase letters and digits, starting with a letter, and usually matches a package or folder. It is only a hint and is never migrated. If the `auth` area is renamed to `identity`, old IDs keep their prefix.
- IDs are easy to grep and don't clash with common words or issue numbers like `#123`.

See [ADR-0003](docs/adr/0003-id-format.md).

## Commands

| Command | What it does |
|---|---|
| `tonka init` | Creates `TONKA/` and adds the work-tracking section to `AGENTS.md` |
| `tonka new "title" [--area auth]` | Creates an item and prints its ID. The area defaults to the current folder, then to the repo name |
| `tonka ls [--area A] [--done] [--limit N]` | Lists open items with their anchor count. `--done` lists closed ones from git history |
| `tonka show <id> [--limit N]` | Description, anchors and commits for one item. `--trailers` exports a committed closure for a squash |
| `tonka why <file:line> [--explain]` | Lists the items linked to the commit. `--explain` also checks the line for anchors and labels each source |
| `tonka review [--base REF] [--committed] [--limit N]` | Items, anchors and commits since the merge base. Includes local and untracked files unless `--committed` selects HEAD |
| `tonka resume [id]` | Bounded state of one item for a new session: status, title, description, anchors, commits and, for a done item, the closing commit. `--limit N` defaults to 5; the ID defaults to the start of the current branch name |
| `tonka near <path[:line]> [--limit N]` | The exact line ranks first, then other anchors, then commits. The limit applies to matches and reasons per match |
| `tonka adopt [path] [--area A] [--text] [--write] [--verbose]` | Gives plain TODOs in comments an ID. Dry run unless `--write` is passed. `--verbose` lists skipped binaries |
| `tonka done <id> [--discard]` | Deletes the item's file. `--discard` allows loss of uncommitted item text. Anchors still block closure |
| `tonka lint [--changed] [--format github]` | Checks anchors, item files and trailers. For CI and pre-commit |
| `tonka hook install` | Installs the `commit-msg` hook that adds trailers from the branch name |
| `tonka help agents` | Short usage guide written for coding agents |

### What `tonka lint` checks

- Anchors that point to an ID missing from the items directory. This covers closed items too, since `done` deletes the file.
- Duplicate IDs, and item files whose name doesn't match the ID inside.
- Files in `TONKA/` that don't parse, or a missing or unknown version header.
- `Work:` trailers that point to an ID that never existed (with `--changed`, only in the commits being checked).
- A likely typo in an anchor if a single invalid suffix character has one unambiguous match among open items. Plain TODOs are ignored.
- Files the scanner could not read. A scan warning is a problem, never a silent pass.

`--changed` checks source lines and commits that differ from the merge base with the default branch. It checks each touched item file in full, even if the diff only removes lines. If an item disappears or becomes invalid, it scans for anchors that just became orphaned. A monorepo with thousands of old TODOs can adopt `tonka` without fixing them all first.

A diff is not a full list of what changed in every file. Git calls a UTF-16 file with a BOM binary and writes no hunks for it, while the scanner reads it through the same BOM sniffing `grep-searcher` does. Those files are compared line by line against the base copy, so `--changed` and `review` agree with a full scan without flagging lines that did not change. `review` applies the scanner's ignore rules to removed anchors too: a file Tonka does not read never contributes an addition, and it must not contribute a removal. The one exception is a file the branch deleted: it has no working copy left to walk, so its removed anchors are reported, and Tonka cannot check whether the base tree ignored it.

File problems print as `file:line:col: message` (scan warnings omit the position), which editors and most CI systems pick up without a plugin; commit problems print as `hash: message`. `--format github` prints GitHub Actions annotations.

When a shallow clone lacks the history to verify a `Work:` trailer, lint exits with 2 and reports which IDs it could not verify. Other problems still appear in the same run. Fetch the complete history with `git fetch --unshallow` or `fetch-depth: 0` in CI.

### `tonka adopt`

It rewrites other people's code, so it is careful by default.

- Dry run unless `--write` is passed. The dry run prints one line per item and the exact unified diff. `--write` creates the item files and rewrites the TODOs, and prints no diff.
- Only uppercase plain `TODO` is adopted. `TODO(...)`, `FIXME` and `HACK` are left alone, so a malformed anchor is never rewritten.
- The area comes from `--area` or from the path (`packages/auth/...` becomes `auth`).
- Line endings and encoding are preserved. CRLF files stay CRLF, UTF-8 and UTF-16 BOMs survive, and a missing final newline stays missing.
- Each source is replaced through a temporary file in the same folder, so a reader sees the old bytes or the new ones and never a truncated file. A failed run puts back the sources it wrote and removes the items it created, but only where the bytes are still its own: a file edited in the meantime is kept, named in the error, and left for the user to review.
- Item files are written before the sources. A run killed in between leaves items without anchors, which is harmless; the reverse order would leave anchors pointing at items that do not exist.
- It only rewrites `TODO` inside a real comment. Strings, templates, regexes and identifiers are code, and so are documentation comments and Markdown text. The language comes from the file extension; a format it does not read is skipped with one warning, and `--text` restores the older textual search for it.
- IDs are generated per run, so a later `--write` can use different suffixes than the dry run.
- No commit. The new item files and the rewritten sources stay in the working tree for review.

## Agent cost

| Piece | Context cost |
|---|---|
| CLI | Zero until called |
| `AGENTS.md` section | A few lines added by `tonka init`, pointing to `tonka help agents` or the skill |
| TODOs with IDs | Zero, they are already in the files the agent reads |
| Items directory | Zero unless the agent reads it |
| Commit trailers | Zero |
| `tonka lint` | Zero, it runs in CI and never reaches the agent |

## Performance budget

"Milliseconds" holds for small repos. In a repo with 100k+ files, on Windows with Defender and a cold file cache, a full scan can take seconds, and `git log` over a long history adds to that. The budget:

| Operation | 10k files | 100k files |
|---|---|---|
| `tonka show <id>` | under 300 ms | under 2 s |
| `tonka lint --changed` | under 300 ms | under 1 s |

- `tonka show` reads trailers from the latest 5,000 commits by default. `--all-history` removes that limit. The lookup for an individual closed item follows its file path back through all available history.
- `tonka lint --changed` scans only the changed files unless an item disappeared, in which case it scans for anchors that just became orphaned.
- The file benchmark runs the same `check::run` as the CLI. The history benchmark measures a different cost: `cargo run --release -p tonka-core --example history -- --items 2500` generates 5,002 commits and reports median lookup times. It checks the results without imposing a timing threshold.
- Measured with the benchmark, release build on Windows 11, warm cache: 10k files, show 113 ms and lint --changed 243 ms; 100k files, show 663 ms and lint --changed 865 ms (about 1.0 s on slower runs). The benchmark allows 1.5x on Windows for Defender and filesystem overhead. CI runs the same benchmark on Ubuntu with the table's numbers. `git diff` dominates the 100k lint path, so measure before adding work there.

```text
cargo run --release -p tonka-core --example perf -- --files 10000
cargo run --release -p tonka-core --example perf -- --files 100000
```

## Implementation

### Language

Rust. See [ADR-0001](docs/adr/0001-rust.md). The ripgrep crates (`ignore`, `grep-searcher`, `grep-regex`) give us the hard parts of scanning for free, and the result is one small binary for Windows, Linux and macOS. Go was the fallback and is still the answer if Rust slows the MVP down more than the crates save.

### Structure

A Cargo workspace with two crates.

- `tonka-core`: the library. Items directory reader and writer, anchor scanner, ID generation, lint rules, and a `Git` trait for everything that touches history. No console output, no `process::exit`.
- `tonka`: argument parsing with `clap`, output formatting, exit codes. The package name is `tonka`, so `cargo install tonka` will work once the crate is published; the directory is `crates/tonka-cli`.

The `Git` trait is implemented by shelling out to `git` at first. Tests use a fake implementation or a real repo in a temp directory. Switching to `gix` later only touches the implementation, and only if shelling out breaks the performance budget.

### Testing

- Snapshot tests of every command's text and JSON output, with `insta`. The output is a contract, so any change has to show up in a reviewed diff.
- Item file tests: one line per file, BOM, CRLF, empty files and two-line files.
- Merge tests with real git in a temp directory: two branches add different items, close adjacent items, add next to a closed item, edit the same item and close it. Different items must merge cleanly; the same item must conflict.
- `why` tests with real git: a normal commit, a renamed file, a squash merge and a commit without a trailer.
- Workspace tests: discovery stays inside the git root, two `tonka new` runs in one worktree do not lose an item, and item files are readable.
- `init` tests: a new `AGENTS.md`, an existing file with content, a second run that changes nothing, and JSON output.
- `lint --changed` tests: a changed line, an untracked file, a deleted item file that orphans an anchor, and a scan warning.
- Scanner tests over a fixture tree with CRLF files, non-UTF-8 files, UTF-16, ignored paths, binary files and the `TONKA/` directory.
- The performance benchmark above, run in CI on Ubuntu.

The repository tracks its own work in `TONKA/`. The benchmark item was closed with `tonka done perf-ny7x` and is read back from history.

### Distribution

The first candidate uses the existing native CI runners. A [packaging script](.github/package.sh) builds one archive and SHA-256 checksum per target. A second runner downloads and tests the archive without checking out the repository. Revisit `cargo-dist` when we need installers or package manager integration.

Run `ci` manually to test the [full matrix](docs/install.md) without a tag. Pushing a `v*` tag runs the same checks and requires the tag to match the workspace version, for example `v0.1.0-rc.1`. Neither path publishes a release. To reproduce one archive locally, run `bash .github/package.sh x86_64-pc-windows-msvc` from the root with the native target for your machine. The files go in `target/dist/`.

Keep both crate versions and the exact `tonka-core` dependency in sync. Run `cargo package --workspace --locked` on stable Rust to verify both crates together. Before a public release, check the name and license, make sure the repository links work for readers and confirm the crate names again. Publish `tonka-core` first. Once the index lists it, verify and publish `tonka`, then test `cargo install --locked tonka --version 0.1.0-rc.1` outside the checkout with the published version. A prerelease needs an explicit version.

Homebrew, Scoop or winget and an npm wrapper are future options. The npm name `tonka` belongs to an unrelated package.

### Editor support

[TODO Tree settings](CONTRIBUTING.md#todo-tree) highlight anchors in VS Code. An LSP for hover and go-to-definition on IDs can wait until people ask for it.

## Alternatives considered

- **MCP server.** Dropped because of token cost and client lock-in. A thin MCP wrapper over the CLI can be added later if someone needs it.
- **Folder per feature (OpenSpec style).** Dropped. Too much structure for most changes, and the plan is more useful as anchors in the code.
- **One sorted `TONKA` file.** Dropped. Adjacent closes and adjacent add/close pairs produce normal merge conflicts, including on hosted PRs. A one-line file per item keeps different items on different paths. See ADR-0007.
- **File per task (Backlog.md style).** Accepted in the minimal form: one line per file, named by ID. It solves the merge problem without the clutter of a full task file.
- **Items file with a status column and `merge=union`.** Dropped. Hosted PR merges ignore `merge=union`, and a status change on one branch plus a title edit on another can leave two lines with the same ID. Deleting the item file avoids both.
- **`@work` implementation markers.** Dropped. `git blame` plus trailers gives the same trace without extra comments in the code.
- **Real comment parsing per language.** Dropped for now. A strict regex is enough given the ID format.
- **More states (`doing`, `blocked`).** Dropped. `doing` can be derived from commits or anchors on a branch that isn't merged. `blocked` leads to dependency tracking, which is out of scope.
- **git-bug.** Stores issues as git objects in their own refs, with no files in the tree, and bridges to GitHub, GitLab and Jira. Clean, but invisible in diffs and unreadable with `cat`, which matters for agents. Worth keeping in mind as a storage backend.
- **External tracker as the store.** A good fit for teams already on GitHub Issues or Linear. In that mode `tonka` would only handle the code side. Not part of the first version.

## Roadmap

1. **Walking skeleton.** Done. Items directory with a version header, anchor scanner, `new`, `show` and `lint`, running in the CI of the `tonka` repo.
2. **Daily use.** Done. `ls`, `done`, trailers in `show`, `hook install`, `help agents`, `lint --changed` and `--format github`.
3. **Adoption.** In progress. Native candidates include the agent skill. The website and [CI example for other projects](CONTRIBUTING.md#github-actions-for-other-repositories) cover the first task and pull request. Public releases, package managers and a pre-commit hook are still pending.
4. **Only if people ask.** A thin MCP wrapper, an LSP, sync with GitHub Issues, a scan cache.

## Open questions

- Name of the npm wrapper package, since `tonka` is taken there. Check Scoop and winget too before the first release.
- Whether to ship `tonka migrate` for the old single-file format, or leave migration as a manual step. The current build refuses a `TONKA` file with a clear message.

## To verify before relying on it

- That hosted PR merges use the same line-based merge as local git. The adjacent conflicts that killed the single-file format were reproduced locally and are covered by tests; the per-item layout does not depend on any merge driver.
- Check the public use of the Tonka name before launch. An available package name does not settle trademark rights.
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
