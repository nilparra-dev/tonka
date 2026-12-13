---
name: tonka
description: Workflow for repositories that track work with tonka. Use when a repository has a TONKA/ directory or its AGENTS.md says it uses tonka, and before creating, closing or linking tracked work. Covers TONKA/ item files, TODO(<id>) anchors in code, "Work: <id>" commit trailers, and the tonka new, show, ls, why, review, resume, near, adopt, done and lint commands.
---

# tonka

tonka tracks work in three places, and owns no data of its own:

- `TONKA/` has one file per open item, named by its ID. The file is one line: ID, title, optional `@owner`s, optional description after ` | `.
- `TODO(<id>)`, `FIXME(<id>)` and `HACK(<id>)` comments mark the places in the code where the work goes.
- `Work: <id>` trailers link commits to items. Closed items live only in git history.

An ID is an area, a dash and four lowercase Crockford base32 characters, like `auth-7f3k`.

## Before you start

- No `TONKA/` directory means the repository does not use tonka. Don't run `tonka init` unless the user asks for it.
- Run `tonka help agents` once per session. It comes with the installed binary, so it is the source of truth for the commands that exist. If it disagrees with this skill, follow the binary.
- If `tonka` is not on the PATH, tell the user. Don't track work in some other way.
- Run `tonka doctor` to check the binary path, repository root and hook without changing them. On exit 1, check `issues` in `tonka doctor --json` for fixes. If a command is missing, compare `tonka --version` with the commit the skill came from. Update the binary and skill from the same archive.

## Working on an item

When resuming work on a recorded closure, use `tonka reopen <id>` to restore the original item and commit the file. It also reads paired squash trailers. If the deletion is still pending, the file is in `HEAD` instead.

1. Read it with `tonka show <id>`. It prints the title, description, anchors as `file:line` and commits that carry its trailer. Use `--limit 5` for the first five anchors and five most recent matching commits.
2. Work on a branch named `<id>-topic`, for example `auth-7f3k-passkeys`. With the hook installed (`tonka hook install`), commits on that branch get `Work: <id>` until the closure is committed. Without the hook, add the trailer yourself as the last paragraph of the message:

   ```text
   feat(auth): validate webauthn challenge

   Work: auth-7f3k
   ```

   A commit that touches several items can carry several `Work:` lines in the same trailer block; a blank line between them leaves only the last visible to tonka.
3. Delete each anchor once its step is done. The remaining anchors show what is left.
4. Close the item with `tonka done <id>` once no anchors are left and the item text is committed. Commit the deletion with the implementation when committing is in scope. If the item is new or edited and you cannot commit it, leave it open and tell the user. Don't use `--discard` unless the user asks to discard the uncommitted text.
5. `pending` means the deletion has not been committed. `resume` still has the text from HEAD.
6. Before a squash, commit the closures and run `tonka review --base <target> --trailers` on the feature branch. Put the entire output in one trailer block at the end of the squash message. It skips open items and deletions already visible against the merge base. For a single item, use `tonka show <id> --trailers`.

## Planning new work

1. Create the item with `tonka new "Title" --area <area>`. It prints the new ID. Add `--desc "..."` for a one-line description and `--owner <name>` when the user names an owner. The area is usually the package or folder (`auth`, `billing`). Leave it out and tonka uses the current folder.
2. Write the plan into the code as anchors, one per step, at the place where the change goes:

   ```ts
   // TODO(auth-7f3k): validate challenge before saving
   ```

   The plan then has exact locations and is reviewed as a normal diff. Use plain `TODO` for things you are not tracking.
3. Work with no place in the code yet (an epic, a bug not located yet) is just the item file. Add anchors once you know where the change goes.

- Plain `TODO` comments already in the code can become items with `tonka adopt [path]`. Show the preview and pass `--write` only when the user asks. Use the IDs from the write, since the preview does not reserve them. `--verbose` lists skipped binary files.

Don't write a task file, checklist or plan document next to the item. The item file stays one line. Longer design notes go in the PR description or an ADR.

## Finding context

- Start a session on an item with `tonka resume [id]`: a bounded view of its status, title, description, pending anchors, latest commits and, for a done item, the closing commit. The ID defaults to the current branch item and `--limit N` defaults to 5.
- `tonka near <path[:line]>` finds the work around a path or line: exact line first, then other anchors in the file, then commits that touched it. An empty result is a valid answer.
- `tonka why <file:line> --explain` distinguishes a direct anchor on that line from the `Work:` trailers on the commit. A trailer alone can refer to another change in the same commit.
- `tonka ls` lists open items with their anchor count. `tonka ls --area <area>` filters by area, and `tonka ls --done` lists closed items from history.
- `tonka show <id> --all-history` reads the whole history when the latest commits are not enough.
- `tonka review` includes staged, unstaged and untracked work. Use `tonka review --committed` for the branch as committed. Use `tonka lint --changed` for pass/fail.
- `near` and `review` accept `--limit N`. Use `--limit 0 --json` for counts before requesting details.
- Use `--json` for scripts. Check the exit code and read `error.code` and `error.message` on exit 2. A shallow clone can lack the history to verify a trailer.

## Checks

Run `tonka lint` before you finish. It exits with 1 when an anchor points to a missing or closed item, when an item file is broken or duplicated, or when a `Work:` trailer names an ID that never existed. It exits with 2 when it cannot check, such as a shallow clone that lacks the history for a trailer; fetch the full history and rerun. In a repository with old problems, `tonka lint --changed` checks only what differs from the default branch.

An anchor pointing to a closed item means the TODO was left behind or the item was closed too early. Ask the user which one before you change anything.

## Don't

- Edit item files by hand. Use `tonka edit <id>` with `--title`, `--desc` or `--owner`. Repeat `--owner` for every owner to keep. Use `--clear-desc` or `--clear-owners` to remove those fields. Read the item again after a conflict.
- Reuse an ID or make one up. `tonka new` generates them.
- Rename or move `TONKA/`, or add files to it other than item files and `TONKA/README`.
- Use `tonka` for the user's private notes or for your own session scratch work. Items are shared with everyone who works on the repository.
