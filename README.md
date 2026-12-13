# tonka

tonka tracks work where it lives in the code. Every open item gets a short ID and a one-line file in `TONKA/`. Work that has a place in the code lives as a `TODO(<id>)` comment next to it. Commits link back with a `Work: <id>` trailer.

There is no database, server or index. The files and git history are the source of truth, so dropping tonka leaves readable TODOs and readable item files.

## Install

For a prebuilt candidate, follow the [Windows, Linux and macOS instructions](docs/install.md). The archives are CI artifacts. There is no public release or package manager install yet.

With Git, Rust 1.88 or newer and read access to this repository:

```sh
cargo install --locked --git https://github.com/nilparra-dev/tonka
```

From a local checkout:

```text
cargo install --locked --path crates/tonka-cli
```

See the [command reference](docs/commands.md), [changelog](CHANGELOG.md) and [contributing guide](CONTRIBUTING.md).

### Check the installation

`tonka -V` prints the package version. `tonka --version` also shows the source commit when available. Compare it with `cargo run --locked -p tonka -- --version` in a checkout. `tonka doctor` identifies the executable and the repository. In JSON, `revision` is the build commit, not the current repository's `HEAD`. It is `null` when the source has no revision information.

```text
$ tonka doctor
binary: /usr/local/bin/tonka
version: 0.1.0-rc.1
root: /src/app
git: git version 2.43.0
repository: true
shallow: false
format: 2
commit-msg: missing (/src/app/.git/hooks/commit-msg)
$ tonka doctor --json
{"schema":1,"binary":"/usr/local/bin/tonka","version":"0.1.0-rc.1","revision":null,"root":"/src/app","git":{"version":"git version 2.43.0","repository":true},"shallow":false,"format":"2","hook":{"path":"/src/app/.git/hooks/commit-msg","status":"missing"},"issues":[]}
```

`doctor` only reads the setup. It exits 0 when the checks pass and 1 when it finds problems, including missing Git, a shallow clone or a bad format header. Each issue includes a fix. Outside a Git repository, `shallow` and the hook path are `null`. Exit 2 means the check itself failed.

The hook is optional. Its status is `missing`, `tonka`, `foreign`, `disabled` or `unavailable`. The path follows Git's `core.hooksPath` and linked worktrees.

## Use

```text
$ cd my-project
$ tonka init
ready TONKA/
updated AGENTS.md
next: tonka new "First task"
      tonka hook install

$ tonka new "Passkey login" --area auth
auth-7f3k

$ cat TONKA/auth-7f3k
auth-7f3k  Passkey login

$ cat src/auth/webauthn.ts
// TODO(auth-7f3k): validate challenge before saving

$ tonka ls
auth-7f3k  1  Passkey login

$ tonka show auth-7f3k
auth-7f3k open  Passkey login
anchors 1
  src/auth/webauthn.ts:1  TODO validate challenge before saving
commits 0

$ git add TONKA/ AGENTS.md src/auth/webauthn.ts
$ git commit -m "Plan passkey login" -m "Work: auth-7f3k"
```

`tonka init` creates `TONKA/` and adds the work-tracking section to `AGENTS.md`, so agents know the project uses tonka.

Commit the item before closing it. Once you implement the change and remove the TODO, close the item and commit the deletion with the implementation:

```text
$ tonka done auth-7f3k
auth-7f3k done
$ git add -u TONKA/auth-7f3k src/auth/webauthn.ts
$ git commit -m "Validate WebAuthn challenge" -m "Work: auth-7f3k"
```

`tonka done` refuses while anchors remain or the item has uncommitted changes. If you mean to throw away the uncommitted item text, use `tonka done <id> --discard`. Git cannot recover a task that was never committed.

`done` confirms that the file was removed. Until you commit the deletion, `show`, `resume`, `review`, `near` and `why` report `pending` and use the item text from `HEAD`. Staging the deletion is not enough. `resume --json` returns `closed_by: null` and `ls --done` lists only recorded closures. If you revert a closure and run `done` again, Tonka waits for the new deletion commit.

### Reopen an item

`tonka reopen` restores the last valid item file with its original ID, title, owners and description. If a squash dropped the file history, it reads the matching `Work-Closed:` trailer. Commit the restored file to record the reopening.

```text
$ tonka reopen auth-7f3k
auth-7f3k reopened
```

With `--json`, the same command returns the restored item:

```json
{"schema":1,"id":"auth-7f3k","status":"open","title":"Passkey login","owners":[],"description":null}
```

