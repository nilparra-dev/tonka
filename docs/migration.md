# Move a single TONKA file to TONKA/

If `TONKA/README` starts with `# tonka 2`, keep it. The original v2
README still works, including any notes below the header.

If `TONKA` is a regular file, current Tonka refuses to read or update it.
Changing its header won't convert it. [Version 1](adr/0004-items-file-format.md)
stored all open items together. [Version 2](adr/0007-one-file-per-item.md)
keeps the same item lines in separate files.

## Split the open items

1. Start at the repository root with a clean `git status --short`. Commit
   any edits to `TONKA` first. Run `git show HEAD:TONKA` and keep that
   text open in an editor. Check that the first line is `# tonka 1` and
   each nonblank line below it has a unique item ID. Stop on duplicates,
   unexpected text or an unknown version. Resolve those before copying
   anything. Keep any personal notes below the new README header.
2. Run `git rm TONKA`, then `mkdir TONKA`. Create `TONKA/README` with
   `# tonka 2` on its first line. You can still read the old file with
   `git show HEAD:TONKA` until you commit.
3. Copy each complete item line into `TONKA/<id>` as UTF-8 with a final
   newline. Keep the ID in the line, along with spacing, owners and the
   full description. For example, these two lines go into
   `TONKA/auth-7f3k` and `TONKA/bill-2m9q`, respectively:

   ```text
   auth-7f3k  Passkey login  @nil @ana  | Keep café accounts: A | B.
   bill-2m9q    PDF invoices
   ```

4. Run `tonka lint`, `tonka ls` and `tonka show auth-7f3k` using an ID
   from your file. Check the owners, description, anchors and commits.
   Run `git add -A -- TONKA` and compare `git diff --cached -- TONKA`
   with the original. Lint can't tell you that you skipped an item.
   Commit the split before closing any migrated items.

If a directory already exists but its README has a missing or unsupported
header, `tonka lint` reports it. Check the files against ADR-0007 before
repairing the first line. Preserve the rest of the README. `tonka init`
won't upgrade an old header.

## Find earlier work

Keeping IDs preserves links to code anchors and earlier `Work:` commits.
Once you commit the split, Git records later closures as deletions of
`TONKA/<id>`. An item closed only by removing a line from the old file
won't appear in `tonka ls --done` on the strength of `Work:` alone.

Use `git log -p -S'perf-ny7x' -- TONKA` with the missing ID to find the
deletion. For a normal single-parent closing commit, replace `HASH` in
`git show HASH^:TONKA` to read the file before that deletion. Fetch the
older history first if your clone is shallow. Git can't recover text
that was never committed. For squash merges, see the
[paired closure trailers](adr/0009-squash-closures.md).

The manual split is enough for a small backlog. A `tonka migrate` command
would help with large or repeated imports if it validated every line and
checked for duplicate IDs before writing. Splitting today's file alone
can't recover past closures.
