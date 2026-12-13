# When to use Tonka

Suppose a request fails on the first try. You decide to retry it up to three times.
Where should that decision live?

## A plain TODO

```js
// TODO: retry failed requests
```

Keep it plain if you just need a reminder. You can search for it with `git grep TODO`.
Once you delete it, finding the old comment means searching the history.

## A tracked TODO

```js
// TODO(net-7f3k): retry failed requests
```

Use an ID when the change spans multiple files or you expect to revisit it.
`tonka show net-7f3k` brings the comments and linked commits together.
The task is a one-line file in `TONKA/`. Commit it before you close it.

You can start with a single file. In a project set up with `tonka init`,
`tonka adopt client.js` previews what would change. Only `--write` applies the diff.

## Git history

`git blame` finds the commit that last changed a line. `tonka why client.js:1` uses
that commit's `Work:` trailers to look up the tasks, including closed ones.
If the commit has several IDs, Tonka shows them all. It can't tell which one
motivated a particular line. `--explain` shows whether the line also names a task.

Keep the reason for choosing three retries in the commit message or the issue.
Tonka can find the link, but it can't recover a decision nobody wrote down.

## GitHub Issues and other trackers

Use an issue for discussion, screenshots, milestones and decisions that involve
people outside the repository. Put the issue URL in the Tonka description if
the implementation needs a link back. Tonka doesn't sync statuses or close issues.

If you'd rather keep issue data out of the working tree entirely, [git-bug](https://github.com/git-bug/git-bug)
stores it in separate Git refs. Tonka uses regular files so the tasks appear in the
same diff as the code. Anyone with repository access can read the committed task history.

## If you stop using Tonka

The comments, task files and commits stay readable. No export is necessary.
Remove the [optional hook](../CONTRIBUTING.md#optional-hook) and any Tonka CI step
before uninstalling the binary. See [installation](install.md#update-or-remove).