The command exits 2 if Git history is unavailable, the closure is unknown or pending, or the item is already open. It never replaces an existing path. To undo a pending deletion, restore the item from `HEAD` instead.

### Edit an open item

```text
$ tonka edit auth-7f3k --title "Passkey login" --owner ana --owner nil
auth-7f3k edited
$ tonka edit auth-7f3k --desc "Keep one key per device" --json
{"schema":1,"id":"auth-7f3k","status":"open","title":"Passkey login","owners":["ana","nil"],"description":"Keep one key per device"}
```

Omitted fields keep their values. `--owner` replaces the owner list, so repeat it for every owner you want to keep. Use `--clear-owners` or `--clear-desc` to remove a field. Commit the edited file before closing the item.

`edit` also works in a `TONKA/` workspace outside Git. It exits 2 on missing or ambiguous input, a closed item or a conflicting change. If another writer changed the file, read it again before retrying.

### Why was this line written?

`why` and `near` take paths relative to the repository root, even from a subfolder. You can paste a path from `show` into either command. `why` needs an existing file and a line number. `near` can also find commits for a deleted file. An explicit `adopt` path starts at the current directory instead.

`tonka why` shows the items linked to the commit that last changed a line. If that commit covered several tasks, the links alone cannot tell you which one motivated the line.

```text
$ tonka why src/auth/webauthn.ts:42
auth-7f3k  Passkey login  (done)  4a1b2c3 Validate WebAuthn challenge
```

Run `tonka why src/auth/webauthn.ts:42 --explain` to see why each item appears. `anchor` means the line names the item directly. `commit-only` means only the commit's `Work:` trailer names it. `anchor+trailer` means both do.

A line with no commit is not an error: an untracked or brand-new file reports `uncommitted`, and `--explain` still shows the anchors on it. A file that does not exist, a binary file and a line past the end are reported before git gets a say.

The `commit-msg` hook adds the trailer from a branch named `<id>-topic`:

```text
$ tonka hook install
```

### Review a branch

`tonka review` answers what a branch adds before you merge it: which items it touches, which anchors appear or disappear, and which commits have no `Work:` link.

```text
$ tonka review --base main
base main  merge-base 4aa6172
commits 3  items 2  anchors +1 -2  unlinked 1

auth-7f3k  open  Passkey login
  item edited
  anchors +1 -1
    + src/auth.ts:3  TODO validate challenge
    - src/auth.ts:2  TODO old challenge
  commits 1
    d9a0b6c feat(auth): validate challenge

bill-2m9q  done  PDF invoices
  item removed
  anchors +0 -1
    - src/pdf.ts:2  TODO render totals
  commits 1
    3f1f629 feat(bill): render totals

unlinked commits
  dbcf220 refactor scanner
```

`--base` accepts a branch or commit. Tonka picks the default branch the same way as `tonka lint --changed`. By default, `review` compares the merge base to the working tree, including staged edits, unstaged edits and untracked files.

Use `tonka review --base main --committed` to review only what reached `HEAD`. It reads committed items, source files and ignore rules without changing your index or working tree. Git 2.43 or later also reads `.gitattributes` from `HEAD`. On older versions, local attributes can affect which files Git reports as binary.

`review --limit N` caps items, commits and unlinked commits separately. Within each item it also caps added anchors, removed anchors and commits separately. Use `--limit 0` for the summary. `review` exits 0 even when it finds something. Use `tonka lint --changed` for a pass/fail check.

Both sides of the diff follow the scanner: anchors are counted only in files Tonka would read, so an ignored file is not reported as an addition or as a removal. A file deleted by the branch still reports the anchors it took with it. A file git calls binary but Tonka can decode, such as UTF-16 with a BOM, is compared line by line, so `review` and `lint --changed` see the same anchors a full scan does.

### Resume an item

`tonka resume` gives the compact context for a new session on one item: status, title, description, pending anchors, the latest commits and, for a done item, the commit that closed it. The output is bounded, so an item with a long history does not fill the session's context.

```text
$ tonka resume
auth-7f3k open  Passkey login  @nil
  Store WebAuthn credentials per user, fall back to password.
anchors 6
  src/auth/webauthn.ts:1  TODO validate challenge before saving
  src/auth/webauthn.ts:3  TODO store counter
  src/auth/webauthn.ts:5  TODO handle timeout
  src/auth/webauthn.ts:7  FIXME reject replayed assertion
  src/auth/webauthn.ts:9  HACK temporary bypass flag
  ... 1 more
commits 6
  08dfc18 handle timeout
  e915ba8 store counter
  14dd372 add challenge validation
  a447b6c webauthn route skeleton
  e740dfa add credentials model
  ... 1 more
```

