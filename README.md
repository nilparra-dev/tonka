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

When the work is done, delete the TODO and close the item:

```text
$ tonka done auth-7f3k
auth-7f3k done
```

`tonka done` refuses while a `TODO(<id>)` still points to the item. That is the point: the code and the item file cannot disagree silently.

### Why was this line written?

Commit trailers plus `git blame` answer it:

```text
$ git commit -m "validate webauthn challenge" # with Work: auth-7f3k
$ tonka why src/auth/webauthn.ts:42
auth-7f3k  Passkey login  (done)  4a1b2c3 validate webauthn challenge
```

The `commit-msg` hook adds the trailer from a branch named `<id>-topic`:

```text
$ tonka hook install
```

### For coding agents

`tonka help agents` prints a short guide. One line in `AGENTS.md` is enough to point an agent at it.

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

Early, and used on its own repository. `tonka why` is in place. `tonka adopt`, an agent skill, release binaries and package managers are next. See [DESIGN.md](DESIGN.md) and [docs/adr](docs/adr/).

## License

MIT.
