# From TODO to commit

Write a TODO, replace it with code and use `tonka why` to find the task after
the comment is gone. [Watch the 16-second example](../web/public/quickstart.gif)
or follow along in a new repository.

## Install Tonka

Install Git. With Node.js 22 or newer, run:

```sh
npm install -g @udyat/tonka
```

Without Node.js, use the [direct installers](install.md#direct-installers),
[Homebrew](install.md#homebrew), [Scoop](install.md#scoop) or [Cargo](install.md#from-source).

Check `tonka --version`. If you have multiple installations, `tonka doctor`
shows which binary your shell found. Older builds may not have `doctor`.
Use `type -a tonka` or `Get-Command tonka -All` in PowerShell.

## Commit an open task

Use Bash or Git Bash with a Git author configured. Start in a directory where
`tonka-demo` doesn't exist. Keep this terminal open so it remembers `$id`.

```sh
git init tonka-demo
cd tonka-demo
tonka init
id=$(tonka new "Allow three retries" --area net)
echo "// TODO($id): set the retry limit" > client.js
git add TONKA AGENTS.md client.js
git commit -m "Plan retries" -m "Work: $id"
tonka show "$id"
```

`init` creates `TONKA/` and adds a section to `AGENTS.md`. `show` finds the
comment on line 1 of `client.js`. The first commit preserves the title in Git.

## Replace the TODO

```sh
echo "export const retries = 3;" > client.js
tonka done "$id"
git add -u -- client.js "TONKA/$id"
git commit -m "Set retry limit" -m "Work: $id"
tonka why client.js:1
```

`done` removes the task file. The second commit records that deletion and links
the replacement code to the same ID. The last command prints your ID,
**Allow three retries**, `(done)` and the commit that changed the line.
Run `tonka resume "$id"` to see both commits.

## Trace a line in Tonka

For a real example, run `tonka show cli-y49w` in a full clone of Tonka.
This task introduced the `adopt` command. The line that inserts a task ID
was [line 494](https://github.com/nilparra-dev/tonka/blob/a9f8871f67866f6f6c28288dbe2c21d707960997/crates/tonka-core/src/adopt.rs#L494)
in the original implementation. The file has grown since then.

To reproduce the website demo without switching your current branch,
create a separate worktree at the commit that closed the task:

```sh
git worktree add --detach ../tonka-trace 97fb8d1
cd ../tonka-trace
tonka why crates/tonka-core/src/adopt.rs:494 --explain
```

`commit-only` means the [commit](https://github.com/nilparra-dev/tonka/commit/a9f8871)
linked the task. The line itself has no anchor. A commit can link more than one task.

## Hand work to an agent

Start with `tonka help agents`. On a branch named after an item, `tonka resume`
shows what remains. Use `tonka near client.js:1` to find related work and
`tonka why client.js:1 --explain` to check the evidence.

In a project with a remote, compare the branch to its actual target:

```sh
tonka review --base origin/main
tonka lint --changed --base origin/main
tonka review --base origin/main --trailers
```

Review includes local changes unless you pass `--committed`. Before a squash,
commit all closures and paste the entire trailer export in one block at the
end of the squash message. See the [command reference](commands.md#review)
and [agent skill](../skills/tonka/SKILL.md).