The ID defaults to the item ID at the start of the current branch name (`<id>-topic`), the same convention as the commit-msg hook. Pass an ID to read another item. `--limit N` defaults to 5 and limits anchors and commits separately; `--limit 0` prints the counts only. The command is read-only.

### Near a path

`tonka near <path[:line]>` answers which tracked work is related to a file, a directory or a line. It ranks the exact line first, then other anchors in the file, then commits that touched the path. Each match lists the reasons it appeared.

The path is used as written. A folder such as `app/[id]` is a real folder, not a git glob, and a directory still covers every file under it.

```text
$ tonka near src/auth/webauthn.ts:1
src/auth/webauthn.ts:1
matches 2

auth-7f3k  open  Passkey login
  anchor src/auth/webauthn.ts:1  TODO validate challenge before saving
  commit 7ce84df add credentials model

bill-2m9q  open  PDF invoices
  anchor src/auth/webauthn.ts:3  TODO render totals
```

The path may be relative to the repository root or absolute inside it. Spaces are fine. The `:line` suffix is optional and 1-based. A directory is accepted and covers the anchors and commits under it. No matches prints `matches 0` and exits 0: an empty answer, not an error.

`near --limit N` shows the first N matches and the first N reasons per match after ranking. `--limit 0` shows only the target and match count. In both `near` and `review`, `--json --limit N` includes `totals` before truncation, also on each returned match or item.

### Adopt plain TODOs

`tonka adopt [path]` gives plain `TODO` comments an ID, an item and an anchor in place. It is a dry run unless `--write` is passed: without it, nothing changes and no item is created.

```text
$ tonka adopt packages/auth
would adopt 1 item in 1 file
  auth-tt76  packages/auth/webauthn.ts:2  validate challenge before saving

--- a/packages/auth/webauthn.ts
+++ b/packages/auth/webauthn.ts
@@ -1,4 +1,4 @@
 export async function login() {
-  // TODO: validate challenge before saving
+  // TODO(auth-tt76): validate challenge before saving
   return null;
 }
```

