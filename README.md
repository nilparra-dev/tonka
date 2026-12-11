# tonka

tonka tracks work where it lives in the code. Every open item gets a short ID and a one-line file in `TONKA/`. Work that has a place in the code lives as a `TODO(<id>)` comment next to it. Commits link back with a `Work: <id>` trailer.

There is no database, server or index. The files and git history are the source of truth, so dropping tonka leaves readable TODOs and readable item files.

## Install

```text
cargo install --path crates/tonka-cli
```

Release binaries and package managers are planned. The binary is `tonka`, the crate is `tonka`, the library is `tonka-core`.

## Use

```text
$ cd mi-proyecto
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
```

`tonka init` creates `TONKA/` and adds the work-tracking section to `AGENTS.md`, so agents know the project uses tonka.

When the work is done, delete the TODO and close the item:

```text
$ tonka done auth-7f3k
auth-7f3k done
```

`tonka done` refuses while a `TODO(<id>)` still points to the item. That is the point: the code and the item file cannot disagree silently.

### Why was this line written?

Commit trailers plus `git blame` answer it:

```text
$ git commit -m "validate webauthn challenge" -m "Work: auth-7f3k"
$ tonka why src/auth/webauthn.ts:42
auth-7f3k  Passkey login  (done)  4a1b2c3 validate webauthn challenge
```

The `commit-msg` hook adds the trailer from a branch named `<id>-topic`:

```text
$ tonka hook install
```

### Squash merges

If you open and close an item on the same branch, a squash drops both changes to `TONKA/<id>`. Before merging, run this on the feature branch after committing the closure:

```text
$ tonka show auth-7f3k --trailers
Work: auth-7f3k
Work-Closed: auth-7f3k  Passkey login
```

Paste both lines into the final squash commit message, separated from the body by a blank line. Repeat for each item that would disappear. A regular merge keeps the original commits and needs no extra trailer. Tonka cannot reconstruct text that never reached the final history.

### For coding agents

`tonka init` adds the work-tracking section to `AGENTS.md`, so the project announces that it uses tonka. `tonka help agents` prints a short guide. If the global `tonka` skill is installed, the agent loads the full workflow when it sees a `TONKA/` directory.

## The `TONKA/` directory

```text
TONKA/
  README              # tonka 2
  auth-7f3k           Passkey login  @nil  | Store WebAuthn credentials per user.
  bill-2m9q           PDF invoices
```

One file per open item, named by its ID. The README's first line is the format version. `tonka new` writes a file, `tonka done` deletes it, and git keeps the history. Different items are different paths, so two branches that add or close different items merge cleanly.

The format is deliberately one line per item. Longer descriptions belong in a PR or an ADR.

## Checks

```text
tonka lint                  # anchors, TONKA/ and trailers; exit 1 on problems
tonka lint --changed        # only lines and commits that differ from the default branch
tonka lint --format github  # GitHub Actions annotations
```

The scanner finds `TODO(id)`, `FIXME(id)` and `HACK(id)` in any text file, respects `.gitignore` and `.ignore`, and skips `TONKA/`.

## Status

Early, and used on its own repository. `tonka why` and `tonka init` are in place. `tonka adopt`, release binaries and package managers are next. See [DESIGN.md](DESIGN.md) and [docs/adr](docs/adr/).

## License

MIT.
