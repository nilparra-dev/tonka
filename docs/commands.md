# Tonka command reference

Run `tonka <command> --help` for the options in your [installed version](install.md).
Tonka writes files but never stages or commits them.

- Setup: [help](#help), [doctor](#doctor), [init](#init), [hook](#hook)
- Items: [new](#new), [edit](#edit), [adopt](#adopt), [done](#done), [reopen](#reopen)
- Queries: [ls](#ls), [show](#show), [resume](#resume), [near](#near), [why](#why)
- Branches: [review](#review), [lint](#lint)
- Reference: [paths](#paths), [limits and totals](#limits-and-totals), [JSON and exit codes](#json-and-exit-codes)
- Troubleshooting: [without Git](#without-git), [shallow clones](#shallow-clones), [interrupted writes](#interrupted-writes)

## Setup

### help

`tonka help [command ...]` prints usage, for example `tonka help hook install`. `tonka help agents` prints the short agent guide.

- `-h` prints a summary, `--help` the full help.
- `tonka -V` prints the package version. `tonka --version` adds the build commit when known.
- `--json` goes before or after a command. Help and version output stay in plain text.

### doctor

`tonka doctor` checks the executable, workspace root, Git, clone depth, item format and `commit-msg` hook without changing them. Read `issues` in `--json` for fixes. `revision` is the build commit or `null`, not the project's `HEAD`. A missing hook is fine.

### init

`tonka init` creates `TONKA/README` with the header `# tonka 2` and adds the work-tracking section to `AGENTS.md` once. It won't overwrite an invalid header or convert a single `TONKA` file. See [migration](migration.md).

### hook

`tonka hook install [--force]` installs or updates Git's `commit-msg` hook at the path reported by `doctor`. `--force` replaces a foreign hook. To keep an existing shell hook, call `tonka hook commit-msg "$1"` from it instead. This internal command edits the message file and prints nothing on success.

On a branch named `<id>-topic`, the hook adds `Work: <id>` if the item is open locally or in `HEAD`, including the commit that closes it.

## Items

### new

`tonka new <title> [--area AREA] [--owner NAME]... [--desc TEXT]` creates `TONKA/<id>` and prints the ID. JSON returns `id`.

```sh
tonka new "Passkey login" --area auth --owner ana --owner nil --desc "One key per device"
```

Areas match `[a-z][a-z0-9]*`. Tonka derives the area from the current folder (`packages/auth/src` gives `auth`), then the project name, then `misc`. The suffix has four lowercase Crockford base32 characters. Use the generated ID.

Keep titles and descriptions on one line. A standalone `|` separates the description and cannot appear in the title. Owners accept an optional `@`, then letters, digits, `_`, `.` or `-`.

### edit

`tonka edit <id> [--title TEXT] [--owner NAME]... [--desc TEXT] [--clear-owners] [--clear-desc]`

Change at least one field of an open item. Omitted fields keep their values. Repeat `--owner` for every owner to keep. Clear a field instead of setting it, never both. Commit the new text before closing.

### adopt

`tonka adopt [path] [--area AREA] [--write] [--text] [--verbose]`

Preview items and diffs for plain uppercase `TODO` comments. Tonka skips existing anchors, `FIXME`, `HACK`, strings, doc comments and unsupported languages. `--text` searches plain text instead, including code and strings.

`--area` overrides the area derived from each file. `--verbose` lists skipped binaries on stderr. `--write` scans again, creates items and rewrites the sources. Preview IDs are not reserved. JSON includes `write`, `items` and `files` with their diffs.

### done

`tonka done <id> [--discard]` removes the item file. First remove completed anchors and commit the item text. `--discard` gives up uncommitted text, which Git can't recover. It doesn't bypass remaining anchors, likely typos or scan failures.

The `done` response confirms removal. Queries report `pending` and read the text from `HEAD` until you commit the deletion. Staging alone doesn't record a closure.

### reopen

`tonka reopen <id>` restores a committed closure under its original ID, including from [paired squash trailers](adr/0009-squash-closures.md). It won't replace an existing path. Commit the restored file. For a pending deletion, [restore from HEAD](#interrupted-writes) instead.

## Queries

### ls

`tonka ls [--area AREA] [--done] [--limit N]` lists open items by ID with anchor counts. `--done` lists recorded closures with the closing commit instead. `--area` filters either list.

### show

`tonka show <id> [--all-history] [--limit N]` prints status, item text, anchors and matching `Work:` commits, newest first. `unknown` means an anchor or trailer mentions an ID without a known item. No evidence at all gives exit 2.

`tonka show <id> --trailers` exports one committed closure for a squash. It doesn't accept `--all-history` or `--limit`.

### resume

`tonka resume [id] [--limit N]` shows the item, up to five anchors and five recent commits by default, plus the closing commit if known. JSON sets `closed_by` to `null` otherwise. Omit the ID on an `<id>-topic` branch.

### near

`tonka near <path[:line]> [--limit N]` ranks exact line anchors first, then other anchors in the file, then commits touching the path. Directories include descendants. Deleted files and zero matches are valid.

### why

`tonka why <file:line> [--explain]` follows `git blame` to the commit's `Work:` trailers. A commit may cover unrelated changes. `--explain` also checks the line itself and shows `anchor`, `commit-only` or `anchor+trailer`. JSON lists `anchor`, `trailer` or both in each item's `evidence`. Uncommitted lines have `commit: null` and can still have anchors.

## Branches

`review` and `lint --changed` compare from the merge base of `HEAD` and `--base REF`, a branch or commit. Without a ref, Tonka tries `origin/HEAD`, `main`, `master`, `origin/main`, then `origin/master`. For a PR, pass the actual target. Both commands include staged, unstaged and untracked changes by default.

### review

`tonka review [--base REF] [--committed] [--limit N]` reports item changes, added and removed anchors, linked commits and unlinked commits. `--committed` compares to `HEAD` only. With Git older than 2.43, local `.gitattributes` can still affect binary detection.

`tonka review [--base REF] --trailers` always reads committed history. It exports `Work:` and `Work-Closed:` pairs for closures a squash would lose. It skips open items and items present at the merge base. No matches means empty stdout or an empty JSON `trailers` array. Don't combine with `--limit`. See [squash instructions](../CONTRIBUTING.md#squash-merges).

### lint

`tonka lint [--changed [--base REF]] [--all-history] [--format text|github]`

Check item files, anchors and `Work:` trailers. `--changed` checks changed lines and branch commits, including whole touched item files and anchors left behind by removed items. `--base` requires `--changed`.

The default `text` format prints `file:line:col: message`. `github` prints Actions annotations. `--json` overrides both.

## Paths

The workspace root is the Git working tree root. Outside Git, Tonka uses the nearest directory at or above the current folder containing `TONKA/`, or the current folder if none exists.

- `near` and `why` use root-relative paths even from a subfolder. You can also pass an absolute path inside the workspace. Quote spaces. Lines start at 1. `why` needs an existing line in a text file. `near` takes literal paths, not globs.
- `adopt` with no path scans the whole workspace. An explicit file or directory starts at the current folder. Use `tonka adopt .` to preview just that subtree.
- The anchor scanner reads `TODO(<id>)`, `FIXME(<id>)` and `HACK(<id>)` anywhere in text, even outside comments. It respects `.gitignore` and `.ignore` and skips `.git`, `TONKA/` and binaries.

## Limits and totals

`--limit N` caps each list independently after filtering or ranking. It limits output, not the scan. Use `--limit 0 --json` for counts and empty lists. JSON includes `totals` before truncation when a limit applies. Only `resume` applies a limit by default.

| Command | Top-level `totals` |
|---|---|
| `ls` | `items` |
| `show`, `resume` | `anchors`, `commits` |
| `near` | `matches` |
| `review` | `items`, `commits`, `unlinked`, `anchors.added`, `anchors.removed` |

Two commands also report nested `totals`. `near` counts `reasons` per match. `review` counts `anchors.added`, `anchors.removed` and `commits` per item.

`show`, `resume` and full `lint` search the latest 5,000 commits for `Work:` trailers. Use `show --all-history` or `lint --all-history` for all reachable commits. The cap doesn't apply to item file history or the commit range in `lint --changed`.

## JSON and exit codes

Read one document from stdout with `--json`. Diagnostics go to stderr. Check for `"schema": 1` and allow new fields. [ADR-0006](adr/0006-output-contract.md) defines the output contract. For example, `tonka ls --limit 0 --json` with one open item prints:

```json
{"schema":1,"items":[],"totals":{"items":1}}
```

| Exit | Meaning |
|---|---|
| `0` | Success, including empty results and a review with unlinked commits. |
| `1` | `doctor` found `issues` or `lint` found `problems`. Each lint problem has `path`, `line`, `column`, `rule`, `id` and `message`. Unknown positions and IDs are `null`. |
| `2` | Usage, input or environment error. Branch on `error.code` and display `error.message`. |

`tonka show bad --json` exits 2:

```json
{"schema":1,"error":{"code":"invalid_input","message":"invalid id \"bad\""}}
```

Other codes include `usage`, `io_error`, `git_error`, `anchors_left`, `scan_warnings`, `uncommitted_item` and `incomplete_history`. If stdout fails, expect a diagnostic on stderr instead of JSON. A reader closing a pipe early doesn't change the exit code.

## Without Git

`init`, `new`, `edit`, `adopt`, `ls` and full `lint` work on local files. `show`, `resume <id>`, `near` and `why --explain` can use local anchors, but there are no commits to consult. `ls --done` is empty and `doctor` reports the missing setup.

Branch comparisons, hook installation, recorded closures, trailer export and reopening need Git. Without a committed copy, `done` refuses unless you explicitly discard the text.

## Shallow clones

Older closures, blame and the merge base may be missing. `new` and `adopt` warn that a past ID could be reused. If `lint` can't verify a trailer, it exits 2 with `incomplete_history` and still returns other `problems`. Run `git fetch --unshallow`, fetch the target branch if missing and retry. `--all-history` doesn't fetch commits. Use [full history in CI](../CONTRIBUTING.md#github-actions-for-other-repositories).

## Interrupted writes

Tonka replaces individual files atomically, not a whole batch. Start with `git status --short`, `git diff` and `git diff --cached`. Inspect untracked files separately.

- After `init`, review `AGENTS.md` and rerun `tonka init` if needed. After `new`, check `tonka ls` before creating another item.
- If `edit` or `done` reports a lock, remove only `TONKA/.<id>.edit.lock` after confirming no edit or close is running. Read `tonka show <id>` before retrying.
- To undo a pending deletion, first check for staged edits you need to keep. From the root, run `git restore --source=HEAD --staged --worktree -- TONKA/<id>` with the actual ID.
- `adopt --write` creates items before rewriting sources. If interrupted, match any new items without anchors to the remaining TODOs. Add their IDs to those comments before retrying, or a new run will create duplicate work under fresh IDs. If rollback kept a later edit, check the reported file for anchors pointing to missing items. Preserve the edit and fix those links before adopting again.

Review the resulting files and run `tonka lint` before committing.