- The path defaults to the repository root and takes a file or a directory. A relative path resolves from the directory the command runs in, so `tonka adopt .` inside a subfolder adopts only that folder. `--area` sets the area prefix for every new item; without it the area comes from each file's path, so `packages/auth/...` becomes `auth`.
- Only uppercase plain `TODO` is adopted. `TODO(...)`, `FIXME` and `HACK` are left alone.
- `adopt` replaces each standalone `|` with `-` in the item title and keeps the original comment text.
- Only a `TODO` inside a comment is adopted. A `TODO` in a string, a template, a regex or an identifier is code and stays as it is, and so is prose in a documentation comment (`///`, `//!`, JSDoc) or in Markdown text.
- The comment syntax comes from the file's language: Rust, C-family, JavaScript and TypeScript, Go, Java, PHP, Python, Ruby, shell, YAML and TOML, SQL, CSS, Lua, HTML and Markdown, PowerShell and Make. A file in a format it does not read is skipped, and the run says how many and which; pass `--text` to scan every file as plain text, as earlier versions did.
- Line endings and UTF-8/UTF-16 BOM encodings are preserved. A CRLF file stays CRLF, and a file without a final newline keeps it that way.
- Each file is replaced through a temporary in the same folder, so a reader never sees a half-written file and a failed run puts back what it wrote. A file that someone edits after the rewrite is kept and named in the error: undoing it would throw that edit away, so review its anchors and run `tonka adopt` again.
- Tonka writes item files before sources. If the process stops between writes, some new items may have no anchors. Match those IDs to the remaining comments before retrying or the next run will create duplicate items. See [interrupted writes](docs/commands.md#interrupted-writes).
- `adopt` counts skipped binary files on stderr. Pass `--verbose` to list their paths. Decoding warnings still name the file. A read failure stops `--write` before it changes anything.
- The preview reserves no IDs. `--write` scans again and can use different ID suffixes. If files or ignore rules change between runs, the set of matches can change too. Running it again leaves already adopted markers alone.
- No commit is made. Review the diff and the new item files, then commit when ready.

### Squash merges

If you open and close an item on the same branch, a squash drops both changes to `TONKA/<id>`. Before merging, run this on the feature branch after committing the closure:

```text
$ tonka review --base main --trailers
Work: auth-7f3k
Work-Closed: auth-7f3k  Passkey login
$ tonka review --base main --trailers --json
{"schema":1,"trailers":["Work: auth-7f3k","Work-Closed: auth-7f3k  Passkey login"]}
```

Paste the entire text output as the last paragraph of the squash commit message. Leave a blank line before the block and none between pairs. For just one item, use `tonka show auth-7f3k --trailers`.

The export reads committed history through `HEAD`, even with local changes. It prints one pair per ID in order. It skips open items and items already present at the merge base, since the squash records their deletion. If nothing would disappear, stdout is empty and the JSON `trailers` list is empty. A regular merge keeps the original commits.

Use the actual target branch as `--base`. A missing Git repository, an invalid base or `--limit` with `--trailers` gives exit code 2.

### For coding agents

`tonka init` adds the work-tracking section to `AGENTS.md`. `tonka help agents` prints a short guide. OpenCode can load the [full workflow](skills/tonka/SKILL.md) when the repository has a `TONKA/` directory. To install or update the skill, run the commands for your system from the extracted archive or the matching checkout. Back up any local edits to `SKILL.md` first.

```text
# macOS and Linux
mkdir -p ~/.config/opencode/skills/tonka
cp skills/tonka/SKILL.md ~/.config/opencode/skills/tonka/

# Windows PowerShell
New-Item -ItemType Directory -Force "$HOME\.config\opencode\skills\tonka" | Out-Null
Copy-Item skills\tonka\SKILL.md "$HOME\.config\opencode\skills\tonka\"
```

For long results, `tonka ls --limit 10` prints the first ten items after filtering. `tonka show <id> --limit 3` prints up to three anchors and three commits, newest commit first. Use `--limit 0` for counts. With `--json` and a limit, `totals` gives the counts before the limit. The limit controls output only. Use `--all-history` with `show` to look beyond the latest 5,000 commits.

Scripts can pass `--json` and read one document from stdout. Each lint problem includes `id` when Tonka can identify the item, otherwise `null`. Exit code 1 means `lint` or `doctor` found problems. Exit code 2 means the command failed. Read `error.code` and `error.message` for the reason.

If stdout fails, Tonka reports the error on stderr and exits 2. A reader closing a pipe early is normal.

## The `TONKA/` directory

```text
TONKA/
  README              # tonka 2
  auth-7f3k           Passkey login  @nil  | Store WebAuthn credentials per user.
  bill-2m9q           PDF invoices
```

One file per open item, named by its ID. The README's first line is the format version. `tonka new` writes a file, `tonka done` deletes it, and git keeps the history. Different items are different paths, so two branches that add or close different items merge cleanly.

The first line of `TONKA/README` must be `# tonka 2`. `tonka init` creates a missing README but refuses to overwrite an existing one with an invalid header.

If your repository still has a single `TONKA` file, follow the [migration guide](docs/migration.md) to split the open items and find older closures in Git.

Each item fits on one line. A standalone `|` separates the description, so `tonka new` rejects it anywhere in a title. Titles like `a|b` are valid. Longer descriptions belong in a PR or an ADR.

## Checks

```text
tonka lint                  # anchors, TONKA/ and trailers; exit 1 on problems
tonka lint --changed        # only lines and commits that differ from the default branch
tonka lint --format github  # GitHub Actions annotations
```

The scanner finds `TODO(id)`, `FIXME(id)` and `HACK(id)` in any text file, respects `.gitignore` and `.ignore`, and skips `TONKA/`. Both lint modes use the same exclusions. If you change a one-line item file, `--changed` checks the whole file and reports any anchors it leaves behind.

If `auth-7f3k` is open, `TODO(auth-7f3i)` may be a typo. Tonka suggests the correction and blocks `done` when exactly one open ID matches after replacing the invalid character. It ignores plain TODOs and ambiguous matches.

Use `fetch-depth: 0` with `actions/checkout` in CI. In a shallow clone, a missing item may be in the history Git omitted. `new` and `adopt` warn that an old ID could be reused. Run `git fetch --unshallow` before relying on closed items or checking old trailers.

## Status

Tonka tracks its own development. The first candidate is in testing. See [DESIGN.md](DESIGN.md) and [docs/adr](docs/adr/).

## License

<details>
<summary>MIT License</summary>

Copyright (c) 2026 Nil Parra

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

</details>
